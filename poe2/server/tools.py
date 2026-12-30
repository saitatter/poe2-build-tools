"""The tools of the MCP server: what each one runs, its description and its arguments.

rebuild_guide writes a build (in PoB's Builds folder, never over a file unless overwrite=true, and then after a backup);
triage_items writes its report (not for items passed as text) and a price cache in data/. Network: rebuild_guide reads the
public Maxroll planner data, triage_items and the searches read the trade site (and poe.ninja for currency).
"""
import os, shutil, subprocess, tempfile, threading, time
import xml.etree.ElementTree as ET

from poe2.core import builds, config, pob_engine, program
from poe2.core.builds import build_path
from poe2.core.pob_worker import Worker
from poe2.trade.kinds import KINDS

ROOT = config.ROOT

BUILDS, DEFAULT_BUILD = config.BUILDS, config.BUILD
SEARCH_FOR = 75  # seconds a call searches the trade site; clients put calls of more than two minutes aside


class Engines:
    """An engine does one thing at a time. The first call has the one of this process; those that come meanwhile get a program of their
    own, up to SPARE of them, which ends with the call: it takes 340 MB."""
    SPARE = 2

    def __init__(self, make=None, spare=Worker):
        self.make, self.spare = make or (lambda: pob_engine.Engine()), spare
        self.turn, self.mine = threading.Condition(), threading.local()
        self.kept, self.version, self.busy, self.others = None, None, False, 0

    def take(self):
        """The engine of this call: the same one until give_back()."""
        if getattr(self.mine, "engine", None):
            return self.mine.engine
        with self.turn:
            while self.busy and self.others >= self.SPARE:
                self.turn.wait()
            self.mine.main = not self.busy
            if self.mine.main:
                self.busy = True
            else:
                self.others += 1
        try:
            self.mine.engine = self.own() if self.mine.main else self.spare()
        except BaseException:
            self.leave()
            raise
        return self.mine.engine

    def own(self):
        """One engine per PoB version: a PoB update while the server runs loads the new files."""
        manifest = os.path.join(pob_engine.INSTALL, "manifest.xml")
        version = os.path.getmtime(manifest) if os.path.exists(manifest) else None
        if self.kept is None or version != self.version:
            self.kept, self.version = self.make(), version
        return self.kept

    def give_back(self):
        """At the end of a call, whether it took an engine or not."""
        got, self.mine.engine = getattr(self.mine, "engine", None), None
        if got:
            if not self.mine.main:
                got.rest()
            self.leave()

    def leave(self):
        with self.turn:
            if self.mine.main:
                self.busy = False
            else:
                self.others -= 1
            self.turn.notify_all()


engines = Engines()
engine, give_back = engines.take, engines.give_back


def uptime(arguments):
    from poe2.core.measure import UPTIME as usual
    return usual if arguments.get("uptime") is None else float(arguments["uptime"])


def headed(path, text):
    """The answer under the name of the build and when it was saved."""
    return "%s (saved %s)\n%s" % (os.path.basename(path), time.strftime("%Y-%m-%d %H:%M", time.localtime(os.path.getmtime(path))), text)


def run(script, arguments, keys):
    path = build_path(arguments.get("build"))
    args = {k: arguments[k] for k in keys if arguments.get(k) not in (None, "")}
    text = engine().run(script, pob_engine.load_build(path), args)
    return headed(path, text)


def list_builds(arguments):
    lines = []
    for folder, _, files in os.walk(BUILDS):
        for name in sorted(files):
            if not name.endswith(".xml"):
                continue
            path = os.path.join(folder, name)
            root = ET.parse(path).getroot()
            loadouts = [s.get("title", "Default") for s in root.iter("Spec")]
            lines.append("%s | level %s | loadouts: %s | saved %s" % (
                os.path.relpath(path, BUILDS)[:-4], root.find("Build").get("level"), ", ".join(loadouts),
                time.strftime("%Y-%m-%d %H:%M", time.localtime(os.path.getmtime(path)))))
    return "\n".join(lines) or "no builds in " + BUILDS


def stats(arguments):
    arguments.setdefault("off", config.DISABLED)
    return "%s\nDisabled: %s" % (run("stats.lua", arguments, ("loadout", "skill", "off", "boss", "conditions")), arguments["off"] or "nothing")


def skills(arguments):
    from poe2.character import skills as compared
    path = build_path(arguments.get("build"))
    return headed(path, compared.value(engine(), builds.load(path), arguments.get("conditions") or "", arguments.get("loadout")))


def weak_spots(arguments):
    from poe2.character import weak_spots as judge
    path = build_path(arguments.get("build"))
    return headed(path, judge.value(engine(), builds.load(path), arguments.get("conditions") or ""))


def best_supports(arguments):
    from poe2.character import supports
    arguments.setdefault("off", config.DISABLED)
    return headed(build_path(arguments.get("build")), supports.value(engine(), builds.load(arguments.get("build")), arguments))


def compare_item(arguments):
    arguments.setdefault("off", config.DISABLED)
    return run("item.lua", arguments, ("item", "slot", "loadout", "skill", "off", "boss"))


