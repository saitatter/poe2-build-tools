"""Offline tests of the stash tabs as data: the MCP tool, the jobs in the background and the import. Usage: python test_stash.py"""
import os, sys, tempfile, time

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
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
    jobs._write(prices, {"items": entries, "rates": {"divine": 300.0, "chaos": 15.0}, "left": 0})


with tempfile.TemporaryDirectory() as folder:
    # the real files of the user are not touched
    sales.FILE, jobs.CONFIG, jobs.OPTIONS, jobs.BOARD, triage.DETAILS = (
        os.path.join(folder, n) for n in ("sales.json", "config.json", "window.json", "board.json", "details.json"))
    base = os.path.join(folder, "open.txt")
    os.makedirs(os.path.join(folder, "tabs"))
    dear, cheap, fair, fresh = ring("Dire", "~price 10 divine"), ring("Grim", "~price 1 exalted"), ring("Plain"), ring("New")
    write_tab(base, triage.DETAILS, [dear, cheap], [entry(ring("Dire"), 60.0), entry(cheap, 60.0)])
    write_tab(os.path.join(folder, "tabs", "public 1.txt"), os.path.join(folder, "tabs", "public 1.json"), [fair, fresh], [entry(fair, 45.0)])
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
    ended = stash_run.run(board, base, [("Tab 1", [good]), ("public 1", [good])], pause=0.02)
    state = jobs.last_board()
    check("the steps run one after the other and what they did is told", ended and not state["running"] and state["says"] == "Tab 1: 2 items priced; public 1: 1 items priced, 1 not")
    check("the value of each tab is kept for the chart", [p["tab"] for p in jobs._read(os.path.join(folder, "wealth.json"))["points"]] == ["Tab 1", "public 1"])
    ended = stash_run.run(jobs.Board("a test", "price", ["Tab 1", "public 1"]), base, [("Tab 1", [bad]), ("public 1", [good])], pause=0.02)
    check("a failure ends it with the reason", not ended and jobs.last_board()["failed"] and jobs.last_board()["says"] == "Tab 1 failed: it broke")
    board, began = jobs.Board("a test", "price", ["Tab 1"]), time.time()
    jobs.ask_to_stop()
    check("a job stops when it is asked to", not stash_run.run(board, base, [("Tab 1", [program("time.sleep(30)\n")])], pause=0.02) and time.time() - began < 10
          and "stopped at Tab 1" in jobs.last_board()["says"])
    jobs.subprocess.Popen = real

    # the import
    listed = lambda name, tab="1": {"listing": {"stash": {"name": tab, "x": 0, "y": 0}}, "item": {
        "name": name + " Loop", "typeLine": "Ruby Ring", "baseType": "Ruby Ring", "rarity": "Rare", "ilvl": 80, "frameType": 2, "explicitMods": ["+30 to maximum Life"]}}
    known = {"Ruby Ring": "Rings"}
    check("what is gone since the last import is named", public_tabs.changes(base, [listed("Plain")], known) == (["New Loop, Ruby Ring"], []))
    check("an item in another tab is not gone", public_tabs.changes(base, [listed("Plain"), listed("New", "2")], known) == ([], []))
    check("a tab the site does not show is named, not its items", public_tabs.changes(base, [listed("Plain", "2")], known) == ([], ["public 1"]))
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
    check("reading tabs needs neither the window nor Pillow", not {"PIL", "tkinter", "numpy"} & set(sys.modules))

print("%d failure(s)" % len(failures))
sys.exit(1 if failures else 0)
