"""Sort collected items: equip, craft and sell, sell (with an approximate price), keep as a crafting base, salvage or disenchant.

Usage: python -m poe2.items.triage [ITEMS_FILE] [--build NAME] [--min-sell EXALTED] [--no-upgrades] [--no-prices] [--plan [MAX_COST]]
--plan also tries on every item whether crafting first pays (as sell_plan does) and answers with one table.
Default items file: the newer of data/stash_items.txt (collect_items.py) and data/stash_raw.txt.
The report is also saved to data/triage_report.md.
"""
import argparse, contextlib, json, os, re, sys, time

from poe2.core import builds, cli, config, store
from poe2.items import estimates
from poe2.items.items import bare, parse, read_items
from poe2.crafting import sell_plan
from poe2.trade import combos, price_item, rolls, sales, worth as learned
from poe2.trade.history import CHEAP, History
from poe2.trade.uses import Uses
from poe2.trade.market import CATEGORIES, MORE, Market, MarketError, RateLimited
from poe2.core.measure import text_file
from poe2.core.pob_engine import installed
from poe2.core.pob_worker import Worker

ROOT = config.ROOT
ITEMS = os.path.join(ROOT, "data", "stash_items.txt")
SCANNED = os.path.join(ROOT, "data", "stash_raw.txt")
REPORT = os.path.join(ROOT, "data", "triage_report.md")
DETAILS = os.path.join(ROOT, "data", "triage_items")  # the same for the app, in the database
OPEN, TABS = os.path.join(ROOT, "data", "stash_open.txt"), os.path.join(ROOT, "data", "tabs")  # Tab 1 and the other tabs of it
BASE_CLASSES = {"Bows", "Quivers", "Helmets", "Body Armours", "Gloves", "Boots", "Rings", "Amulets", "Belts", "Jewels"}
MIN_BASE_ILVL = 75
FEW, APART = 10, 10  # with fewer listings than this, one that asks this many times the price makes the price doubtful
ARMOUR = {"Helmets", "Body Armours", "Gloves", "Boots"}  # the build wants evasion bases
WEAPONS_MARTIAL = {"Bows", "Crossbows", "Quarterstaves", "Spears", "One Hand Maces", "Two Hand Maces", "Talismans"}
WEAPONS_CASTER = {"Wands", "Staves", "Sceptres"}
PROGRESS = "PROGRESS "  # starts the lines that the app reads
ORDER = ["EQUIP", "CRAFT", "SELL", "CHECK", "BASE", "SALVAGE", "DISENCHANT", "KEEP"]


def details_of(path):
    """Where the prices of an items file are kept: each tab of the app has its own, and other lists do not write over them."""
    path = os.path.abspath(path)
    if path == OPEN:
        return DETAILS
    return os.path.splitext(path)[0] + ("" if os.path.dirname(path) == TABS else ".prices")


def default_items():
    found = [p for p in (ITEMS, SCANNED) if os.path.exists(p)]
    return max(found, key=os.path.getmtime) if found else ITEMS


def amount(market, value):
    divine = market.divine()
    return "%.1f div" % (value / divine) if value >= divine else "%.2g ex" % value if value < 10 else "%.0f ex" % value


def upgrades(engine, build_xml, items):
    """item index -> upgrade numbers from PoB, for the equippable ones."""
    with text_file([i["text"] for i in items]) as path:
        text = engine.run("triage.lua", build_xml, {"items": path, "off": config.DISABLED})
    found = {}
    for line in text.splitlines():
        index, slot, dps, ehp, replaced, warnings, level, character = line.split("\t")
        found[int(index) - 1] = {"slot": slot, "dps": float(dps), "ehp": float(ehp), "replaced": replaced,
                                 "warnings": warnings, "level": int(level), "character": int(character)}
    return found


def crafting_base(item):
    """Worth asking what it sells for as something to craft on, whatever the own build needs."""
    if item["class"] not in CATEGORIES or item["corrupted"] or item["unidentified"]:
        return False
    if item["rarity"] == "Normal":
        return price_item.exceptional(item) or item["ilvl"] >= 80
    return bool(item["fractured"]) and item["rarity"] in ("Magic", "Rare")


def urgency(item):
    """Which items are asked about first when there are more than one call may search for."""
    return (0 if item["fractured"] or price_item.exceptional(item) else 1 if item["rarity"] in ("Rare", "Unique") else 2 if item["rarity"] == "Magic" else 3)