def rebuild_guide(arguments):
    from poe2.character import build_to_pob as converter
    planner = arguments.get("planner") or config.PLANNER
    name = arguments.get("name") or config.GUIDE_BUILD
    if os.path.basename(name) != name:
        raise ValueError("name must be a plain file name")
    target = os.path.join(BUILDS, name + ".xml")
    if os.path.exists(target) and not arguments.get("overwrite"):
        raise ValueError("%s exists. Pass another name, or overwrite=true (a backup is made). "
                         "Close it in Path of Building first: saving there would undo the rebuild." % target)
    with tempfile.TemporaryDirectory() as temp:
        saved_planner, raw, fitted, keep = (os.path.join(temp, n) for n in ("planner.json", "raw.xml", "fit.xml", "keep.tsv"))
        request = converter.urllib.request.Request("https://planners.maxroll.gg/profiles/poe2/" + planner,
                                                   headers={"User-Agent": "build-converter"})
        with converter.urllib.request.urlopen(request, timeout=30) as response, open(saved_planner, "wb") as f:
            f.write(response.read())
        done = subprocess.run(program.command("poe2.character.build_to_pob", "--planner", saved_planner, "--out", raw), capture_output=True, encoding="utf-8", errors="replace",
                              stdin=subprocess.DEVNULL, timeout=120, cwd=ROOT)
        if done.returncode:
            raise ValueError(done.stderr or done.stdout)
        profiles, _ = converter.load_planner(saved_planner)
        with open(keep, "w", encoding="utf-8") as f:
            for title, variant in profiles.items():
                f.write("%s\t%s\n" % (title, ",".join(k for k, c in variant["attributes"].items() if c)))
        fit = engine().run("fit_attributes.lua", pob_engine.load_build(raw),
                           {"keep": keep, "out": fitted, "active": arguments.get("active")})
        checks = []
        for spec in ET.parse(fitted).getroot().iter("Spec"):
            want = set(converter.final_nodes(profiles[spec.get("title")]))
            have = {int(n) for n in spec.get("nodes").split(",") if n}
            checks.append("%s: %d planner nodes, %d missing" % (spec.get("title"), len(want), len(want - have)))
        backup = None
        if os.path.exists(target):
            backup = os.path.join(ROOT, "data", "backup", "%s %s.xml" % (name, time.strftime("%Y-%m-%d %H%M%S")))
            os.makedirs(os.path.dirname(backup), exist_ok=True)
            shutil.copy2(target, backup)
        os.makedirs(BUILDS, exist_ok=True)
        shutil.copyfile(fitted, target)
    return "\n".join([done.stdout.strip(), fit.replace(fitted, target), "node check: " + "; ".join(checks),
                      "written: " + target, "backup: " + str(backup),
                      "The .build files in builds/ and the gear in data/current_gear.txt are used as they are."])


def stash_map(arguments):
    from poe2 import app
    app.start()
    return "The window \"%s\" is open on its stash page: prices on the picture of the tab, details of the item under the mouse. It reads new scans and prices by itself." % app.TITLE


def stash(arguments):
    from poe2.items import stash as tabs
    given = {k: v for k, v in arguments.items() if v is not None}
    return tabs.value(**{k: given[k] for k in ("action", "tab", "item", "show", "find", "min_worth", "limit", "state", "price", "off") if k in given})


def triage_items(arguments):
    from poe2.items import items, triage
    text = arguments.get("items")
    # the engine changes the working directory, so a relative path is taken from the project folder
    path = os.path.join(ROOT, arguments.get("file") or triage.default_items())
    texts = [t.strip() for t in text.split("=====") if items.is_item(t.strip())] if text else items.read_items(path)
    if not texts:
        raise ValueError("no items: pass items=<text> or collect them with collect_items.py into " + path)
    xml = builds.load(arguments.get("build"))
    return triage.triage(texts, engine(), xml, float(arguments.get("min_sell", 2)), arguments.get("prices", True),
                         max_searched=int(arguments.get("max_searched", 8)), save=not text,
                         plan_cost=float(arguments.get("max_cost") or 100) if arguments.get("plan") else None,
                         details_file=None if text else triage.details_of(path))


def find_upgrades(arguments):
    from poe2.trade import find_upgrades as finder
    from poe2.trade.searches import price_steps
    budget = arguments.get("max_price")
    budgets = price_steps(config.BUDGETS, float(budget)) if budget else None
    xml = builds.load(arguments.get("build"))
    return finder.find(engine(), xml, arguments.get("slot"), budgets, arguments.get("level"),
                       fresh=bool(arguments.get("fresh")), options={k: arguments.get(k) for k in finder.OPTIONS},
                       login=bool(arguments.get("login", config.TRADE_LOGIN)), until=time.time() + SEARCH_FOR)


def check_set(arguments):
    from poe2.trade import check_set as checker
    from poe2.trade.market import Market
    xml = builds.load(arguments.get("build"))
    return checker.check(engine(), xml, arguments.get("items") or [], Market())


def passive_value(arguments):
    from poe2.character import passives
    guide = arguments.get("guide_build") or config.GUIDE_BUILD
    return passives.value(engine(), builds.load(arguments.get("build")),
                          builds.load(guide), arguments.get("loadout"),
                          arguments.get("conditions") or "", arguments.get("skill"))


def passive_swaps(arguments):
    from poe2.character import passives
    return passives.swaps(engine(), builds.load(arguments.get("build")), int(arguments.get("points") or 0),
                          int(arguments.get("near") or 5), arguments.get("conditions") or "", arguments.get("sometimes") or "",
                          uptime(arguments))


def instill_value(arguments):
    from poe2.character import instills
    from poe2.trade.market import Market
    return instills.value(engine(), builds.load(arguments.get("build")), Market(), arguments.get("conditions") or "",
                          arguments.get("sometimes") or "", uptime(arguments), arguments.get("max_price"))


