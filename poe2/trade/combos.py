"""Modifier combinations that buyers look for, and what people ask for them now.

Usage: python -m poe2.trade.combos [CLASS] [--refresh N] [--learn]      CLASS as on an item: Rings, "Body Armours", Bows...
combos.json holds the combinations: general ones that many builds want, written by hand, no prices. The prices come from
the official trade site and are kept in the database (core/store.py) with their date. --learn looks for more: pairs of modifiers that
are common on expensive listings and rare on cheap ones; a pair only counts once its own search shows a price.
Two requests per price, about 15 for --learn, all of them paced. Read-only.
"""
import argparse, collections, functools, itertools, json, os, re, sys, time

from poe2.core import config, store
from poe2.trade.listings import link, mods, search
from poe2.trade.market import CATEGORIES, Market, MarketError
from poe2.trade.price_item import suggestion

LISTED = os.path.join(os.path.dirname(os.path.abspath(__file__)), "combos.json")
PRICES = os.path.join(config.ROOT, "data", "combos")
HOURS = 24            # a price older than this is asked for again
KEPT = 24 * 7         # and older than this it is not used at all
LEAST = 3             # listings needed for a price
ONE_ROLL = 45         # the most elemental resistance one modifier for a single element adds
TOTALS = {"resistance": "pseudo.pseudo_total_elemental_resistance"}
SHOWN = ("pdps", "edps", "dps", "es", "ev", "ar")  # values the site filters on, at 20% quality
ELEMENTS = {"#% to fire resistance": 1, "#% to cold resistance": 1, "#% to lightning resistance": 1, "#% to all elemental resistances": 3}
CHEAP, DEAR = (1, 3, "exalted"), (3, 15, "divine")
FIELDS = ("fracturedMods", "explicitMods", "desecratedMods", "craftedMods")
NUMBER = re.compile(r"\d+(?:\.\d+)?")

Combo = collections.namedtuple("Combo", "kind name needs")  # needs: ((modifier text or total, least value), ...)


@functools.lru_cache(maxsize=None)
def key_of(text):
    return NUMBER.sub("#", text).replace("+#", "#").strip().lower()


def number(text):
    """One value per modifier; the middle of "Adds 10 to 20", like the trade site."""
    found = [float(n) for n in NUMBER.findall(text)]
    return sum(found[:2]) / 2 if re.search(r"\d to \d", text) else found[0] if found else 1.0


# -- what an item has
def base_values(text):
    """Damage, speed and defences of an item without its quality, modifiers and runes, read from the copied text."""
    values, inside = {}, features_of([line for line in text.splitlines() if not line.startswith("{")])
    found = lambda label: re.search(r"^%s: \+?([\d.,-]+)" % label, text, re.M)
    quality = found("Quality")
    share = 1 + float(quality.group(1)) / 100 if quality else 1.0
    values["quality"] = max(1.2, share)
    damage, speed = found("Physical Damage"), found("Attacks per Second")
    if damage and speed:
        low, high = map(float, damage.group(1).split("-"))
        values["phys"] = max(0.0, (low + high) / 2 / share / (1 + inside.get("#% increased physical damage", 0) / 100)
                             - inside.get("adds # to # physical damage", 0))
    if speed:
        values["speed"] = float(speed.group(1)) / (1 + inside.get("#% increased attack speed", 0) / 100)
    for name, label in (("es", "Energy Shield"), ("ev", "Evasion Rating"), ("ar", "Armour")):
        shown = found(label)
        if shown:
            flat, more = defence(inside, name)
            values[name] = max(0.0, float(shown.group(1).replace(",", "")) / share / (1 + more / 100) - flat)
    return values


def defence(have, name):
    word = {"es": "energy shield", "ev": "evasion", "ar": "armour"}[name]
    flat = have.get({"es": "# to maximum energy shield", "ev": "# to evasion rating", "ar": "# to armour"}[name], 0)
    more = sum(v for k, v in have.items() if k.startswith("#% increased ") and " " + word in k
               and re.fullmatch(r"#% increased (?:armour|evasion|energy shield|evasion rating|, |and | )+", k))
    return flat, more


@functools.lru_cache(maxsize=None)
def read(line):
    """(modifier without its numbers, value) of one line, or None"""
    text = re.sub(r"\s*\((?:rune|implicit|enchant|crafted|desecrated|fractured|augmented)\)", "", line)
    text = re.sub(r"(\d)\(-?[\d.]+--?[\d.]+\)", r"\1", text).split(" \u2014 ")[0].strip()
    return (key_of(text), number(text)) if NUMBER.search(text) else None


def features_of(lines):
    have = collections.defaultdict(float)
    for key, amount in filter(None, map(read, lines)):
        have[key] += amount
    return have