def promise(market, book, history, item, looks=None):
    """About what an item may be worth in exalted, from what is known without a search. Only for the order: the trade site allows few
    searches, so the items that can matter most come first. looks: what the price models of estimates.py say, which is better than a guess
    from the rarity or from items that are a little like it."""
    if item["unidentified"]:
        return 0.0
    known = item.get("grade")
    if known and looks is None and urgency(item):
        guesses = [known["typical"]]  # better than a guess from the rarity: the first half of the searches then finds four fifths of the value
    else:
        guesses = [(20.0, 4.0, 1.0, 0.0)[urgency(item)] if looks is None or urgency(item) == 0 else looks / estimates.PER_PRICE]
    guesses.append(asked(market, item) or 0)  # the user thought about this price
    try:
        if item["rarity"] == "Unique":
            guesses.append((market.unique(item) or {}).get("typical") or 0)
        guesses.append(combos.promise(book, item))
    except MarketError:
        pass  # no exchange rate now
    if known:
        return max(guesses + [known["typical"]])
    if looks is not None:
        return max(guesses)
    guesses.append(history.like(item) or 0)
    low = rolls.weak(item)
    return max(guesses) + 0.5 * sum(mod not in low for mod in item["mods"])


def asked(market, item):
    """What the user asks for the item in its note, in exalted, or None."""
    found = re.match(r"~\S+ ([\d.]+)(?:/([\d.]+))? (\S+)", item["note"])
    try:
        rate = market.rate(found.group(3)) if found and market else None
    except MarketError:
        rate = None
    return float(found.group(1)) / float(found.group(2) or 1) * rate if rate and float(found.group(2) or 1) else None


def saved(market, item):
    """Whether every price it needs is still known, so that no search is made."""
    return ((not worth_pricing(item) or market.remembers(market.gear_key(item)))
            and (not crafting_base(item) or market.remembers(price_item.base_key(item))))


def worth_pricing(item):
    # a jewel is worth what its modifiers are: one is enough, and the item level says nothing
    if item["rarity"] == "Unique":  # searched by name: also flasks, charms and what else has no category
        return True
    if item["class"] in ("Tablet", "Tablets", "Charms"):  # flasks, waystones and relics only when asked for by hand: most are worth nothing
        return bool(item["mods"]) and item["rarity"] in ("Magic", "Rare")
    return item["class"] in CATEGORIES and (item["rarity"] == "Rare" or item["rarity"] == "Magic" and (
        bool(item["mods"]) if item["class"] == "Jewels" else len(item["mods"]) >= 2 and item["ilvl"] >= MIN_BASE_ILVL))


def breakdown(market, item):
    """What destroying the item gives, or None. market=None: without shard values."""
    if item["class"] not in CATEGORIES or item["class"] == "Jewels":
        return None
    salvage = []
    if item["sockets"]:
        worth = market and market.ninja().get("artificer's orb", 0) / 10
        salvage.append("Artificer's Shard" + (" (~%.2g ex each)" % worth if worth else ""))
    if item["quality"]:
        orb = ("Blacksmith's Whetstone" if item["class"] in WEAPONS_MARTIAL else
               "Arcanist's Etcher" if item["class"] in WEAPONS_CASTER else "Armourer's Scrap")
        salvage.append(orb)
    if salvage:
        return "SALVAGE", "at the Salvage Bench: " + ", ".join(salvage)
    if item["rarity"] in ("Magic", "Rare"):
        shard = "Transmutation" if item["rarity"] == "Magic" else "Regal"
        return "DISENCHANT", "at the caster vendor: %s Shard" % shard
    return None


