"""Offline tests of the stash tabs as data: the MCP tool, the jobs in the background and the import. Usage: python test_stash.py"""
import os, sys, tempfile, time

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from poe2.core import store
from poe2.items import public_tabs, stash, stash_jobs as jobs, stash_run, triage
from poe2.trade import sales

failures = []


def check(label, condition):
    print(("PASS " if condition else "FAIL ") + label)
    if not condition:
        failures.append(label)


def refused(call):
    try:
        call()
    except ValueError as error:
        return str(error)
    return ""


def ring(name, note=""):
    return "Item Class: Rings\nRarity: Rare\n%s Loop\nRuby Ring\n--------\nItem Level: 80\n--------\n+30 to maximum Life%s" % (name, "\n--------\nNote: " + note if note else "")


def entry(text, worth, verdict="SELL", state="done"):
    return dict(triage.detail(None, None, dict(triage.parse(text), worth=worth, price=worth and {"typical": worth, "low": worth, "matches": 50, "how": "x", "at": time.time()}),
                              verdict, "", None, 1), state=state)


def write_tab(path, prices, texts, entries):
    with open(path, "w", encoding="utf-8") as f:
        f.writelines("===== x 0,%d 1x1 =====\n%s\n" % pair for pair in enumerate(texts))
    store.save(prices, {"items": entries, "rates": {"divine": 300.0, "chaos": 15.0}, "left": 0})