def augment_value(arguments):
    from poe2.character import augments, wear
    from poe2.trade.market import Market
    xml = builds.load(arguments.get("build"))
    if arguments.get("item"):  # not bought yet: put on the working copy first
        wear.wear(engine(), xml, [arguments["item"]])
        xml = builds.load("working")
    return augments.value(engine(), xml, Market(), arguments.get("slot"), arguments.get("conditions") or "", arguments.get("max_price"),
                          arguments.get("owned") or ())


def craft_odds(arguments):
    from poe2.crafting import crafting
    from poe2.trade.market import Market
    goal = arguments.get("goal")
    return crafting.value(engine(), builds.load(arguments.get("build")), Market(), arguments["item"], arguments.get("slot"),
                          5 if goal is None else float(goal), ",".join(arguments.get("runes") or []),
                          float(arguments.get("spare_attributes") or 0), arguments.get("conditions") or "",
                          float(arguments.get("worth") or 300), arguments.get("bloodvial"))


def spirit_options(arguments):
    from poe2.character import spirit
    return spirit.value(engine(), builds.load(arguments.get("build")), arguments.get("spirit"), arguments.get("conditions") or "")


def simulate_set(arguments):
    from poe2.character import simulate
    from poe2.trade.market import Market
    return simulate.simulate(engine(), builds.load(arguments.get("build")),
                             builds.load(arguments.get("guide_build") or config.GUIDE_BUILD), arguments["loadout"],
                             arguments.get("items") or [], arguments.get("mods") or [], arguments.get("conditions") or "", Market())


def campaign_rewards(arguments):
    from poe2.character import passives
    return passives.campaign(engine(), builds.load(arguments.get("build")))


def search_item(arguments):
    from poe2.trade import search_item as finder
    from poe2.trade.market import Market
    market = Market()
    market.until = time.time() + SEARCH_FOR
    return finder.find(market, arguments["name"], bool(arguments.get("unique")), arguments.get("min_ilvl"),
                       arguments.get("max_price"), arguments.get("require") or [], long_links=bool(arguments.get("links")))


def prices(arguments):
    from poe2.trade import search_item as finder
    from poe2.trade.market import Market
    return finder.prices(Market(), arguments["names"])


def fix_requirements(arguments):
    from poe2.character import requirements
    from poe2.trade.market import Market
    return requirements.value(engine(), builds.load(arguments.get("build")), Market(), arguments.get("item"), arguments.get("slot") or "",
                              arguments.get("conditions") or "")


def wear_items(arguments):
    from poe2.character import wear
    done = wear.wear(engine(), builds.load(arguments.get("build")), arguments.get("items") or [], arguments.get("augments") or [])
    return done + "\n" + stats({"build": "working"})


def gem_quality(arguments):
    from poe2.character import gems
    from poe2.trade.market import Market
    return gems.value(engine(), builds.load(arguments.get("build")), Market(), arguments.get("conditions") or "")


def polish(arguments):
    from poe2.character import polish as polisher
    from poe2.trade.market import Market
    return polisher.value(engine(), builds.load(arguments.get("build")), Market(), arguments.get("conditions") or "")


def best_set(arguments):
    from poe2.trade import best_set as solver
    from poe2.trade.market import Market
    return solver.value(engine(), builds.load(arguments.get("build")), Market(), float(arguments["budget"]), arguments.get("slots") or None,
                        float(arguments.get("hours") or solver.HOURS), bool(arguments.get("damage_first")))


def weapon_set_value(arguments):
    from poe2.character import weapon_sets
    from poe2.trade.market import Market
    return weapon_sets.value(engine(), builds.load(arguments.get("build")), Market(), int(arguments.get("near") or 5),
                             float(arguments.get("budget") or 300), arguments.get("conditions") or "")


def timeless_value(arguments):
    from poe2.character import timeless
    seen = arguments.get("seen") or {}
    return timeless.value(engine(), builds.load(arguments.get("build")), str(arguments.get("socket") or "") or None,
                          ";".join("%s=%s" % pair for pair in seen.items()) or None, arguments.get("conditions") or "")


def condition_value(arguments):
    from poe2.character import extras
    return extras.conditions_value(engine(), builds.load(arguments.get("build")), arguments.get("conditions") or "")


def affinity_value(arguments):
    from poe2.character import extras
    return extras.affinities_value(engine(), builds.load(arguments.get("build")), arguments.get("conditions") or "")


def corrupt_value(arguments):
    from poe2.crafting import corruption
    return corruption.value(engine(), builds.load(arguments.get("build")), arguments.get("item"), arguments.get("slot"),
                            arguments.get("augment"), arguments.get("conditions") or "")


def price_item(arguments):
    from poe2.trade import price_item as pricer
    from poe2.trade.market import Market
    return pricer.value(Market(), arguments["item"])


def combos(arguments):
    from poe2.trade import combos as book
    from poe2.trade.market import Market
    refresh = arguments.get("refresh")
    return book.value(Market(), arguments.get("item_class"), 4 if refresh is None else int(refresh), bool(arguments.get("learn")))


def sales(arguments):
    from poe2.trade import sales as ledger
    from poe2.trade.market import Market
    return ledger.value(Market(), arguments.get("action") or "list", arguments.get("item"), arguments.get("price"))