def judge(market, item, upgrade, min_sell, price_it, known=None):
    """known: a price from the history, used instead of a search."""
    notes = []
    if upgrade:
        gain = "%s instead of %s: DPS %+.0f%%, EHP %+.0f%%" % (upgrade["slot"], upgrade["replaced"],
                                                             upgrade["dps"], upgrade["ehp"])
        better = (upgrade["dps"] >= 2 and upgrade["ehp"] >= -3) or (upgrade["ehp"] >= 5 and upgrade["dps"] >= -1)
        if better and not upgrade["warnings"] and upgrade["level"] <= upgrade["character"]:
            return "EQUIP", gain, None
        if upgrade["dps"] >= 5 or upgrade["ehp"] >= 10:
            notes.append("possible upgrade (%s%s%s)" % (
                gain, "; " + upgrade["warnings"] if upgrade["warnings"] else "",
                "; needs level %d" % upgrade["level"] if upgrade["level"] > upgrade["character"] else ""))
    if item["unidentified"]:
        return "CHECK", "unidentified: identify it first", None

    stack = market.stackable(item) if price_it is not False and item["class"] not in CATEGORIES and item["class"] not in MORE and item["rarity"] != "Unique" else None
    if stack:
        text = "%s%s" % (amount(market, stack["total"]),
                         " (%d x %s)" % (item["stack"], amount(market, stack["each"])) if item["stack"] > 1 else "")
        return ("SELL" if stack["total"] >= min_sell else "KEEP"), text + " [%s]" % stack["source"], stack["total"]

    price = known
    if known is None and price_it and worth_pricing(item):
        price = market.gear(item)
    if price_it and crafting_base(item):
        base_price = price_item.as_base(market, item)
        if (base_price.get("typical") or 0) > ((price or {}).get("typical") or 0):
            price = base_price
    base = (item["rarity"] in ("Normal", "Magic") and item["class"] in BASE_CLASSES and item["ilvl"] >= MIN_BASE_ILVL
            and not item["corrupted"] and (item["class"] not in ARMOUR or item["evasion"]))
    item["worth"], item["price"] = (price or {}).get("typical"), price
    destroy = breakdown(None if price_it is False else market, item)
    if known and known["history"] == "cheap" and known["typical"] < min_sell:  # a prediction: never a reason to destroy
        return "KEEP", "; ".join(["probably worth little, not searched: " + known["how"]] + notes), known["typical"]
    # never advise destroying something that could be valuable and has no price
    if price is None and (worth_pricing(item) or crafting_base(item)):
        notes.append("no price: check before destroying it" +
                     ("; if it is weak, %s" % destroy[1] if destroy else ""))
        return "CHECK", "; ".join(notes), None
    if price and price.get("typical") is not None:
        text = "~%s (from %s; %s%s)" % (amount(market, price["typical"]), amount(market, price["low"]),
                                       "%s listings, " % price["matches"] if price["matches"] is not None else "", price["how"])
        if price["typical"] >= min_sell:
            if price["matches"] is not None and price["matches"] < 4:
                return "CHECK", "few comparable listings: " + "; ".join([text] + notes), price["typical"]
            if price["matches"] is not None and price["matches"] < FEW and (price.get("high") or 0) >= APART * price["typical"]:
                return "CHECK", "few comparable listings, and they differ up to %s: " % amount(market, price["high"]) + "; ".join([text] + notes), price["typical"]
            return "SELL", "; ".join([text] + notes), price["typical"]
        notes.append("on trade only " + text)
        mine = asked(market, item) if price_it is not False else None
        if mine and mine >= max(min_sell, 3 * price["typical"]):  # the user thought about this price: one of the two is wrong
            return "CHECK", "; ".join(["you ask %s for it, much more than similar ones: look before destroying it" % amount(market, mine)] + notes), price["typical"]
    elif price:
        return "CHECK", "; ".join(["no comparable listing (%s)" % price["how"]] + notes), None

    if notes and notes[0].startswith("possible upgrade"):
        return "CHECK", "; ".join(notes), None
    if base:
        return "BASE", "; ".join(["ilvl %d, %s" % (item["ilvl"], item["base"])] + notes), None
    if destroy and (price or {}).get("history"):  # the price of another item: a reason to keep it cheap, never one to destroy it
        return "KEEP", "; ".join(["worth little if it is like that other item; search it before destroying it"] + notes), price["typical"]
    if destroy:
        return destroy[0], "; ".join([destroy[1]] + notes), None
    if price is None and item["rarity"] == "Normal" and item["class"] in dict(CATEGORIES, **MORE) and "(enchant)" not in item["text"]:
        return "KEEP", "; ".join(["a plain base without modifiers: worth no more than its base"] + notes), None
    if price is None:  # nothing is known about it: not the same as worth little
        return "CHECK", "; ".join(notes) or "no price or rule for %s: look at it yourself" % (item["class"] or "this item"), None
    return "KEEP", "; ".join(notes), None


