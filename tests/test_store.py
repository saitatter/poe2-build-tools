"""Offline tests of the database, of taking over the files of older versions, and of the settings. Needs nothing.
Usage: python tests/test_store.py"""
import json, os, sqlite3, subprocess, sys, tempfile, threading, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
from poe2.core import config, old_files, pob_engine, store
from poe2.items import stash_jobs
from poe2.trade import sales

if len(sys.argv) > 1:  # a helper process that writes at the same time as others
    for number in range(50):
        store.put(sys.argv[1], {"%s %d" % (sys.argv[2], number): number})
        with store.transaction(sys.argv[1] + " count"):
            store.save(sys.argv[1] + " count", {"n": store.load(sys.argv[1] + " count").get("n", 0) + 1})
    sys.exit()

failures = []


def check(label, condition):
    print(("PASS " if condition else "FAIL ") + label)
    if not condition:
        failures.append(label)


def error_of(call, kind=Exception):
    try:
        call()
    except kind as error:
        return str(error)
    return ""


def write(folder, name, value):
    path = os.path.join(folder, *name.split("/"))
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(value if isinstance(value, str) else json.dumps(value))
    return path


with tempfile.TemporaryDirectory() as folder:
    inside = lambda *names: os.path.join(folder, *names)
    check("reading what was never saved makes no file", store.load(inside("a")) == {} and store.entries(inside("a")) == {} and store.stamp(inside("a")) == 0 and not os.listdir(folder))
    store.save(inside("tabs", "public 1"), {"é": [1, None]})
    check("a tab is in the database of the data folder", store.load(inside("tabs", "public 1")) == {"é": [1, None]} and os.listdir(folder) == [store.NAME])
    check("documents are found by how they begin", store.documents(inside("tabs", "pub")) == [inside("tabs", "public 1")] and store.documents(inside("pub")) == [])
    before = store.stamp(inside("tabs", "public 1"))
    store.save(inside("tabs", "public 1"), {})
    check("every change has a later stamp", store.stamp(inside("tabs", "public 1")) > before)
    store.put(inside("c"), {"x": 1, "y": 2})
    before = store.stamp(inside("c"))
    store.put(inside("c"), {"x": 3}, gone=["y"])
    check("entries are added, written over and taken out, and the stamp tells", store.entries(inside("c")) == {"x": 3} and store.entry(inside("c"), "y") is None and store.stamp(inside("c")) > before)
    store.put(inside("c"), {str(n): n for n in range(9)}, keep=3)
    check("only the newest are kept", list(store.entries(inside("c"))) == ["6", "7", "8"])

    def spoiled():
        with store.transaction(inside("c")):
            store.put(inside("c"), {"half": 1})
            store.save(inside("d"), {"half": 1})
            raise ValueError("no")
    check("after an error nothing of a transaction stays", error_of(spoiled) == "no" and store.entry(inside("c"), "half") is None and not store.exists(inside("d")))

    others = [subprocess.Popen([sys.executable, os.path.abspath(__file__), inside("busy"), name]) for name in "abc"]
    codes = [one.wait() for one in others]
    check("three programs that write at once lose nothing", codes == [0, 0, 0] and len(store.entries(inside("busy"))) == 150 and store.load(inside("busy count")) == {"n": 150})