def sell_plan(arguments):
    from poe2.crafting import sell_plan as planner
    from poe2.trade.market import Market
    refresh, price = arguments.get("refresh"), arguments.get("price")
    return planner.value(engine(), builds.load(arguments.get("build")), Market(), arguments["item"], float(arguments.get("max_cost") or 100),
                         None if price is None else float(price), 4 if refresh is None else int(refresh))


def what_next(arguments):
    from poe2.character import what_next as planner
    from poe2.trade.market import Market
    return planner.value(engine(), arguments.get("build"), Market(), arguments.get("budget"), arguments.get("conditions") or "",
                         arguments.get("sometimes") or "", uptime(arguments), bool(arguments.get("damage_first")))


def mod_values(arguments):
    from poe2.trade import worth
    from poe2.trade.market import Market
    return worth.report(Market(), arguments.get("item_class"))


def try_changes(arguments):
    from poe2.character import changes as trying
    from poe2.trade.market import Market
    return trying.value(engine(), builds.load(arguments.get("build")), Market(), arguments.get("changes") or [], arguments.get("conditions") or "",
                        arguments.get("sometimes") or "", uptime(arguments), bool(arguments.get("save")))


def update_build(name, character=None):
    """What the import of the live character into this saved build says."""
    done = subprocess.run(program.command("poe2.character.pob_sync", "--build", name, "--character",
                                          character or config.CHARACTER), capture_output=True,
                          encoding="utf-8", errors="replace", stdin=subprocess.DEVNULL, timeout=180, cwd=ROOT)
    if done.returncode:
        raise ValueError(done.stderr or done.stdout)
    return done.stdout


def import_character(arguments):
    name = arguments.get("build") or DEFAULT_BUILD
    return update_build(name, arguments.get("character")) + "\n" + stats({"build": name})


def check_in(arguments):
    from poe2.character import pob_sync
    name = arguments.get("build") or DEFAULT_BUILD
    path, last = build_path(name), os.path.join(ROOT, "data", "last_check", os.path.basename(name) + ".xml")
    with open(path, "rb") as f:
        before = f.read()
    text = update_build(name, arguments.get("character"))
    if os.path.exists(last):  # changes that an import in between has already told
        with open(last, "rb") as f:
            told = f.read() == before
        if not told:
            text += "\nSINCE THE LAST CHECK, %s:\n%s%s" % (time.strftime("%Y-%m-%d %H:%M", time.localtime(os.path.getmtime(last))), pob_sync.diff(last, path),
                                                         pob_sync.effect(engine(), last, path))
    os.makedirs(os.path.dirname(last), exist_ok=True)
    shutil.copyfile(path, last)
    return "%s\n\nWHAT TO DO NEXT\n%s" % (text, what_next(dict(arguments, build=name)))


def schema(properties, required=()):
    return {"type": "object", "properties": properties, "required": list(required)}


def text_property(description):
    return {"type": "string", "description": description}


COMMON = {
    "build": text_property("Build name from list_builds, an absolute path to a .xml/build-code file, or working (see wear_items). Default: "
                           + DEFAULT_BUILD),
    "loadout": text_property("Tree/skill/item set title, for builds with several"),
    "boss": {"type": "string", "enum": ["None", "Boss", "Pinnacle"], "description": "Enemy type"},
    "off": text_property("Comma-separated skills to disable, default '%s'; empty = none" % config.DISABLED),
}
SKILL = text_property("Active skill name, e.g. Lightning Arrow")
CONDITIONS = text_property("PoB configuration flags that are always on, comma separated, e.g. conditionEnemyShocked")
SOMETIMES = text_property("PoB configuration flags that hold part of the time, e.g. conditionEnemyElectrocuted; everything is "
                          "measured without and with them")
UPTIME = {"type": "number", "minimum": 0, "maximum": 1, "description": "Share of the time 'sometimes' holds, default 0.3 (a guess)"}

