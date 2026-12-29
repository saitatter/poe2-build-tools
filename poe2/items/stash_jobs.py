"""What the buttons of the app do, without the window: the programs they start, their progress, the settings and the sales.

Every job is one of the command line programs in a process of its own, so nothing here needs an AI agent.
"""
import json, os, queue, subprocess, sys, threading, time

from poe2.core import config
from poe2.items.items import parse
from poe2.items.triage import PROGRESS
from poe2.trade import rules, sales
from poe2.trade.market import Market, MarketError

CONFIG = os.path.join(config.ROOT, "config.json")
BOARD = os.path.join(config.ROOT, "data", "stash_job.json")
SILENT = 20  # seconds without a sign after which the program behind the board is taken for dead
OPTIONS = os.path.join(config.ROOT, "data", "window.json")
DEFAULTS = {"craft": True, "max_cost": 100.0, "min_sell": 2.0, "price_after_collecting": True, "reuse_history": True}
GUESS = 60.0  # seconds a trade search takes on average under the limits, before any has been timed
SLOWEST = 90.0  # and at most: a long wait at the start would otherwise make the estimate far too high


# -- settings
def _read(path):
    try:
        with open(path, encoding="utf-8-sig") as f:
            return json.load(f)
    except (OSError, ValueError):
        return {}


def _write(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path + ".tmp", "w", encoding="utf-8") as f:
        json.dump(data, f, indent=2, ensure_ascii=False)
        f.write("\n")
    os.replace(path + ".tmp", path)


def options():
    return dict(DEFAULTS, **_read(OPTIONS))


def remember(**kept):
    """How the window was left: its place, tab and view, beside the options."""
    _write(OPTIONS, dict(_read(OPTIONS), **kept))


def settings():
    """config.json as it is now; the programs that the buttons start read it again every time."""
    return _read(CONFIG)


def save_settings(changed, chosen):
    """changed: keys of config.json; chosen: the options of this window. Text from the fields is turned into the type each needs."""
    values, kept = settings(), options()
    if not values:
        raise ValueError("config.json cannot be read; it is left as it is")
    number = lambda name, text: _number(name, text)
    for key, value in changed.items():
        if key == "skills":
            value = [s.strip() for s in value.split(",") if s.strip()]
            if not value:
                raise ValueError("name at least one skill")
        elif key == "budgets":
            value = [number("budgets", v) for v in value.split(",") if v.strip()]
            value = [int(v) if v == int(v) else v for v in value]
        elif key == "ehp_weight":
            value = number("EHP weight", value)
        elif isinstance(value, str):
            value = value.strip()
            if not value and key in ("league", "character", "build"):
                raise ValueError("%s cannot be empty" % key)
        values[key] = value
    for key, value in chosen.items():
        kept[key] = number(key, value) if key in ("max_cost", "min_sell") else bool(value)
    _write(CONFIG, values)
    _write(OPTIONS, kept)


def _number(name, text):
    try:
        value = float(text)
    except ValueError:
        value = -1
    if not value >= 0:
        raise ValueError("%s: \"%s\" is not a number of 0 or more" % (name, text))
    return value


# -- the programs
def public_command(account, path):
    return ["poe2.items.public_tabs", account, "--open", path]


def save_account(account):
    values = settings()
    if not values:
        raise ValueError("config.json cannot be read; it is left as it is")
    values["account"] = account
    _write(CONFIG, values)


def price_command(path, chosen, details=None):
    """path: the scan file, or [(scan file, file of its prices)] to price several tabs together."""
    if isinstance(path, list):
        what = [part for files in path for part in ("--tab",) + tuple(files)]
    else:
        what = [path]
    return (["poe2.items.triage"] + what + ["--progress", "--min-sell", "%g" % chosen["min_sell"]]
            + (["--plan", "%g" % chosen["max_cost"]] if chosen["craft"] else []) + ([] if chosen["reuse_history"] else ["--no-history"])
            + (["--details", details] if details else []))


def estimates_command():
    return ["poe2.items.estimates", "--install", "--progress"]


def import_command():
    return ["poe2.character.pob_sync"]


def python(window=False):
    """The Python to start a program with. The app runs in pythonw, which has no console; its programs need the one with a (hidden) console,
    or everything they start in turn would open a console window of its own."""
    folder, name = os.path.split(sys.executable)
    other = {"pythonw.exe": "python.exe"} if not window else {"python.exe": "pythonw.exe"}
    path = os.path.join(folder, other.get(name.lower(), name))
    return path if os.path.exists(path) else sys.executable