def craft_first(engine, build_xml, market, book, item, most, sells_at):
    """(what crafting adds, for the table; the plan or None; why there is none)"""
    if item["corrupted"] or item["unidentified"] or item["class"] not in CATEGORIES or item["rarity"] == "Unique":
        return "-", None, "corrupted: it cannot be changed" if item["corrupted"] else "identify it first" if item["unidentified"] else "this kind is not crafted on"
    if item["worth"] is None:
        return "not tried: no price", None, "not tried: the item has no price yet"
    try:
        plan, why = sell_plan.quick(engine, build_xml, market, book, item["text"], item["worth"], most, sells_at)
    except (ValueError, RuntimeError, MarketError) as error:
        why = "not tried: " + str(error).strip().splitlines()[-1][:120]
        return why, None, why
    return ("+%.0f ex for ~%.0f ex" % (plan.net, plan.cost) if plan else "no"), plan, why


def detail(market, book, item, verdict, why, craft, sells_at):
    """One item for DETAILS. craft: what craft_first gave, or None when crafting was not asked for"""
    price, extra, plan = item.get("price"), None, None
    if craft:
        extra, plan = {"says": craft[0], "why": craft[2]}, craft[1]
    if plan:
        extra.update(net=plan.net, cost=plan.cost, better=plan.better, worse=plan.worse,
                     steps=[{"name": step.name, "cost": step.cost, "stop": None if number == 0 or stop == float("inf") else stop / sells_at}
                            for number, (step, stop) in enumerate(zip(plan.steps, plan.stops))],
                     hits=[{"chance": chance, "name": combo.name, "needs": combos.words(combo)} for combo, chance in plan.finds])
    near = book and not item["corrupted"] and not item["unidentified"] and item["rarity"] in ("Normal", "Magic", "Rare")
    return {"text": item["text"], "title": item["title"], "class": item["class"], "rarity": item["rarity"], "ilvl": item["ilvl"], "corrupted": item["corrupted"],
            "unidentified": item["unidentified"], "verdict": verdict, "why": why, "worth": item.get("worth"), "price": price, "craft": extra,
            "listed": asked(market, item), "grade": item.get("grade"), "uses": item.get("uses") or [], "closest": combos.closest(book, item, item.get("worth")) if near else []}


def table(market, rows):
    """rows: [(verdict, title, price or None, what crafting adds, details)]"""
    cell = lambda text: str(text).replace("|", "/")
    lines = ["| Do | Item | Sells for | Craft first | Details |", "|---|---|---|---|---|"]
    return lines + ["| %s |" % " | ".join(map(cell, (verdict, title, "~" + amount(market, worth) if worth is not None else "?", extra, why)))
                    for verdict, title, worth, extra, why in rows]