with tempfile.TemporaryDirectory() as folder:
    # what a version before the database left
    inside = lambda *names: os.path.join(folder, *names)
    base, league = inside("stash_open.txt"), config.LEAGUE
    row = {"id": "i", "title": "Old Loop, Ruby Ring", "class": "Rings", "state": "sold", "since": 5, "ended": 9, "got": 3.0, "guess": None, "asked": None}
    for name, value in {"window.json": {"narrow": True}, "tabs/public 1.json": {"items": []}, "tabs/public 1.icons.json": {"0,0": "x"}, "sales.json": {league: [row, dict(row, id="j")]},
                        "price_cache.json": {"k": {"time": 7, "price": None}}, "combos.json": {league: {"prices": {"Rings|[]": {"time": 1, "price": 2}}, "learned": {"Rings": [["n", []]]}}},
                        "price_history.json": {league: [{"id": "h", "time": 4}]}, "wealth.json": {"points": [{"time": 1, "tab": "a", "value": 2.0}]}, "rate_state.json": {"blocked": 12.0},
                        "rate_log.jsonl": '{"wait": 1}\n{"wait": 2}\n', "public_items.json": {"text": {"name": "n"}}, "upgrades_ring.json": "{ broken", "mine.json": {"a": 1},
                        "expedition/view.json": {"lines": 5}, "removed_tabs/17/tab.json": {"name": "public 2", "files": {
                            "public 2.txt": inside("tabs", "public 2.txt"), "public 2.json": inside("tabs", "public 2.json")}},
                        "removed_tabs/17/public 2.json": {"left": 4}, "removed_tabs/17/public 2.txt": ""}.items():
        write(folder, name, value)
    check("documents of older versions are there", store.load(inside("window")) == {"narrow": True} and store.load(inside("tabs", "public 1.icons")) == {"0,0": "x"}
          and store.load(inside("rate_state")) == {"blocked": 12.0} and store.load(inside("expedition", "view")) == {"lines": 5})
    check("and collections", store.entry(inside("price_cache"), "k") == {"time": 7, "price": None} and store.entry(inside("public_items"), "text") == {"name": "n"}
          and [e["wait"] for e in store.entries(inside("rate_log")).values()] == [1, 2] and store.entry(inside("combos"), league + "|learned|Rings") == [["n", []]]
          and store.entry(inside("price_history"), league + "|h")["time"] == 4 and stash_jobs.wealth(inside("wealth"), [])[0] == [(1, 2.0)])
    kept_file, sales.FILE = sales.FILE, inside("sales")
    ledger = sales.Ledger(stash_jobs.LocalMarket({}))
    check("the sales are in their order", [r["id"] for r in ledger.rows] == ["i", "j"])
    other = sales.Ledger(stash_jobs.LocalMarket({}))
    ledger.rows[0]["got"], other.rows[1]["got"] = 10.0, 20.0
    other.rows.append(dict(row, id="k"))
    ledger.save(), other.save()
    check("two programs that change different sales keep both", [(r["id"], r["got"]) for r in sales.Ledger(stash_jobs.LocalMarket({})).rows] == [("i", 10.0), ("j", 20.0), ("k", 3.0)])
    other.rows.pop(0)
    other.save()
    check("a sale that is taken back leaves", [r["id"] for r in sales.Ledger(stash_jobs.LocalMarket({})).rows] == ["j", "k"])
    sales.FILE = kept_file
    check("the files are moved away, not deleted", os.path.exists(inside(old_files.AWAY, "sales.json")) and os.path.exists(inside(old_files.AWAY, "tabs", "public 1.json"))
          and not os.path.exists(inside("sales.json")))
    check("a broken file and one of the user stay", os.path.exists(inside("upgrades_ring.json")) and os.path.exists(inside("mine.json")) and not store.exists(inside("upgrades_ring")))
    check("a tab that an older version took away comes back whole", stash_jobs.removed_tab(base) == "public 2" and stash_jobs.restore_tab(base) == "public 2"
          and store.load(inside("tabs", "public 2")) == {"left": 4} and os.path.exists(inside("tabs", "public 2.txt")) and stash_jobs.removed_tab(base) is None
          and not os.listdir(inside("removed_tabs")))
    write(folder, "window.json", {"narrow": False})
    check("files are taken over once", store.load(inside("window")) == {"narrow": True})
    stash_jobs.remove_tab(base, "public 2")
    check("a tab is taken away with its prices", not store.exists(inside("tabs", "public 2")) and stash_jobs.removed_tab(base) == "public 2")
    stash_jobs.new_tab(base, "public 2")
    check("and does not write over a new one of its name", "again already" in error_of(lambda: stash_jobs.restore_tab(base)))

    with tempfile.TemporaryDirectory() as gone:  # the program was in this folder when the tabs were taken away
        for number, name, place in (("1", "Tab 1", ()), ("2", "public 9", ("tabs",))):
            stem = {"Tab 1": "stash_open"}.get(name, name)
            write(folder, "moved/removed_tabs/%s/%s.txt" % (number, stem), "")
            store.save(inside("moved", "removed_tabs", number, stem + ".icons"), {"0,0": name})
            store.save(inside("moved", "removed_tabs", number, "tab"), {"name": name, "files": {stem + ".txt": os.path.join(gone, *place, stem + ".txt")},
                                                                        "documents": {stem + ".icons": os.path.join(gone, *place, stem + ".icons")}})
        os.makedirs(inside("moved", "tabs"))
        moved = inside("moved", "stash_open.txt")
        check("tabs come back where the data are now, after the folder was moved", [stash_jobs.restore_tab(moved), stash_jobs.restore_tab(moved)] == ["public 9", "Tab 1"]
              and os.path.exists(moved) and os.path.exists(inside("moved", "tabs", "public 9.txt")) and not os.listdir(gone)
              and store.load(inside("moved", "tabs", "public 9.icons")) == {"0,0": "public 9"} and store.load(inside("moved", "stash_open.icons")) == {"0,0": "Tab 1"})

    db = sqlite3.connect(inside(store.NAME))
    db.execute("PRAGMA user_version = 99")
    db.close()
    check("a database of a newer version is left alone", "newer version" in error_of(lambda: store.load(inside("window")), OSError))
    write(folder, "bad/" + store.NAME, "this is not a database, only text that is long enough to look at" * 20)
    check("a file that is no database is an error with its name", store.NAME in error_of(lambda: store.save(inside("bad", "x"), 1), store.StoreError))

    # two programs start at the same moment after the update
    write(folder, "both/window.json", {"narrow": True})
    seen = []
    readers = [threading.Thread(target=lambda: seen.append(store.load(inside("both", "window")))) for _ in range(6)]
    for reader in readers:
        reader.start()
    for reader in readers:
        reader.join()
    check("programs that start together all see the old data", seen == [{"narrow": True}] * 6)

    # settings
    def start(name, text):
        home = inside(name)
        write(home, "config.json", text)
        done = subprocess.run([sys.executable, "-c", "from poe2.core import config; print(config.EHP_WEIGHT, config.LEAGUE)"], cwd=ROOT, env=dict(os.environ, POE2_TOOLS_HOME=home),
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        return done.stdout.decode(), done.stderr.decode()
    check("a setting that is missing has its usual value", start("part", {"league": "Mine"})[0].split() == ["0.5", "Mine"])
    check("a broken config.json is named with what to do", "config.json cannot be read" in start("broken", "{ no")[1] and "Correct it, or delete it" in start("list", "[1]")[1])
    path = write(folder, "held/config.json", {"a": 1})
    held = open(path)
    threading.Timer(0.3, held.close).start()
    config.write(path, {"a": 2})
    check("settings are saved although another program reads them", config.read(path) == {"a": 2} and os.listdir(inside("held")) == ["config.json"])

    # Path of Building
    check("answers are kept in the data folder of the user", os.path.dirname(pob_engine.ANSWERS) == os.path.join(config.ROOT, "data"))
    for name in ("old", "full", "new"):
        os.makedirs(inside("temp", pob_engine.SCRATCH + name))
    write(folder, "temp/%sfull/x" % pob_engine.SCRATCH, "")
    for name in ("old", "full"):
        os.utime(inside("temp", pob_engine.SCRATCH + name), (time.time() - 2 * 86400,) * 2)
    pob_engine.tidy(inside("temp"))
    check("empty scratch folders of yesterday are removed, others not", sorted(os.listdir(inside("temp"))) == [pob_engine.SCRATCH + "full", pob_engine.SCRATCH + "new"])

print("%d failure(s)" % len(failures))
sys.exit(1 if failures else 0)