TOOLS = {
    "list_builds": (list_builds, "List saved Path of Building (PoE2) builds.", schema({})),
    "stats": (stats, "Life, resistances, attributes, spirit, augments and instilled notable, DPS of the main or given "
              "skill, skill setup, supports that block each other and effects PoB does not count.",
              schema(dict(COMMON, skill=SKILL, conditions=CONDITIONS))),
    "skills": (skills, "Every skill of the build side by side: damage to a boss and to a normal enemy, mana and Runic Ward cost, how many "
               "enemies it reaches, and what PoB leaves out. Use it to choose the skill for bosses and for maps.",
               schema({"build": COMMON["build"], "loadout": COMMON["loadout"], "conditions": CONDITIONS})),
    "weak_spots": (weak_spots, "Why does the character die, worst first with a fix (resistances, weakest hit, bleeding and other ailments, mana that "
                   "runs out, flasks that cost life, Runic Ward), and which numbers are wasted (resistance over the cap, penetration, accuracy).",
                   schema({"build": COMMON["build"], "conditions": CONDITIONS})),
    "best_supports": (best_supports, "Best support gems for a skill by PoB DPS, and which ones PoB does not calculate. Also for a skill that "
                      "holds others or sits inside one (Mirage Deadeye): both damages, its duration and what fits a free socket.", schema(
        dict(COMMON, skill=SKILL,
             sockets={"type": "integer", "minimum": 1, "maximum": 5, "description": "Support sockets, default 5"},
             exclude=text_property("Support families to leave out. Default 'Hit and Run,Ambrosia'; empty = none"),
             lineage={"type": "string", "enum": ["0", "1"], "description": "1 = include lineage supports"},
             top={"type": "integer", "description": "Strongest singles to search, default 30, 0 = all (slow)"}),
        ["skill"])),
    "compare_item": (compare_item, "What changes if an item is equipped: DPS, life, resistances, attributes, spirit.",
                     schema(dict(COMMON, skill=SKILL,
                                 item=text_property("Item text: Ctrl+C from the game or trade site, or PoB item text"),
                                 slot=text_property("Only this slot, e.g. Ring 1")), ["item"])),
    "import_character": (import_character, "Refresh a build from the live character (tree, jewels, items, skills) "
                         "with PoB's own import code, no window. The old file is backed up. Uses the login made in "
                         "PoB's Import tab. Says what each change did to damage and EHP. Ends with the output of stats.",
                         schema({"build": text_property("Build file name, default " + DEFAULT_BUILD),
                                 "character": text_property("Character name, default " + config.CHARACTER)})),
    "find_upgrades": (find_upgrades, "Search the trade site for one slot, for the modifiers PoB finds best on this character, "
                      "equip every listing found in PoB and return the best per price step, with links. Keeps "
                      "resistances, attributes, spirit, speed and charms. Then compares the best ones and the worn item IN FINAL FORM: with quality, "
                      "catalysts, runes, the instilled notable and runeforging, their price included, and the odds of a bone or reforging. "
                      "For rings it also tries two at once. Flasks and charms are listed, not ranked. "
                      "Read-only. Takes 1-5 minutes (paced requests); listings under 30 min old are reused.",
                      schema({"slot": text_property("Kind of item: " + ", ".join(KINDS) + "; or the name of any base. Not needed with base"),
                              "max_price": {"type": "number", "description": "Highest price in exalted, default %d"
                                            % max(config.BUDGETS)},
                              "level": {"type": "integer", "description": "Highest required level, default the "
                                        "character's"},
                              "fresh": {"type": "boolean", "description": "true = search again even if recent"},
                              "login": {"type": "boolean", "description": "true = search with the login made in PoB (one "
                                        "search by total value); default: trade_login in config.json"},
                              "base": text_property("Only this base type, any the game has, e.g. Kamasan Tiara"),
                              "require": {"type": "array", "items": {"type": "string"}, "description": "Modifiers the "
                                          "item must have, as written on an item; the number is the least accepted"},
                              "min_es": {"type": "integer", "description": "Least energy shield on the item (armour)"},
                              "min_ev": {"type": "integer", "description": "Least evasion on the item (armour)"},
                              "build": COMMON["build"]})),
    "check_set": (check_set, "Equip several items TOGETHER and report the total change and what breaks. Use before "
                  "recommending more than one purchase: find_upgrades measures every listing alone.",
                  schema({"items": {"type": "array", "items": {"type": "string"}, "description": "Each one: the name of a "
                                    "listing found by find_upgrades, optionally '+ Greater Storm Rune' for its empty sockets "
                                    "and '@ Ring 2' for the slot; or item text, optionally after a line 'slot: Ring 2'"},
                          "build": COMMON["build"]}, ["items"])),
    "best_set": (best_set, "The best set of items for a whole budget out of the listings find_upgrades has saved, measured together, with the order "
                 "to buy in. One item can bring back what another loses. Makes no trade search; run find_upgrades for the slots first. "
                 "Takes about a minute.",
                 schema({"budget": {"type": "number", "description": "Exalted for the whole set"},
                         "slots": {"type": "array", "items": {"type": "string"}, "description": "Kinds of items, default all that were searched"},
                         "hours": {"type": "number", "description": "Oldest search used, default 48"},
                         "damage_first": {"type": "boolean", "description": "true = EHP hardly counts"}, "build": COMMON["build"]}, ["budget"])),
    "passive_value": (passive_value, "What passives are worth per point: the weakest allocated ones and the best "
                      "guide passives not taken yet. passive_swaps looks at the whole tree.",
                      schema({"build": COMMON["build"], "skill": SKILL,
                              "guide_build": text_property("Build holding the guide's trees, default " + config.GUIDE_BUILD),
                              "loadout": text_property("Guide loadout to compare with, e.g. Hybrid Endgame"),
                              "conditions": CONDITIONS})),
    "passive_swaps": (passive_swaps, "Every notable near the allocated tree (not only the guide's), a plan for the next points and "
                      "swaps of allocated passives, each measured as a whole.",
                      schema({"build": COMMON["build"], "conditions": CONDITIONS, "sometimes": SOMETIMES, "uptime": UPTIME,
                              "points": {"type": "integer", "description": "Plan this many new points, default 0"},
                              "near": {"type": "integer", "description": "Most points on the way to a notable, default 5"}})),
    "instill_value": (instill_value, "Notables to instill on the worn amulet: gain, price of the emotions and the uptime from "
                      "which each beats the worn one. Use before recommending an instill.",
                      schema({"build": COMMON["build"], "conditions": CONDITIONS, "sometimes": SOMETIMES, "uptime": UPTIME,
                              "max_price": {"type": "number", "description": "Highest total price in exalted"}})),
    "augment_value": (augment_value, "Every rune (also Kalguuran and Ancient), soul core and idol for the sockets of a worn item, or of one to buy: "
                      "gain, price and the best for its price. Run it with item for any armour or weapon you recommend.",
                      schema({"slot": {"type": "string", "enum": ["weapon", "helmet", "body", "gloves", "boots"]},
                              "build": COMMON["build"], "conditions": CONDITIONS,
                              "item": text_property("An item that is not worn yet: a listing found by find_upgrades or its text; replaces the working copy"),
                              "owned": {"type": "array", "items": {"type": "string"}, "description": "Augments the user has already: they count as free"},
                              "max_price": {"type": "number", "description": "Highest price in exalted"}}, ["slot"])),
    "craft_odds": (craft_odds, "Is a Normal, Magic or Rare item worth crafting on: which modifiers to keep, the best that can roll, odds and cost to beat "
                   "the worn item, plans that combine every orb (Fracturing too), omen, essence, bone, catalyst and reforging material, when to stop. Odds are rough "
                   "(community weights). Takes about a minute.",
                   schema({"item": text_property("Item text with its item level; best the advanced copy (Ctrl+Alt+C), which lists every modifier apart"),
                           "slot": text_property("Slot to compare with, e.g. Ring 1; default the first that fits"),
                           "goal": {"type": "number", "description": "Score (damage % + weighted EHP %) to reach over the worn "
                                    "item, default 5"},
                           "worth": {"type": "number", "description": "What reaching the goal is worth in exalted; limits the plans, "
                                     "default 300"},
                           "runes": {"type": "array", "items": {"type": "string"}, "description": "Augments to put in the "
                                     "sockets of both items, for a fair comparison"},
                           "bloodvial": {"type": "number", "description": "Price in exalted of the Bloodvial for this item, to plan with it"},
                           "spare_attributes": {"type": "number", "description": "Missing attribute points that can be fixed "
                                                "elsewhere, default 0"},
                           "conditions": CONDITIONS, "build": COMMON["build"]}, ["item"])),
    "spirit_options": (spirit_options, "Persistent skills (heralds, buffs) the free spirit allows, what they do and what PoB counts.",
                       schema({"build": COMMON["build"], "conditions": CONDITIONS,
                               "spirit": {"type": "integer", "description": "As if this much spirit were free"}})),
    "simulate_set": (simulate_set, "Another guide loadout (tree, jewels, skills) with the worn equipment and the given items: total "
                     "change, price, and the resistances, attributes or spirit still missing. Use before advising a new stage.",
                     schema({"loadout": text_property("Guide loadout, e.g. Mana Aspirational"),
                             "items": {"type": "array", "items": {"type": "string"}, "description": "As for check_set"},
                             "mods": {"type": "array", "items": {"type": "string"}, "description": "Modifiers for effects PoB "
                                      "does not calculate, e.g. 'Gain 92% of Damage as Extra Lightning Damage'"},
                             "conditions": CONDITIONS, "build": COMMON["build"],
                             "guide_build": text_property("Build holding the guide, default " + config.GUIDE_BUILD)}, ["loadout"])),
    "campaign_rewards": (campaign_rewards, "Permanent campaign rewards (spirit, resistances, life...) that the build does "
                         "not have.", schema({"build": COMMON["build"]})),
    "search_item": (search_item, "Cheapest listings of a named base or unique: trial keys, jewels, uniques. Read-only.",
                    schema({"name": text_property("Base type (e.g. Inscribed Ultimatum) or unique name"),
                            "unique": {"type": "boolean", "description": "true = name is a unique item"},
                            "min_ilvl": {"type": "integer", "description": "Least item level"},
                            "max_price": {"type": "number", "description": "Highest price in exalted"},
                            "require": {"type": "array", "items": {"type": "string"},
                                        "description": "Required modifiers; the number is the least accepted"},
                            "links": {"type": "boolean", "description": "true = also print the (long) link of every "
                                      "listing; default: one short link and a page in data/"}}, ["name"])),
    "prices": (prices, "Prices in exalted from poe.ninja: currency, essences, omens, runes and uniques. Sends no search to the trade site.",
               schema({"names": text_property("Names or parts of names, comma separated")}, ["names"])),
    "what_next": (what_next, "Everything to improve now in one list: passives, jewel sockets nearby, instill, runes, gem levels, quality, runeforging, catalysts, desecrating and reforging the worn items, and the results of the last "
                  "find_upgrades, with the best ones measured together. Makes no trade search. Takes 1-3 minutes.",
                  schema({"build": COMMON["build"], "conditions": CONDITIONS, "sometimes": SOMETIMES, "uptime": UPTIME,
                          "budget": {"type": "number", "description": "Exalted, default the highest budget in config.json"},
                          "damage_first": {"type": "boolean", "description": "true = order by damage, EHP hardly counts"}})),
    "fix_requirements": (fix_requirements, "Attributes an item (or the worn gear) lacks and how to get them: passives to switch, runes and "
                         "what they cost, a spare amulet for equipping. Use before recommending an item with an attribute requirement.",
                         schema({"item": text_property("Item text, or the name of a listing found by find_upgrades; default: what is worn"),
                                 "slot": text_property("Slot for the item, e.g. Ring 1"), "conditions": CONDITIONS,
                                 "build": COMMON["build"]})),
    "try_changes": (try_changes, "Measure any combination of changes TOGETHER, in one call: items, runes, passives to take or refund, an instilled notable, supports, "
                    "skills on or off, gem levels, quality, catalysts. Says the total and what each step adds, the price, and what breaks. Use it instead of a script.",
                    schema({"changes": {"type": "array", "items": {"type": "string"}, "description": "Each one 'kind: what'. item: Dusk Joy @ Ring 2 (as for check_set, or item text) | "
                                        "rune: Greater Storm Rune @ Weapon 1 2 | take: Acceleration | refund: Flow State | instill: Stormkeeper | supports: Lightning Arrow = "
                                        "Rapid Attacks II, Fork (all of them) | skill: Herald of Ice | off: Attrition | on: Attrition | gem level: Lightning Arrow = 21 | "
                                        "gem quality: Lightning Arrow | quality: Helmet | catalyst: Esh's @ Ring 1"},
                            "conditions": CONDITIONS, "sometimes": SOMETIMES, "uptime": UPTIME, "build": COMMON["build"],
                            "save": {"type": "boolean", "description": "true = keep the result as build=working for the other tools"}}, ["changes"])),
    "check_in": (check_in, "START HERE when the user changed something or asks what to improve now: imports the live character, says what changed since the last check and "
                 "what it did, and lists the next improvements (what_next). Takes 1-2 minutes.",
                 schema({"build": COMMON["build"], "character": text_property("Default: " + str(config.CHARACTER)), "conditions": CONDITIONS, "sometimes": SOMETIMES,
                         "uptime": UPTIME, "budget": {"type": "number", "description": "Exalted, default the highest budget in config.json"},
                         "damage_first": {"type": "boolean", "description": "true = order by damage, EHP hardly counts"}})),
    "mod_values": (mod_values, "What each modifier and pair of modifiers adds to the price of a kind of item, learned from every price and listing seen so far, and how "
                   "far to trust it. Sends no search. Use it to say why an item is worth something or what to craft for.",
                   schema({"item_class": text_property("As on the item: Rings, Amulets, Bows... Without it the best few of every kind")})),
    "wear_items": (wear_items, "Make a working copy of the build with items and runes put on (bought but not imported yet, or planned). "
                   "Other tools then take build=working. The saved build is not changed.",
                   schema({"items": {"type": "array", "items": {"type": "string"}, "description": "As for check_set"},
                           "augments": {"type": "array", "items": {"type": "string"}, "description": "e.g. 'Greater Adept Rune @ Body "
                                        "Armour 1' (slot and socket number)"}, "build": COMMON["build"]})),
    "gem_quality": (gem_quality, "What 20% quality does on each skill gem: gain, price, and the effects PoB does not count.",
                    schema({"build": COMMON["build"], "conditions": CONDITIONS})),
    "polish": (polish, "What can be raised on the worn things without new items: gem levels the character can use, weapon and armour "
               "quality, runeforged bases (Runic Ward) and catalysts, with prices.", schema({"build": COMMON["build"], "conditions": CONDITIONS})),
    "condition_value": (condition_value, "What each fight condition (shocked enemy, Onslaught, blinded enemy...) adds to damage and EHP while it "
                        "holds. Use it to know which one is worth causing.", schema({"build": COMMON["build"], "conditions": CONDITIONS})),
    "affinity_value": (affinity_value, "What every affinity (jewel Pale Sovereign's Demand) gives with the worn items and which bonus comes next.",
                       schema({"build": COMMON["build"], "conditions": CONDITIONS})),
    "weapon_set_value": (weapon_set_value, "Is a second weapon set worth it: passives swapped for one skill only (weapon set points) and saved "
                         "listings that are better for one skill.",
                         schema({"build": COMMON["build"], "conditions": CONDITIONS,
                                 "near": {"type": "integer", "description": "Most points on the way to a notable, default 5"},
                                 "budget": {"type": "number", "description": "Most exalted for a weapon, default 300"}})),
    "timeless_value": (timeless_value, "Is a Timeless jewel worth a socket: value of an average and of the best jewel, or with seen the exact value of "
                       "one that is in the socket. What a seed gives is not published, so seeds cannot be looked up.",
                       schema({"build": COMMON["build"], "conditions": CONDITIONS, "socket": text_property("Number of the socket, as in Jewel 36634"),
                               "seen": {"type": "object", "additionalProperties": {"type": "string"},
                                        "description": "What the game shows with the jewel in: {old notable: new passive}. Needs socket"}})),
    "price_item": (price_item, "What people ask for an item like this one: same special modifiers, similar rolls, corrupted and not "
                   "corrupted apart. Up to three trade searches. Use this, not search_item, to price an item the user has.",
                   schema({"item": text_property("Item text, best the advanced copy (Ctrl+Alt+C)")}, ["item"])),
    "sell_plan": (sell_plan, "Before selling a Rare, Magic or Normal (blank) item: sell as it is, or improve it cheaply first? Simulates orbs, omens, essences "
                  "and bones, prices every result by what buyers pay for such combinations and gives the net profit, the risk and "
                  "when to stop. Up to 14 paced trade requests: can take 5 minutes.",
                  schema({"item": text_property("Item text, best the advanced copy (Ctrl+Alt+C)"),
                          "max_cost": {"type": "number", "description": "Most exalted to spend on it, default 100"},
                          "price": {"type": "number", "description": "What it lists for as it is, in exalted, if known (saves the search)"},
                          "refresh": {"type": "integer", "description": "Most combination prices to ask for, default 4; 0 = saved ones only"},
                          "build": COMMON["build"]}, ["item"])),
    "sales": (sales, "The user's own listings and sales: what is open, what sold and for how much. sell_plan uses the real share of the asking "
              "price once five sales are known. Items with a price note are added by triage_items, and the user marks items in the stash_map window. action=rules gives the rules learned from the sales and the data behind them: read it for patterns the greedy rules miss, and say how few sales they rest on. Writes only the ledger of the sales.",
              schema({"action": {"type": "string", "enum": ["list", "sold", "withdrawn", "rules"], "description": "default list"},
                      "item": text_property("Name of the listed item, for sold and withdrawn"),
                      "price": text_property("What it sold for, e.g. '2 chaos'; default: what it was listed for")})),
    "combos": (combos, "Modifier combinations that buyers look for, per item class, with what people ask for them now. Use it to know "
               "what to pick up, keep or craft for sale. Without a class: the best paid ones known.",
               schema({"item_class": text_property("As on the item: Rings, Amulets, Belts, Boots, Gloves, Helmets, Body Armours, Bows..."),
                       "refresh": {"type": "integer", "description": "Most missing or old prices to ask for (2 requests each), default 4"},
                       "learn": {"type": "boolean", "description": "true = look for new combinations on expensive listings (about 10 "
                                 "more requests)"}})),
    "corrupt_value": (corrupt_value, "What a Vaal Orb could add to an item and what it could take away, measured in PoB.",
                      schema({"item": text_property("Item text, or the name of a found listing; default: the item worn in slot"),
                              "slot": text_property("e.g. Weapon 1"), "augment": text_property("Augment for the extra socket"),
                              "conditions": CONDITIONS, "build": COMMON["build"]})),
    "rebuild_guide": (rebuild_guide, "Rebuild the Maxroll guide loadouts as a PoB build and check every tree node.",
                      schema({"planner": text_property("Maxroll planner id"),
                              "name": text_property("Build file name, default " + config.GUIDE_BUILD),
                              "active": text_property("Loadout opened by default"),
                              "overwrite": {"type": "boolean", "description": "Replace an existing file (backed up)"}})),
    "stash_map": (stash_map, "Opens a window for the user, who can collect a tab by hand (PrintScreen, then Ctrl+C on each item: nothing is sent to the game), "
                  "price it, import, set options and mark sales without an agent. It shows the last collected tab with a price on every item; "
                  "what is collected there is priced with triage_items file=data/stash_open.txt and plan=true.", schema({})),
    "stash": (stash, "The user's stash tabs as data, without the window: read, price, import and mark them. Tab 1 is the one collected by hand, 'public ...' those imported from "
              "the trade site. tabs: a line per tab. items: a table (filter with show, find, min_worth). todo: what to list, reprice, or settle as sold, the most money first. item: everything known about one, with its text for sell_plan, "
              "price_item or compare_item. price: prices one tab, or all with something unpriced, IN THE BACKGROUND with the options of the window; import: reads the public tabs again in the background "
              "and says what is no longer there (sold or moved: ask the user before marking). status, stop: of that job. mark: what the user says happened to an item. "
              "Only the user sells or lists: this writes to files in data/ only, and an open window follows by itself.",
              schema({"action": {"type": "string", "enum": ["tabs", "items", "item", "todo", "price", "import", "status", "stop", "mark"], "description": "default tabs"},
                      "tab": text_property("Name of a tab; default all"),
                      "item": text_property("For item and mark: the ref from items, as 'public 19@0,10', or words only one item has"),
                      "show": {"type": "string", "enum": ["all", "waiting", "unlisted", "listed", "overpriced", "underpriced", "uncertain", "marked", "equip", "craft", "sell",
                                                          "check", "base", "salvage", "disenchant", "keep"], "description": "unlisted: worth selling, no price on it yet; over/underpriced: "
                               "listed far from the estimate"},
                      "find": text_property("Words in the name, class or modifiers"),
                      "min_worth": {"type": "number", "description": "Least estimate in exalted"},
                      "limit": {"type": "integer", "description": "Most rows, default 40"},
                      "state": {"type": "string", "enum": ["listed", "sold", "withdrawn", "undo", "salvaged", "disenchanted", "removed", "back"],
                                "description": "For mark. salvaged, disenchanted and removed take it off the tab; for an item that an import no longer found: sold, or removed when it was not sold; back returns the last one taken off (of tab, default the first tab)"},
                      "price": text_property("For mark listed or sold, e.g. '2 chaos'"),
                      "off": {"type": "boolean", "description": "With sold: also take it off the tab"}})),
    "triage_items": (triage_items, "For collected items: equip, sell (approximate price), keep as base, salvage or "
                     "disenchant. Default items: the newest collected or scanned list in data/. Trade searches are paced, so a call "
                     "can take minutes; call again for the rest (prices are cached 6 h).",
                     schema({"items": text_property("Item texts separated by a line =====, instead of the file"),
                             "file": text_property("Items file"), "build": COMMON["build"],
                             "min_sell": {"type": "number", "description": "Worth listing from this many exalted, default 2"},
                             "prices": {"type": "boolean", "description": "false = only the upgrade check, no network"},
                             "max_searched": {"type": "integer", "description": "Trade-priced items per call, default 8"},
                             "plan": {"type": "boolean", "description": "true = also try on each item whether crafting first pays, and answer with one table"},
                             "max_cost": {"type": "number", "description": "With plan: most exalted to spend on one item, default 100"}})),
}

# calls that change a build or the working copy: those that come later wait for them, unless they read no build
CHANGES = {"import_character": None, "check_in": None, "rebuild_guide": None, "wear_items": None, "augment_value": "item", "try_changes": "save"}  # only with this argument
NO_BUILD = {"prices", "mod_values", "search_item", "price_item", "sales", "combos", "stash", "stash_map"}


def changes_build(name, arguments):
    return name in CHANGES and (CHANGES[name] is None or bool(arguments.get(CHANGES[name])))