class Run:
    """One sorting of a list of items: which are asked about first, what was found, and where that is kept."""

    def __init__(self, items, market, engine=None, build_xml=None, min_sell=2.0, prices=True, save=True, plan_cost=None, progress=None, uses=None, details_file=None, new=False):
        """The arguments of triage()."""
        self.items, self.market, self.engine, self.build_xml = items, market, engine, build_xml
        self.min_sell, self.prices, self.save, self.plan_cost, self.progress = min_sell, prices, save, plan_cost, progress
        self.problem = None  # why the trade site is not asked any more
        self.found = {}      # item number -> what Path of Building says about wearing it
        self.files = details_file if isinstance(details_file, list) else [details_file or DETAILS] * len(items)
        self.old = {bare(d["text"]): d for path in dict.fromkeys(self.files) for d in (store.load(path).get("items", []) if save and prices else [])}
        had = lambda item: self.old.get(bare(item["text"]), {}).get("state") == "done"
        self.todo = [n for n, item in enumerate(items) if not (new and had(item))]  # the others stay as they are
        if engine and self.todo:
            if progress:
                progress({"phase": "Path of Building compares the items with what you wear"})
            better = upgrades(engine, build_xml, [items[n] for n in self.todo])
            self.found = {self.todo[k]: gain for k, gain in better.items()}
        self.book = combos.Book(market) if prices else None
        self.history = History(market) if prices else None
        if prices:
            market.skim = True
        self.weights = learned.model(market) if prices else None  # what modifiers are worth, learned from earlier prices
        for item in items:
            item["grade"] = learned.judge(self.weights, item)
        self.ledger = sales.Ledger(market) if prices else None
        self.uses = (uses or Uses(market)) if prices else None
        self.crafting = plan_cost is not None and engine and prices
        self.rows, self.details = {}, {}  # of the items that are done: (verdict, key to sort by, title, why, worth, state, craft first), what the app shows

    # -- the order
    def choose(self, reuse=True, max_searched=None):
        """Which items need a search, which of them get one, and in what order all are worked on."""
        market, items = self.market, self.items
        needy = [n for n, item in ((n, items[n]) for n in self.todo) if self.prices and not item["unidentified"] and (worth_pricing(item) or crafting_base(item)) and not saved(market, item)]
        self.known = self.remembered(needy) if self.history and reuse else {}  # prices from the history
        self.needy = [n for n in needy if n not in self.known]
        looks, self.unasked = estimates.of([items[n] for n in self.needy], market.league) if self.needy else ({}, None)
        looks = {self.needy[k]: price for k, price in looks.items()}
        hope = {n: promise(market, self.book, self.history, items[n], looks.get(n)) for n in self.needy}
        # said while an item waits for its search, never instead of one
        self.likely = {n for n, price in looks.items() if price < estimates.CHEAP and hope[n] < estimates.CHEAP / estimates.PER_PRICE}
        self.likely |= {n for n in self.needy if n not in looks and items[n]["grade"] and hope[n] < CHEAP}
        self.asked = set(sorted(self.needy, key=lambda n: -hope[n])[:max_searched])
        # what needs no request first, then the items that matter most
        self.order = sorted(self.todo, key=lambda n: (n in hope, -hope.get(n, 0), urgency(items[n])))

    def remembered(self, needy):
        known = {}
        for n in needy:
            item = self.items[n]
            # a base is priced by its own search; near a well paid combination a prediction is not good enough
            if worth_pricing(item) and not crafting_base(item):
                guess, known_by = self.history.estimate(item), item.get("grade")
                if guess and guess["history"] == "cheap" and known_by and known_by["typical"] / known_by["within"] >= CHEAP:
                    continue  # the weights say otherwise: ask
                try:
                    if guess and not (guess["history"] == "cheap" and combos.chance(self.book, item, guess["typical"])):
                        known[n] = guess
                except MarketError:
                    pass
        return known

    # -- what the app shows meanwhile
    def write(self, current=None, only=None):
        """only: the files in which something changed; without it all of them."""
        if not (self.save and self.prices):
            return
        market, rows = self.market, self.rows
        try:
            rates = {"divine": market.divine(), "chaos": market.rate("chaos")}
        except MarketError:
            rates = {}
        listed, left = {path: [] for path in (only or self.files)}, dict.fromkeys(self.files, 0)
        todo = set(self.todo)
        for n, item in enumerate(self.items):
            file = self.files[n]
            left[file] += n in todo and (n not in rows or rows[n][5] != "done")
            if file not in listed:
                continue
            entry = self.details.get(n) or self.old.get(bare(item["text"]))
            state = rows[n][5] if n in rows else "done" if n not in todo else "working" if n == current else "waiting"
            if entry is None:
                entry = detail(None, None, dict(item, worth=None), None, "", None, 1)
            listed[file].append(dict(entry, state=state, likely="cheap" if n in self.likely and state != "done" else None))
        for path, entries in listed.items():
            store.save(path, {"time": time.time(), "rates": rates, "problem": self.problem, "aged": getattr(market, "aged", None), "left": left[path], "items": entries})

    # -- the work
    def work(self):
        if self.progress and (len(set(self.files)) > 1 or self.likely):
            self.write()
        before = None  # the file of the item that was just done
        for count, n in enumerate(self.order):
            if self.progress:
                self.write(n, {self.files[n], before or self.files[n]})
                before = self.files[n]
                self.progress({"phase": "pricing", "item": self.items[n]["title"], "done": count, "total": len(self.order),
                               "searches": sum(1 for m in self.order[count:] if m in self.needy), "saved": len(self.known),
                               "cheap": all(m in self.likely for m in self.order[count:] if m in self.needy)})
            self.one(n)
        if self.progress:
            self.progress({"phase": "done", "done": len(self.order), "total": len(self.order)})
        if self.ledger and self.save:
            with contextlib.suppress(MarketError):  # no exchange rate now
                sales.Ledger(self.market).record(self.items)  # read again: sales marked while this ran are not in the old one
        if self.items:
            self.write()

    def verdict(self, n):
        """(verdict, why, value, state). With progress a refusal of the trade site is waited out, else nothing more is searched."""
        # after a refusal stop searching the trade site; currency prices still come from the digest
        price_it = self.prices and (n not in self.needy or (self.problem is None and n in self.asked))
        state = "waiting" if self.prices and n in self.needy and not price_it else "done"
        while True:
            try:
                return judge(self.market, self.items[n], self.found.get(n), self.min_sell, price_it, self.known.get(n)) + (state,)
            except MarketError as error:
                if self.progress and isinstance(error, RateLimited):
                    self.progress({"phase": "limit", "wait": error.wait})
                    if hasattr(self.engine, "rest"):
                        self.engine.rest(error.wait)
                    time.sleep(error.wait + 1)
                    continue
                if not self.progress or isinstance(error, RateLimited):
                    self.problem = str(error)
                return "CHECK", "no price: %s" % error, None, "failed"

    def one(self, n):
        """Everything about one item, kept in rows and details."""
        item, market = self.items[n], self.market
        verdict, why, value, state = self.verdict(n)
        try:
            seen = combos.chance(self.book, item, value) if self.book and verdict != "EQUIP" and (verdict != "KEEP" or n in self.known) else None
        except MarketError:
            seen = None  # no exchange rate now
        if seen:
            why = "; ".join(filter(None, [why, seen[0]]))
            verdict = "CHECK" if verdict in ("SALVAGE", "DISENCHANT", "BASE", "KEEP") else verdict
        if item["note"]:
            why += "; listed now for %s" % item["note"].split(" ", 1)[-1]
        item.setdefault("worth", None)
        if self.history and n not in self.known:
            self.history.record(item, item.get("price"))
            self.history.save()
        extra, key, craft = "-", -(value or 0), None
        sells_at = self.ledger.share()[0] if self.crafting else 1
        if self.crafting:
            # KEEP and EQUIP too: a cheap item can still be worth crafting on
            craft = craft_first(self.engine, self.build_xml, market, self.book, item, self.plan_cost, sells_at)
            extra, plan = craft[0], craft[1]
            if plan and verdict != "EQUIP":
                verdict, key = "CRAFT", -plan.net
                why = "first %s; run sell_plan before each step; %s" % (plan.steps[0].name, why)
        worth = item["worth"] if item["worth"] is not None else value if verdict in ("SELL", "CRAFT") else None
        item["uses"] = self.uses.of(item, worth, search=self.problem is None) if self.uses else []
        if item["uses"]:
            why = "; ".join(filter(None, [why] + [u["says"].rstrip(".") for u in item["uses"]]))
            # a unique that is worth more as something else must not sit among the things to throw away
            if verdict in ("KEEP", "SALVAGE", "DISENCHANT") and any(u["warning"] or (u["value"] or 0) >= self.min_sell for u in item["uses"]):
                verdict, key = "CHECK", -max((u["value"] or 0) for u in item["uses"])
        self.rows[n] = (verdict, key, item["title"], why, worth, state, extra)
        if self.prices:
            self.details[n] = detail(market, self.book, dict(item, worth=worth), verdict, why, craft, sells_at)

    # -- the answer
    def report(self):
        market, ranked = self.market, [self.rows[n] for n in sorted(self.rows)]
        lines = ["# Item triage (%d)" % len(ranked)]
        if self.prices:
            try:
                lines.append("League %s. 1 divine = %.0f exalted. Prices are what sellers ask, not confirmed "
                             "sales." % (market.league, market.divine()))
            except MarketError as error:
                self.problem = str(error)
        if self.crafting:
            rows = [(v, title, worth, extra, why) for v, _, title, why, worth, _, extra in sorted(ranked, key=lambda r: (ORDER.index(r[0]), r[1]))]
            lines += [""] + table(market, rows) + ["", "Craft first: average net profit of the best plan of up to %g ex, with the saved combination prices; "
                                                   "%.0f%% of an asking price counts as income (%s)." % ((self.plan_cost, self.ledger.share()[0] * 100, self.ledger.share()[1]))]
        else:
            for verdict in ORDER:
                group = sorted((r for r in ranked if r[0] == verdict), key=lambda r: r[1:4])
                if group:
                    lines.append("\n## %s (%d)" % (verdict, len(group)))
                    lines += ["- **%s** - %s" % (title, why) for _, _, title, why, *_ in group]
        lines.append("\nThe salvage/disenchant rules come from a Dec 2024 guide: check in game whether they changed. "
                     "Uniques have no destroy rule here.")
        if len(self.needy) > len(self.asked):
            lines.append("%d items were not priced yet: call this again, the prices found so far are kept." % (len(self.needy) - len(self.asked)))
        if self.known:
            lines.append("%d items took their price from the history instead of a search." % len(self.known))
        if self.unasked:
            lines.append("The order is the one without estimates: " + self.unasked)
        if getattr(market, "aged", None):
            lines.append("Careful: " + market.aged)
        if self.problem:
            lines.append("Prices stopped: " + self.problem)
        return "\n".join(lines)