with tempfile.TemporaryDirectory() as folder:
    # the real files of the user are not touched
    sales.FILE, jobs.CONFIG, jobs.OPTIONS, jobs.BOARD, triage.DETAILS = (
        os.path.join(folder, n) for n in ("sales.json", "config.json", "window.json", "board.json", "details.json"))
    base = os.path.join(folder, "open.txt")
    os.makedirs(os.path.join(folder, "tabs"))
    dear, cheap, fair, fresh = ring("Dire", "~price 10 divine"), ring("Grim", "~price 1 exalted"), ring("Plain"), ring("New")
    write_tab(base, triage.DETAILS, [dear, cheap], [entry(ring("Dire"), 60.0), entry(cheap, 60.0)])
    write_tab(os.path.join(folder, "tabs", "public 1.txt"), os.path.join(folder, "tabs", "public 1"), [fair, fresh], [entry(fair, 45.0)])
    ask = lambda action="tabs", **more: stash.value(action, base=base, **more)
    names = lambda **more: [line.split(" | ")[2].split(" ")[0] for line in ask("items", **more).splitlines()[2:]]

    said = ask()
    check("every tab has a line", "Tab 1 | 2 | 0 | 8 chaos (120 ex) | 2 |" in said and "public 1 | 2 | 1 | 3 chaos (45 ex) | 0 |" in said)
    check("items are filtered by what is wrong with their price", (names(show="overpriced"), names(show="underpriced"), names(show="unlisted"), names(show="waiting"))
          == (["Dire"], ["Grim"], ["Plain"], ["New"]))
    check("by words, value and tab, the dearest first", names(find="plain life") == ["Plain"] and names(min_worth=50) == ["Dire", "Grim"] and names(tab="public 1") == ["Plain", "New"])
    check("and limited, which is said", names(limit=1) == ["Dire"] and "the dearest 1 shown" in ask("items", limit=1))
    said = ask("item", item="Tab 1@0,1")
    check("one item has its text and the price note", said.endswith("TEXT\n" + cheap) and "~price 4 chaos" in said and "probably too little" in said)
    check("words that several items have are refused with their refs", "Tab 1@0,0" in refused(lambda: ask("item", item="Ruby Ring")))
    check("so are unknown tabs and items", "public 1" in refused(lambda: ask("items", tab="nothing")) and "no items" in refused(lambda: ask("item", item="nothing")))

    check("a sale is marked and leaves the tab", "sold for 3 chaos" in ask("mark", item="Plain", state="sold", price="3 chaos", off=True)
          and names(tab="public 1") == ["New"] and sales.Ledger(jobs.LocalMarket({})).rows[-1]["got"] == 45)
    check("and can come back", "back" in ask("mark", state="back", tab="public 1") and names(tab="public 1", show="marked") == ["Plain"])
    ask("mark", item="Plain", state="undo")
    check("a mark needs a price and a known state", refused(lambda: ask("mark", item="Plain", state="listed")) and refused(lambda: ask("mark", item="Plain", state="lost")))
    check("nothing was marked by that", not names(show="marked"))

    # the board
    check("nothing runs at first", jobs.running() is None and "Nothing runs" in ask("status") and "Nothing runs" in ask("stop"))
    check("only tabs with something open are priced unless one is named", stash_run.to_price(base) == ["public 1"] and stash_run.to_price(base, ["Tab 1"]) == ["Tab 1"])
    check("an import needs the account", "account" in refused(lambda: stash_run.programs("import", base, [])))
    board = jobs.Board("a test", "price", ["a", "b"])
    check("while something runs nothing else starts", "a test already" in refused(lambda: stash_run.start("price", base=base)) and "RUNNING" in ask("status"))
    check("a program that died does not block for ever", jobs.running(time.time() + jobs.SILENT + 1) is None)
    ask("stop")
    check("only the job that was running is asked to stop", board.asked_to_stop())
    board.end(False, "well")
    check("a job that ended says how", jobs.running() is None and "ended: well" in ask("status") and not jobs.Board("x", "price", []).asked_to_stop())

    # jobs that are small programs of the test
    def program(text):
        path = os.path.join(folder, "step_%d.py" % len(os.listdir(folder)))
        with open(path, "w") as f:
            f.write("import json, time\nsay = lambda **e: print('PROGRESS ' + json.dumps(e), flush=True)\n" + text)
        return path

    real = jobs.subprocess.Popen
    jobs.subprocess.Popen = lambda command, **more: real([sys.executable, "-u"] + command[3:], **more)
    good, bad = program("say(phase='pricing', done=1, total=2, searches=1, item='x')\n"), program("print('it broke'); raise SystemExit(1)\n")
    board = jobs.Board("a test", "price", ["Tab 1", "public 1"])
    ended = stash_run.run(board, base, [good], pause=0.02)
    state = jobs.last_board()
    check("when it ended each tab is told of", ended and not state["running"] and state["says"] == "Tab 1: 2 items priced; public 1: 1 items priced, 1 not")
    check("the value of each tab is kept for the chart", [p["tab"] for p in store.entries(os.path.join(folder, "wealth")).values()] == ["Tab 1", "public 1"])
    ended = stash_run.run(jobs.Board("a test", "price", ["Tab 1", "public 1"]), base, [bad], pause=0.02)
    check("a failure ends it with the reason", not ended and jobs.last_board()["failed"] and jobs.last_board()["says"] == "pricing failed: it broke")
    board, began = jobs.Board("a test", "price", ["Tab 1"]), time.time()
    jobs.ask_to_stop()
    check("a job stops when it is asked to", not stash_run.run(board, base, [program("time.sleep(30)\n")], pause=0.02) and time.time() - began < 10
          and "stopped" in jobs.last_board()["says"])
    jobs.subprocess.Popen = real

    # several tabs priced together
    class Site(jobs.LocalMarket):
        asked = []

        def __init__(self):
            super().__init__({"divine": 300.0, "chaos": 15.0})
            self.cache = {}

        def divine(self):
            return 300.0

        def ninja(self):
            return {"chaos": 15.0}

        def remembers(self, name):
            return False

        def gear(self, item):
            self.asked.append(item["title"].split(" ")[0])
            return {"matches": 50, "how": "x", "low": 5.0, "typical": 9.0}

    from poe2.trade import history
    history.FILE, triage.REPORT = os.path.join(folder, "history.json"), os.path.join(folder, "report.md")
    two = [os.path.join(folder, n) for n in ("a.json", "b.json")]
    texts = [ring("Low"), ring("High", "~price 2 divine"), ring("Mid", "~price 3 chaos")]
    events = []
    triage.triage(texts, market=Site(), progress=events.append, details_file=[two[0], two[1], two[0]], reuse=False)
    kept = [store.load(path) for path in two]
    check("the most promising items of all tabs are searched first", Site.asked == ["High", "Mid", "Low"])
    check("and each price is written in the file of its tab", [[(i["title"].split(" ")[0], i["worth"], i["state"]) for i in k["items"]] for k in kept]
          == [[("Low", 9.0, "done"), ("Mid", 9.0, "done")], [("High", 9.0, "done")]] and [k["left"] for k in kept] == [0, 0])
    command = jobs.price_command([("a", "1"), ("b", "2")], jobs.options())
    check("the program gets every tab with its file", command[1:7] == ["--tab", "a", "1", "--tab", "b", "2"])

    Site.asked, events[:] = [], []
    third = ring("Late")
    triage.triage(texts + [third], market=Site(), progress=events.append, details_file=[two[0], two[1], two[0], two[1]], reuse=False, new=True)
    after = [store.load(path) for path in two]
    check("of what is priced already only the new item is searched", Site.asked == ["Late"] and events[-1] == {"phase": "done", "done": 1, "total": 1})
    check("and the others stay as they were", after[0]["items"] == kept[0]["items"] and [(i["title"].split(" ")[0], i["state"]) for i in after[1]["items"]] == [("High", "done"), ("Late", "done")]
          and [k["left"] for k in after] == [0, 0])

    # what the app starts on its own
    check("the new items of the public tabs are counted", stash_run.new_items(base) == {"public 1": 1})
    check("on its own the app prices only those", "--new" in stash_run.programs("price", base, ["public 1"], auto=True)[1] and "--new" not in stash_run.programs("price", base, ["public 1"])[1])
    check("and does not bring back tabs that were taken away", "--keep-away" in jobs.public_command("Me#1", base, True) and "--keep-away" not in jobs.public_command("Me#1", base))
    jobs.remove_tab(base, "public 1")
    check("those are known by name", jobs.removed_tabs(base) == {"public 1"})
    jobs.restore_tab(base)
    check("until they are back", jobs.removed_tabs(base) == set())

    # the import
    listed = lambda name, tab="1": {"listing": {"stash": {"name": tab, "x": 0, "y": 0}}, "item": {
        "name": name + " Loop", "typeLine": "Ruby Ring", "baseType": "Ruby Ring", "rarity": "Rare", "ilvl": 80, "frameType": 2, "explicitMods": ["+30 to maximum Life"]}}
    known = {"Ruby Ring": "Rings"}

    def changes(entries):
        left, missing = public_tabs.changes(base, entries, known)
        return [e["title"] for e in left], missing

    check("what is gone since the last import is named", changes([listed("Plain")]) == (["New Loop, Ruby Ring"], []))
    check("an item in another tab is not gone", changes([listed("Plain"), listed("New", "2")]) == ([], []))
    check("and leaves the list of what to settle when it is there again", stash.unsettled(base) == [])
    changes([listed("New")])
    changes([listed("New")])
    said = ask("todo").splitlines()
    kinds = [line.split(" | ")[0] for line in said]
    check("what to do starts with what may be sold, named once", kinds.count(stash.TO_DO["sold?"]) == 1 and kinds[0] == stash.TO_DO["sold?"] and "Plain" in said[0]
          and set(kinds[1:]) == {stash.TO_DO[k] for k in ("list", "lower", "raise")})
    ask("mark", item="Plain", state="sold", price="3 chaos")
    check("a sale of an item that is gone is settled", stash.unsettled(base) == [] and sales.Ledger(jobs.LocalMarket({})).rows[-1]["got"] == 45)
    changes([listed("New")])
    ask("mark", item="Plain", state="undo")
    ask("mark", item="Plain", state="removed")
    check("or as not sold, without a sale", stash.unsettled(base) == [] and not any(r["state"] == "sold" for r in sales.Ledger(jobs.LocalMarket({})).rows))
    check("a tab the site does not show is named, not its items", changes([listed("Plain", "2")]) == ([], ["public 1"]))
    text = jobs.imported_words({"got": 1, "total": 1, "tabs": {"public 1": 1}, "left": ["New Loop, Ruby Ring"], "missing": []})
    check("and the message says so", "sold or moved: New Loop, Ruby Ring" in text)
    os.makedirs(os.path.join(folder, "Data", "Bases"))
    with open(os.path.join(folder, "Data", "Bases", "all.lua"), "w") as f:
        f.write('itemBases["Old Bow"] = {\n\ttype = "Bow",\n}\nitemBases["Metadata/Items/X1"] = {\n\tname = "New Flask",\n\ttype = "Flask",\n\tsubType = "Mana",\n}\n')
    check("bases are read from old and new versions of Path of Building", public_tabs.bases(folder) == {"Old Bow": "Bows", "New Flask": "Mana Flasks"})
    mace = {"item": {"typeLine": "Odd Maul", "baseType": "Odd Maul", "rarity": "Rare", "properties": [{"name": "[Mace|Two Hand Mace]", "type": 109}]}}
    check("an unknown base takes the class the site names", public_tabs.text_of(mace, {}).startswith("Item Class: Two Hand Maces\n"))

    from poe2.server import tools
    kept, triage.OPEN = triage.OPEN, base
    shown = tools.TOOLS["stash"][2]["properties"]
    check("the MCP tool offers what there is", set(shown["show"]["enum"]) == set(stash.SHOW) and set(shown["state"]["enum"]) == set(stash.STATES))
    triage.OPEN = kept
    check("reading tabs needs neither the window nor Pillow", not {"PIL", "PyQt6", "numpy"} & set(sys.modules))

print("%d failure(s)" % len(failures))
sys.exit(1 if failures else 0)