def features(lines, base, fixed=()):
    """{modifier or total: value} of an item with these explicit lines. fixed: implicits and runes, which count for the
    totals only. Weapons and armour are taken at 20% quality or more, as the site does."""
    have, every = features_of(lines), features_of(list(lines) + list(fixed))
    result = dict(have)
    result["resistance"] = sum(every.get(k, 0) * n for k, n in ELEMENTS.items())
    if "speed" in base:
        speed = base["speed"] * (1 + every.get("#% increased attack speed", 0) / 100)
        result["pdps"] = ((base.get("phys", 0) + every.get("adds # to # physical damage", 0))
                          * (1 + every.get("#% increased physical damage", 0) / 100) * base["quality"] * speed)
        result["edps"] = speed * sum(every.get("adds # to # %s damage" % e, 0) for e in ("fire", "cold", "lightning"))
        result["dps"] = result["pdps"] + result["edps"]
    for name in ("es", "ev", "ar"):
        if name in base:
            flat, more = defence(every, name)
            result[name] = (base[name] + flat) * (1 + more / 100) * base["quality"]
    return result


def share(combo, have):
    """How much of every need is there: 1 = the item has the combination."""
    parts = [min(1.0, max(0.0, have.get(k if k in TOTALS or k in SHOWN else key_of(k.replace("#", "1")), 0) / least)) for k, least in combo.needs]
    return parts


def fits(combo, have):
    return min(share(combo, have)) >= 1


# -- the combinations and their prices
class Book:
    def __init__(self, market):
        self.market = market
        with open(LISTED, encoding="utf-8") as f:
            listed = json.load(f)
        self.league = {part: self._saved(part) for part in ("prices", "learned")}
        self.combos = {kind: [Combo(kind, name, tuple(needs.items())) for name, needs in rows] for kind, rows in listed.items()}
        for kind, rows in self.league["learned"].items():
            known = {frozenset(k for k, _ in c.needs) for c in self.combos.get(kind, [])}
            self.combos.setdefault(kind, []).extend(
                Combo(kind, name, tuple(map(tuple, needs))) for name, needs in rows if frozenset(k for k, _ in needs) not in known)

    def _saved(self, part):
        start = "%s|%s|" % (self.market.league, part)
        return {key[len(start):]: value for key, value in store.entries(PRICES, start).items()}

    def keep(self, part, key, value):
        """part: "prices" (key: id() of the combination) or "learned" (key: the class)"""
        self.league[part][key] = value
        store.put(PRICES, {"%s|%s|%s" % (self.market.league, part, key): value})

    @staticmethod
    def id(combo):
        return "%s|%s" % (combo.kind, json.dumps(combo.needs))

    def entry(self, combo):
        entry = self.league["prices"].get(self.id(combo))
        return entry if entry and time.time() - entry["time"] < KEPT * 3600 else None

    def price(self, combo):
        """What people ask for it, or None when it is not known."""
        return (self.entry(combo) or {}).get("price")

    def stale(self, combo):
        entry = self.entry(combo)
        return not entry or time.time() - entry["time"] > HOURS * 3600

    def query(self, combo):
        stats, shown = [], {}
        for name, least in combo.needs:
            if name in SHOWN:
                shown[name] = {"min": least}
            elif name in TOTALS:
                stats.append({"id": TOTALS[name], "value": {"min": least}})
            else:
                # a range is filled with the same number twice: the site compares the middle
                found, _ = self.market.filters({"class": combo.kind, "mods": [name.replace("#", "%g" % least)]})
                if not found:
                    raise MarketError("the trade site has no filter for: " + name)
                stats.append({"id": found[0][0], "value": {"min": least}})
        return ask(combo.kind, stats, shown)

    def refresh(self, combos, most, log=sys.stderr):
        """Ask for the prices that are missing or old, at most this many. Returns the problem that stopped it, if any."""
        asked = [c for c in combos if self.stale(c)][:most]
        for combo in asked:
            failed = []
            found = search(self.market, [(combo.name, self.query(combo), {"price": "asc"})], log, failed, most=10)
            if failed:
                return "prices stopped at: " + combo.name
            values = in_exalted(self.market, found.values())
            self.keep("prices", self.id(combo), {
                "time": time.time(), "price": suggestion(values) if len(values) >= LEAST else None, "listings": len(values),
                "search": next((e["search"] for e in found.values()), None)})
        return None