def triage(texts, engine=None, build_xml=None, min_sell=2.0, prices=True, max_searched=None, market=None,
           save=True, plan_cost=None, progress=None, reuse=True, uses=None, details_file=None, new=False):
    """reuse: take prices from the history where it can, so that fewer searches are made.
    plan_cost: also try whether crafting for up to this many exalted before selling pays, and answer with a table.
    progress(event): called for every item as it is worked on and done. With it, a refusal of the trade site is waited out
    and the details for the app are saved after every item.
    details_file: where they are kept; a list with one name per item when the items come from several tabs.
    new: only items that have no price there yet; the others stay as they are."""
    run = Run([parse(t) for t in texts], market or Market(), engine, build_xml, min_sell, prices, save, plan_cost, progress, uses, details_file, new)
    run.choose(reuse, max_searched)
    run.work()
    report = run.report()
    if save:
        with open(REPORT, "w", encoding="utf-8") as f:
            f.write(report + "\n")
    return report


def main():
    options = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    options.add_argument("file", nargs="?", default=default_items())
    options.add_argument("--build", default=config.BUILD)
    options.add_argument("--min-sell", type=float, default=2.0)
    options.add_argument("--no-upgrades", action="store_true")
    options.add_argument("--no-prices", action="store_true")
    options.add_argument("--plan", nargs="?", type=float, const=100.0, metavar="MAX_COST", help="also try whether crafting first pays")
    options.add_argument("--no-history", action="store_true", help="search every item, do not take prices from the history")
    options.add_argument("--details", help="for the app: the file of the tab, instead of the one that belongs to the items file")
    options.add_argument("--tab", nargs=2, action="append", metavar=("FILE", "DETAILS"), help="for the app: a tab and the file of its prices, instead of the "
                         "items file; give it once per tab: the most promising items of all of them are priced first")
    options.add_argument("--new", action="store_true", help="only items that have no price yet")
    options.add_argument("--progress", action="store_true", help="for the app: report every item, wait out the trade limits")
    args = options.parse_args()
    if args.plan is not None and (args.no_prices or args.no_upgrades):
        options.error("--plan needs prices and Path of Building")
    details = args.details or details_of(args.file)
    if args.tab:
        read = [(text, prices) for path, prices in args.tab for text in read_items(path)]
        texts, details = [text for text, _ in read], [prices for _, prices in read]
    else:
        texts = read_items(os.path.abspath(args.file))
    if not texts:
        sys.exit("no items in " + args.file)
    engine, xml, plan = None, None, args.plan
    if not args.no_upgrades and not installed():  # prices need only the trade site
        print("Path of Building is not installed: upgrades and crafting plans are left out", flush=True)
        plan = None
    elif not args.no_upgrades:
        try:
            xml, engine = builds.load(args.build), Worker()
        except (ValueError, OSError) as error:  # as on the first start, before a build is chosen
            print("upgrades and crafting plans are left out: %s" % error, flush=True)
            plan = None
    market, report = Market(), None
    if args.progress:
        def report(event):
            print(PROGRESS + json.dumps(event), flush=True)

        def on_wait(seconds):
            if engine:
                engine.rest(seconds)
            if seconds > 3:
                report({"phase": "limit", "wait": seconds})
        market.on_wait = on_wait
    cli.run(lambda: triage(texts, engine, xml, args.min_sell, not args.no_prices, market=market, plan_cost=plan, progress=report,
                          reuse=not args.no_history, details_file=details, new=args.new))

if __name__ == "__main__":
    main()