class Job:
    """One program. events(): what it has reported since the last call; over: it has ended."""

    def __init__(self, kind, command):
        self.kind, self.over, self.failed, self.text = kind, False, False, ""
        self.waiting = queue.Queue()
        self.process = subprocess.Popen([python(), "-u", "-m"] + command, cwd=config.ROOT, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                        stderr=subprocess.STDOUT, encoding="utf-8", errors="replace", creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        said = []
        for line in self.process.stdout:
            if line.startswith(PROGRESS):
                self.waiting.put(json.loads(line[len(PROGRESS):]))
            else:
                said.append(line)
        self.process.wait()
        self.text = "".join(said).strip()
        self.waiting.put(None)

    def events(self):
        found = []
        while not self.waiting.empty():
            event = self.waiting.get()
            if event is None:
                self.over, self.failed = True, self.process.returncode != 0
            else:
                found.append(event)
        return found

    def last_line(self):
        return (self.text.splitlines() or ["it ended without a message"])[-1]

    def stop(self):
        if self.process.poll() is None:
            self.process.kill()


# -- the board: what runs now, for the window, for stash_run and for the MCP tool. Only one of them works at a time.
def last_board():
    return Market._load(BOARD)


def running(now=None):
    """The board while something runs, else None."""
    state = last_board()
    return state if state.get("running") and (now or time.time()) - state["beat"] < SILENT else None


def ask_to_stop():
    """The program behind the board ends itself; nothing is killed from outside."""
    state = running()
    if state:
        _write(BOARD + ".stop", {"id": state["id"]})
    return bool(state)


def board_words(state):
    names = {"price": "pricing", "import": "importing the public tabs", "public": "importing the public tabs", "plan": "planning crafting", "estimates": "getting the price models"}
    where = " %d tabs together" % len(state["steps"]) if len(state["steps"]) > 1 else " " + "".join(state["steps"]) if state["kind"] == "price" else ""
    return "%s%s | %s" % (names.get(state["kind"], state["kind"]), where, state["words"])


class Board:
    def __init__(self, by, kind, steps, name=None):
        """by: who started it; steps: the tabs it works on, or the name of what it does; name: the id, when another process announced it."""
        now = time.time()
        self.state = {"id": name or "%d-%d" % (os.getpid(), now * 1000), "by": by, "kind": kind, "steps": list(steps),
                      "done": 0, "total": 0, "words": "starting", "began": now, "beat": now, "running": True, "failed": False, "says": ""}
        self.written = 0
        self.post()

    def post(self, **news):
        """At most once a second."""
        self.state.update(news, beat=time.time())
        if self.state["beat"] - self.written >= 1 or not self.state["running"]:
            self.written = self.state["beat"]
            try:
                Market._save(BOARD, self.state)
            except (MarketError, OSError):
                pass  # it is only told; the next sign comes in a second

    def end(self, failed, says):
        self.post(running=False, failed=failed, says=says)

    def asked_to_stop(self):
        return _read(BOARD + ".stop").get("id") == self.state["id"]


def imported_words(event):
    """What an import found, from its last event."""
    text = "%d items in %d public tabs" % (event["got"], len(event["tabs"]))
    if event["total"] > event["got"]:
        text += " (the site names only %d of %d)" % (event["got"], event["total"])
    if event.get("left"):
        text += "; no longer there since the last import, sold or moved: " + ", ".join(event["left"][:10]) + (" and %d more" % (len(event["left"]) - 10) if len(event["left"]) > 10 else "")
    if event.get("repriced"):
        text += "; %d listed at another price than when last read" % event["repriced"]
    if event.get("missing"):
        text += "; not shown by the site any more, the old copy is kept: " + ", ".join(event["missing"])
    return text


# -- one item
def one_command(item_file, chosen=None, details=None):
    """chosen: the file with the modifiers to search for; details: the file of the tab to write the price in."""
    command = ["poe2.items.one", item_file, "--min-sell", "%g" % options()["min_sell"]]
    return command + (["--mods", chosen] if chosen else []) + (["--details", details] if details else [])


def price_note(value, rates):
    """The note that lists an item for about this many exalted, to paste in the game."""
    for orb, name in (("divine", "divine"), ("chaos", "chaos")):
        rate = rates.get(orb)
        if rate and value >= 0.95 * rate:
            return "~price %g %s" % (round(value / rate, 1), name)
    return "~price %d exalted" % max(1, round(value))


# -- several tabs
FIRST = "Tab 1"  # the tab of the command line
ALL = "All tabs"  # the view of the window with the items of every tab


def tabs(path):
    """{name: (scan file, file of its prices)}: the tab of the command line and those saved beside it, in the order the user gave them."""
    folder, kept = os.path.join(os.path.dirname(path), "tabs"), _read(_order(path))
    found = {FIRST: (path, None)}
    for name in sorted(os.listdir(folder)) if os.path.isdir(folder) else []:
        if name.endswith(".txt"):
            found[name[:-4]] = (os.path.join(folder, name), os.path.join(folder, name[:-4] + ".json"))
    if kept.get("closed") and not os.path.exists(path) and len(found) > 1:
        del found[FIRST]  # taken away; it is there again when something is collected in it
    place = {name: n for n, name in enumerate(kept.get("order", []))}
    return dict(sorted(found.items(), key=lambda tab: place.get(tab[0], len(place))))


def _order(path):
    return os.path.join(os.path.dirname(path), "tab_order.json")


def arrange(path, names):
    """The order of the tabs from now on. A tab that is not named comes after them."""
    _write(_order(path), dict(_read(_order(path)), order=[name for name in names if name != ALL]))


def _removed(path):
    """The folders of the tabs that were taken away, the last one at the end."""
    folder = os.path.join(os.path.dirname(path), "removed_tabs")
    found = [os.path.join(folder, name) for name in os.listdir(folder)] if os.path.isdir(folder) else []
    return sorted(one for one in found if os.path.exists(os.path.join(one, "tab.json")))


def removed_tab(path):
    """The name of the tab that restore_tab() would bring back, or None."""
    folders = _removed(path)
    return _read(os.path.join(folders[-1], "tab.json")).get("name") if folders else None


def _move_all(moves):
    """All or none, so that a tab is never in two halves."""
    done = []
    try:
        for old, new in moves:
            os.replace(old, new)
            done.append((old, new))
    except OSError:
        for old, new in reversed(done):
            os.replace(new, old)
        raise


def remove_tab(path, name, prices=None):
    """Takes a tab away. Its files are moved into data/removed_tabs, not deleted. prices: the file with those of Tab 1."""
    have = tabs(path)
    if name not in have:
        raise ValueError("no tab \"%s\"" % name)
    if len(have) == 1:
        raise ValueError("this is the only tab")
    scan, priced = have[name]
    stem = os.path.splitext(scan)[0]
    files = [f for f in (scan, priced or prices, stem + ".icons.json", stem + ".png") if f and os.path.exists(f)]
    folder = os.path.join(os.path.dirname(path), "removed_tabs", "%d" % time.time_ns())
    _write(os.path.join(folder, "tab.json"), {"name": name, "files": {os.path.basename(f): f for f in files}})
    try:
        _move_all([(f, os.path.join(folder, os.path.basename(f))) for f in files])
    except OSError:
        os.remove(os.path.join(folder, "tab.json"))
        os.rmdir(folder)
        raise
    if name == FIRST:
        _write(_order(path), dict(_read(_order(path)), closed=True))


def restore_tab(path):
    """Brings the tab back that was taken away last, and returns its name."""
    folders = _removed(path)
    if not folders:
        raise ValueError("no tab was taken away")
    kept = _read(os.path.join(folders[-1], "tab.json"))
    if any(os.path.exists(f) for f in kept["files"].values()):
        raise ValueError("there is a tab \"%s\" again already" % kept["name"])
    _move_all([(os.path.join(folders[-1], name), f) for name, f in kept["files"].items()])
    os.remove(os.path.join(folders[-1], "tab.json"))
    os.rmdir(folders[-1])
    if kept["name"] == FIRST:
        _write(_order(path), dict(_read(_order(path)), closed=False))
    return kept["name"]


def new_tab(path, name):
    """Makes an empty tab of this name and returns the name."""
    name = "".join(c for c in name if c.isalnum() or c in " -_").strip()[:30]
    if not name or name in tabs(path) or name == ALL:
        raise ValueError("give a name that no tab has yet, of letters and numbers")
    folder = os.path.join(os.path.dirname(path), "tabs")
    os.makedirs(folder, exist_ok=True)
    open(os.path.join(folder, name + ".txt"), "w").close()
    return name


# -- what it all is worth over time
def snapshot(path, tab, value, now=None):
    """Keeps what the items to sell of one tab ask for together, after it was priced."""
    kept = _read(path).get("points", [])
    kept.append({"time": now or time.time(), "tab": tab, "value": value})
    _write(path, {"points": kept[-2000:]})


def wealth(path, rows):
    """([(time, value of all tabs as last priced)], [(time, everything sold until then)]) in exalted. rows: of the sales ledger."""
    latest, listed = {}, []
    for point in _read(path).get("points", []):
        latest[point["tab"]] = point["value"]
        listed.append((point["time"], sum(latest.values())))
    sold, total = [], 0.0
    for row in sorted((r for r in rows if r.get("state") == "sold"), key=lambda r: r["ended"]):
        total += row["got"]
        sold.append((row["ended"], total))
    return listed, sold


def clock(seconds):
    seconds = int(max(0, seconds))
    return "%d:%02d" % (seconds // 60, seconds % 60) if seconds < 3600 else "%d h %02d min" % (seconds // 3600, seconds % 3600 // 60)


class Progress:
    """Turns the events of a price job into a share done and words. The time left is an estimate from the searches so far."""

    def __init__(self, now=None):
        self.started = None            # when pricing began, and how many searches were open then
        self.first = self.left = 0
        self.done, self.total, self.item, self.until, self.phase = 0, 0, "", 0, "starting"
        self.saved = 0
        self.began = now or time.time()

    def take(self, event, now=None):
        now = now or time.time()
        if event["phase"] == "saved":  # what was read so far is on disk
            return
        if event["phase"] == "limit":
            self.until = now + event["wait"]
            return
        self.phase, self.until = event["phase"], 0
        self.done, self.total = event.get("done", self.done), event.get("total", self.total)
        self.item = event.get("item", self.item)
        self.saved = event.get("saved", self.saved)
        if "searches" in event:
            if self.started is None:
                self.started, self.first = now, event["searches"]
            self.left = event["searches"]

    def seconds_left(self, now=None):
        now = now or time.time()
        searched = self.first - self.left
        each = min(SLOWEST, (now - self.started) / searched) if searched >= 2 else GUESS
        return max(self.left * each, self.until - now)

    def words(self, now=None):
        now = now or time.time()
        if self.phase != "pricing":
            text = {"public": "reading your public tabs on the trade site", "pictures": "fetching the pictures of the items"}.get(self.phase, self.phase)
            text += ": %d of %d" % (self.done, self.total) if self.total else ""
            text += " | waiting for the trade site limit: %s" % clock(self.until - now) if self.until > now else ""
            return "%s | %s so far" % (text, clock(now - self.began))
        text = "%d of %d done" % (self.done, self.total)
        text += " | waiting for the trade site limit: %s" % clock(self.until - now) if self.until > now else " | now: %s" % self.item
        text += " | %d priced from history" % self.saved if self.saved else ""
        return text + (" | about %s left" % clock(self.seconds_left(now)) if self.left else "")


# -- sales
class LocalMarket(Market):
    """For the sales ledger: it uses the rates of the last pricing and sends nothing."""

    def __init__(self, rates):
        super().__init__(settings().get("league") or config.LEAGUE)
        self.rates = rates

    def _rate(self, currency):
        return 1.0 if currency == "exalted" else self.rates.get(currency)


def learn(items, rates):
    """Adds to each item what is marked for it ("mark") and what the rules from the sales say about it ("learned")."""
    ledger = sales.Ledger(LocalMarket(rates))
    found = ledger.rules()
    for item in items:
        plain = parse(item["text"])
        item["mark"] = ledger.find(item["text"])
        row = dict(sales.row_of(plain, 0), guess=item["worth"])
        learned = rules.matching(found, row)
        factor = next((r["factor"] for r in learned if r["kind"] == "price"), None)
        item["learned"] = {"says": [rules.say(r) for r in learned],
                           "price": item["worth"] * factor if factor and item["worth"] else None}


def mark(rates, item, state, price=None):
    return sales.Ledger(LocalMarket(rates)).mark(item["text"], state, price, item["worth"])


def history(rates):
    ledger = sales.Ledger(LocalMarket(rates))
    return ledger.report() + "\n\n" + ledger.learned()