def ask(kind, stats, shown=None, price=None):
    filters = {"type_filters": {"filters": {"category": {"option": CATEGORIES[kind]}, "rarity": {"option": "nonunique"}}},
               "misc_filters": {"filters": {"corrupted": {"option": "false"}}},
               "trade_filters": {"filters": {"collapse": {"option": "true"}}}}  # one listing per seller
    if shown:
        filters["equipment_filters"] = {"filters": shown}
    if price:
        filters["trade_filters"]["filters"].update(price={"min": price[0], "max": price[1], "option": price[2]},
                                                   indexed={"option": "3days"})  # what stays for weeks is priced too high
    return {"status": {"option": "securable"}, "stats": [{"type": "and", "filters": stats}], "filters": filters}


def in_exalted(market, entries):
    values = []
    for entry in entries:
        price = entry["listing"].get("price")
        rate = price and market._rate(price["currency"])
        if rate:
            values.append(price["amount"] * rate)
    return sorted(values)


def have_of(item):
    """features() of a parsed item, with its implicits and runes in the totals."""
    text = item["text"]
    fixed = [line.strip() for line in text.splitlines() if re.search(r"\((?:rune|implicit|enchant)\)$", line.strip())]
    header = ""
    for line in text.splitlines():  # the advanced copy marks implicits with a header instead
        header = line if line.startswith("{") else "" if line.startswith("---") else header
        if "Implicit" in header and not line.startswith("{"):
            fixed.append(line)
    return features(item["mods"], base_values(text), fixed)


def closest(book, item, worth=None, most=3):
    """[(name, price, [(need, part of it that is there)])]: the better paid combinations this item is nearest to."""
    have = have_of(item)
    rows = [(share(c, have), book.price(c), c) for c in book.combos.get(item["class"], []) if (book.price(c) or 0) > (worth or 0) + 1]
    rows.sort(key=lambda r: (-sum(r[0]) / len(r[0]), -r[1]))
    return [(c.name, price, [(words(Combo(c.kind, c.name, (need,))), round(part, 2)) for need, part in zip(c.needs, parts)])
            for parts, price, c in rows[:most]]


def chance(book, item, worth=None, least=30):
    """What the saved prices say about an item, without a request: (note, True when it already has the combination) or None.
    item: from items.parse; worth: its price so far. For the triage: it only points at items that deserve a closer look."""
    if item["corrupted"] or item["unidentified"] or item["rarity"] not in ("Rare", "Magic") or item["class"] not in book.combos:
        return None
    text = item["text"]
    have = have_of(item)
    affixes = len(re.findall(r"^\{.*(?:Prefix|Suffix) Modifier", text, re.M)) or len(item["mods"])
    room = affixes < (4 if item["class"] == "Jewels" else 6)
    rows = sorted(((book.price(c), c) for c in book.combos[item["class"]] if (book.price(c) or 0) >= max(least, 2 * (worth or 0))), key=lambda r: -r[0])
    for price, combo in rows:
        if fits(combo, have):
            return "has %s, listed from %s: check with price_item" % (combo.name, show(book.market, price)), True
    for price, combo in rows if room else ():
        parts = sorted(share(combo, have))
        far = any(k == "resistance" and least_ - have["resistance"] > ONE_ROLL for k, least_ in combo.needs)
        if len(parts) > 1 and parts[1] >= 1 and not far and price >= max(least, 4 * (worth or 0)):
            return "one modifier short of %s (%s) with a free place: try sell_plan" % (combo.name, show(book.market, price)), False
    return None


def promise(book, item):
    """What the item may bring by the saved combination prices, in exalted: the price of one it has, a tenth of one it nearly has."""
    if item["corrupted"] or item["unidentified"] or item["rarity"] not in ("Rare", "Magic") or item["class"] not in book.combos:
        return 0.0
    have, best = have_of(item), 0.0
    for combo in book.combos[item["class"]]:
        price = book.price(combo) or 0
        parts = sorted(share(combo, have))
        best = max(best, price if fits(combo, have) else price / 10 if len(parts) > 1 and parts[1] >= 1 else 0)
    return best


