"""What the buttons of stash_map do, without the window: the programs they start, their progress, the settings and the sales.

Every job is one of the command line programs in a process of its own, so nothing here needs an AI agent.
"""
import json, os, queue, subprocess, sys, threading, time

from poe2.core import config
from poe2.items.items import parse
from poe2.items.triage import PROGRESS
from poe2.trade import rules, sales
from poe2.trade.market import Market

CONFIG = os.path.join(config.ROOT, "config.json")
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
    return (["poe2.items.triage", path, "--progress", "--min-sell", "%g" % chosen["min_sell"]]
            + (["--plan", "%g" % chosen["max_cost"]] if chosen["craft"] else []) + ([] if chosen["reuse_history"] else ["--no-history"])
            + (["--details", details] if details else []))


def import_command():
    return ["poe2.character.pob_sync"]


class Job:
    """One program. events(): what it has reported since the last call; over: it has ended."""

    def __init__(self, kind, command):
        self.kind, self.over, self.failed, self.text = kind, False, False, ""
        self.waiting = queue.Queue()
        self.process = subprocess.Popen([sys.executable, "-u", "-m"] + command, cwd=config.ROOT, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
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
def tabs(path):
    """{name: (scan file, file of its prices)}: the tab of the command line first, then those saved beside it."""
    folder = os.path.join(os.path.dirname(path), "tabs")
    found = {"Tab 1": (path, None)}
    for name in sorted(os.listdir(folder)) if os.path.isdir(folder) else []:
        if name.endswith(".txt"):
            found[name[:-4]] = (os.path.join(folder, name), os.path.join(folder, name[:-4] + ".json"))
    return found


def new_tab(path, name):
    """Makes an empty tab of this name and returns the name."""
    name = "".join(c for c in name if c.isalnum() or c in " -_").strip()[:30]
    if not name or name in tabs(path):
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
            return "%s | %s so far" % (self.phase, clock(now - self.began))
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