# -- learning new ones
def pairs(cheap, dear, most=5):
    """[(needs, times seen on expensive items)]: pairs of modifiers typical of the expensive items. cheap, dear: [{modifier: value}]"""
    count = lambda items: collections.Counter(p for have in items for p in itertools.combinations(sorted(have), 2))
    low, high = count(cheap), count(dear)
    found = []
    for pair, seen in high.items():
        lift = (seen / max(1, len(dear))) / ((low[pair] + 1) / (len(cheap) + 1))
        if seen >= 4 and lift >= 3:
            quarter = lambda name: sorted(h[name] for h in dear if name in h and pair[0] in h and pair[1] in h)[seen // 4]
            found.append((seen * lift, tuple((name, round(quarter(name), 1)) for name in pair), seen))
    return [(needs, seen) for _, needs, seen in sorted(found, reverse=True)[:most]]


def learn(book, kind, log=sys.stderr):
    """New combinations of a class from what expensive and cheap listings have. Returns them; their prices are not asked yet."""
    samples = []
    for band in (CHEAP, DEAR):
        failed = []
        found = search(book.market, [("%s at %g-%g %s" % ((kind,) + band), ask(kind, [], price=band), {"price": "asc"})], log, failed, most=40)
        if failed:
            raise MarketError("the trade site stopped the search; try again later")
        rows = []
        for entry in found.values():
            have, names = {}, {}
            for line in (l for field in FIELDS for part in mods(entry["item"], field) for l in part.split("\n")):
                if NUMBER.search(line) and key_of(line) not in ELEMENTS:
                    names[key_of(line)] = NUMBER.sub("#", line)
                    have[names[key_of(line)]] = have.get(names[key_of(line)], 0) + number(line)
            total = features([l for field in FIELDS for l in mods(entry["item"], field)], {}, mods(entry["item"], "implicitMods"))["resistance"]
            if total >= 40:
                have["resistance"] = total
            rows.append(have)
        samples.append(rows)
    known = {frozenset(k for k, _ in c.needs) for c in book.combos.get(kind, [])}
    new = []
    for needs, seen in pairs(*samples):
        name = "market: " + " + ".join(n.replace("#", "%g" % v) if n != "resistance" else "resistances" for n, v in needs)
        combo = Combo(kind, name, needs)
        try:
            book.query(combo)
        except MarketError:
            continue  # a modifier the site cannot filter on
        if frozenset(k for k, _ in needs) not in known:
            new.append(combo)
    if new:
        old = book.league["learned"].get(kind, [])
        book.keep("learned", kind, ([[c.name, c.needs] for c in new] + old)[:15])
        book.combos.setdefault(kind, []).extend(new)
    return new


# -- report
def show(market, value):
    divine = market.divine()
    return "~%.0f ex" % value + (" (%.1f div)" % (value / divine) if divine and value >= divine else "")


def words(combo):
    return ", ".join("%g+ total elemental resistance" % v if k == "resistance" else "%g+ %s" % (v, k) if k in SHOWN else
                     k.replace("#", "%g" % v) for k, v in combo.needs)


def report(book, kind):
    rows = sorted(book.combos.get(kind, []), key=lambda c: -(book.price(c) or 0))
    lines = ["%s: what people ask for these combinations (cheapest listings that agree, not corrupted)" % kind]
    for combo in rows:
        entry, price = book.entry(combo), book.price(combo)
        cost = show(book.market, price) if price else "fewer than %d listings" % LEAST if entry else "not asked yet"
        age = ", %.0f h ago" % ((time.time() - entry["time"]) / 3600) if entry else ""
        lines.append("  %-20s %s: %s%s" % (cost, combo.name, words(combo), age))
        if entry and entry.get("search") and price and price >= 50:
            lines.append("  %-20s %s" % ("", link(book.market, entry["search"])))
    return "\n".join(lines + ["Asking prices, not sales. An item with more good modifiers can be worth more than its best combination."])


def value(market, kind=None, refresh=4, learning=False):
    book = Book(market)
    if kind and kind not in CATEGORIES:
        raise ValueError("unknown class %s: use one of %s" % (kind, ", ".join(book.combos)))
    if not kind:
        known = sorted(((book.price(c), c) for rows in book.combos.values() for c in rows if book.price(c)), key=lambda r: -r[0])
        return "\n".join(["Best paid combinations with a known price:"] + ["  %-20s %s, %s: %s" % (show(market, p), c.kind, c.name, words(c))
                         for p, c in known[:40]] + ["Give a class to see all of its combinations and refresh their prices."])
    log, notes = Lines(), []
    if learning:
        new = learn(book, kind, log)
        notes.append("Learned from the market: " + ("; ".join(c.name for c in new) or "nothing new"))
    problem = book.refresh(book.combos.get(kind, [])[::-1] if learning else book.combos.get(kind, []), refresh, log)
    left = sum(book.stale(c) for c in book.combos.get(kind, []))
    return "\n".join([report(book, kind)] + notes + ([problem] if problem else []) + (["%d prices are missing or old: call again." % left] if left else []))


class Lines(list):
    """A log that is kept instead of printed."""
    def write(self, text):
        if text.strip():
            self.append(text.strip())

    def flush(self):
        pass


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("kind", nargs="?", metavar="CLASS")
    parser.add_argument("--refresh", type=int, default=4, help="most prices to ask for, default 4")
    parser.add_argument("--learn", action="store_true")
    args = parser.parse_args()
    market = Market()
    market.patience = 1800
    try:
        text = value(market, args.kind, args.refresh, args.learn)
    except (ValueError, MarketError) as error:
        sys.exit(str(error))
    sys.stdout.buffer.write((text + "\n").encode("utf-8"))


if __name__ == "__main__":
    main()
