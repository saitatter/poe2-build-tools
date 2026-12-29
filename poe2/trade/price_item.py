"""What people ask for an item like yours: the same special modifiers, similar rolls, and corrupted apart from not corrupted.

Usage: python -m poe2.trade.price_item ITEM.txt
ITEM.txt holds the item text (Ctrl+Alt+C in the game). Six searches at most. Read-only.

A Rare is searched step by step (rolls.py): weak rolls are left out first and modifiers such as skill levels never, because an
item without them is another item. The first step with three listings gives the price.

A Normal item is compared with blank ones of the same base, and an item with a fractured modifier also with others that have
that modifier fractured: both are bought to craft on, whatever else they have.
"""
import argparse, io, re, sys

from poe2.core import config  # noqa: F401  (stops early if config.json is missing)
from poe2.items.items import bare, is_item, parse
from poe2.trade import rolls
from poe2.trade.listings import link, mods, search
from poe2.trade.market import CATEGORIES, Market, MarketError


TWO_SOCKETS = {"Body Armours", "Bows", "Crossbows", "Quarterstaves", "Staves", "Two Hand Maces", "Two Hand Swords", "Two Hand Axes", "Talismans"}


def usual_sockets(item):
    """The most sockets an ordinary item of the class has; more make it Exceptional."""
    kind = CATEGORIES.get(item["class"], "")
    return 2 if item["class"] in TWO_SOCKETS else 1 if kind.startswith(("weapon", "armour")) and item["class"] != "Quivers" else 0


def exceptional(item):
    return item["rarity"] == "Normal" and (item["quality"] > 20 or item["sockets"] > usual_sockets(item))


def base_query(item, rarity, stats=(), base=None, ilvl=0, quality=0, sockets=0):
    if item["class"] not in CATEGORIES:
        raise ValueError("cannot price items of the class: " + (item["class"] or "unknown (copy the whole text)"))
    kinds = {"category": {"option": CATEGORIES[item["class"]]}, "rarity": {"option": rarity}}
    if ilvl:
        kinds["ilvl"] = {"min": ilvl}
    if quality:
        kinds["quality"] = {"min": quality}
    asked = {"status": {"option": "securable"}, "stats": [{"type": "and", "filters": list(stats)}], "filters": {
        "type_filters": {"filters": kinds}, "misc_filters": {"filters": {"corrupted": {"option": "false"}}},
        "trade_filters": {"filters": {"collapse": {"option": "true"}}}}}  # one listing per seller
    if base:
        asked["type"] = base
    if sockets:
        asked["filters"]["equipment_filters"] = {"filters": {"rune_sockets": {"min": sockets}}}
    return asked


def blank_queries(item):
    """[(label, query)] of Normal items to craft on, closest first."""
    level = next((least for least in (82, 80, 75) if item["ilvl"] >= least), 0)  # the levels from which better modifiers can roll
    more = item["sockets"] if item["sockets"] > usual_sockets(item) else 0
    special = item["quality"] if item["quality"] > 20 else 0
    name = "blank %s, item level %d+" % (item["base"], level)
    asked = [(name + (", quality %d+" % special if special else "") + (", %d sockets" % more if more else ""),
              base_query(item, "normal", (), item["base"], level, special, more))]
    if special > 21:
        asked.append((name + ", quality 21+", base_query(item, "normal", (), item["base"], level, 21, more)))
    return asked


def fractured_queries(market, item):
    """[(label, query)] of items with the same fractured modifiers, whatever else they have; [] when there is none to ask for."""
    if not item["fractured"] or item["corrupted"] or item["rarity"] == "Unique":
        return []
    found, unknown = market.filters(dict(item, mods=item["fractured"]))
    stats = [{"id": i.replace("explicit.", "fractured.", 1), "value": {} if v is None else {"min": round(v * 0.9, 2)} if v > 0 else {"max": round(v * 0.9, 2)}}
             for i, v in found]
    if unknown or not stats or not all(market.has_stat(s["id"]) for s in stats):
        return []
    name = "as a base with the fractured modifier " + " / ".join(item["fractured"])
    same = [(name + ", same base", base_query(item, "nonunique", stats, item["base"]))] if item["rarity"] == "Rare" else []
    return same + [(name + ", any base", base_query(item, "nonunique", stats))]


def queries(market, item):
    """[(label, query)], closest first. Modifiers without a number (such as "Equipment has no Attribute Requirements") are
    always asked for: they split a unique into versions with very different prices."""
    if item["rarity"] == "Normal":
        return blank_queries(item), []
    steps, unknown = rolls.similar(market, item)
    found, _ = market.filters(item)
    fixed = [{"id": i, "value": {}} for i, v in found if v is None]
    rolled = [(i, v) for i, v in found if v is not None]
    least = lambda share: [{"id": i, "value": {"min": round(v * share, 2)} if v > 0 else {"max": round(v * share, 2)}} for i, v in rolled]

    def query(stats, corrupted):
        kinds = {}
        if item["rarity"] != "Unique":
            if item["class"] not in CATEGORIES:
                raise ValueError("cannot price items of the class: " + (item["class"] or "unknown (copy the whole text)"))
            kinds = {"category": {"option": CATEGORIES[item["class"]]}, "rarity": {"option": "nonunique"}}
        asked = {"status": {"option": "securable"}, "stats": stats, "filters": {
            "misc_filters": {"filters": {"corrupted": {"option": "true" if corrupted else "false"}}}}}
        if kinds:
            asked["filters"]["type_filters"] = {"filters": kinds}
        else:
            asked.update(name=item["name"], type=item["base"])
        return asked
    every = [{"type": "and", "filters": fixed + least(0.85)}]
    state = "corrupted" if item["corrupted"] else "not corrupted"
    asked = [("%s, all modifiers, rolls at 85%% or more" % state, query(every, item["corrupted"]))]
    if item["rarity"] == "Unique":
        loose = [{"type": "and", "filters": fixed}]
        asked.append(("%s, same special modifiers, any rolls" % state, query(loose, item["corrupted"])))
        asked.append(("%s, same special modifiers, any rolls" % ("not corrupted" if item["corrupted"] else "corrupted"),
                      query(loose, not item["corrupted"])))
    else:
        asked = [("%s, %s" % (state, how), query(stats, item["corrupted"])) for how, stats in steps]
    return asked, unknown


def suggestion(values):
    """A price to list at: the cheapest listings that agree with each other. One far below the rest is ignored."""
    values = sorted(values)
    if len(values) >= 3 and values[0] < values[1] * 0.7:
        values = values[1:]
    return values[min(1, len(values) - 1)] if values else None


def first_price(market, asked):
    """(price to list at, which search it comes from, listings in all) of the first search with three priced ones, or (None, None, 0)."""
    for label, query in asked:
        failed, log = [], io.StringIO()
        found = search(market, [(label, query, {"price": "asc"})], log, failed, most=10)
        if failed:
            raise MarketError("the trade site stopped the price search; try again later")
        values = []
        for entry in found.values():
            price = entry["listing"].get("price")
            rate = price and market._rate(price["currency"])
            if rate:
                values.append(price["amount"] * rate)
        if len(values) >= 3:
            total = re.findall(r"(\d+) matches", log.getvalue())
            return suggestion(values), label, int(total[-1]) if total else len(values)
    return None, None, 0


def estimate(market, text):
    """(price to list at, which search it comes from), or (None, None) with fewer than three similar listings."""
    item = parse(text)
    asked = [(label, query) for label, query in queries(market, item)[0]
             if item["rarity"] != "Unique" or label.startswith("corrupted" if item["corrupted"] else "not corrupted")]
    price, source, _ = first_price(market, asked)
    base, how, _ = first_price(market, fractured_queries(market, item))
    return (base, how) if (base or 0) > (price or 0) else (price, source)


def as_base(market, item):
    """What a Normal item or one with a fractured modifier sells for as a base to craft on, like Market.gear."""
    def load():
        price, label, count = first_price(market, blank_queries(item) if item["rarity"] == "Normal" else fractured_queries(market, item))
        return {"matches": count, "how": label, "low": price, "typical": price} if price else {"matches": 0, "how": "blank or fractured base"}
    return market.remember(base_key(item), load)


def base_key(item):
    """Two blank items that would be searched the same way share one price."""
    return "base " + (blank_queries(item)[0][0] if item["rarity"] == "Normal" else bare(item["text"]))


def value(market, text):
    text = text.strip()
    if not is_item(text):
        raise ValueError("this is not an item text: copy it in the game with Ctrl+Alt+C")
    item = parse(text)
    asked, unknown = queries(market, item)
    fractured = fractured_queries(market, item)
    log = []

    class Log:
        write = staticmethod(lambda line: line.strip() and log.append(line.strip()))
        flush = staticmethod(lambda: None)
    lines = ["%s%s" % (item["title"], ", CORRUPTED" if item["corrupted"] else ", not corrupted")]
    divine, best, base = market.divine(), None, None
    show = lambda ex: "~%.0f ex" % ex + (" (%.1f divine)" % (ex / divine) if divine and ex >= divine else "")
    for n, (label, query) in enumerate(asked + fractured):
        if n >= len(asked) and base:
            break  # the same base answered, so any base is not needed
        if n < len(asked) and best and item["rarity"] != "Unique":
            continue  # a wider search only finds worse items
        found = search(market, [(label, query, {"price": "asc"})], Log, most=10)
        rows = []
        for entry in found.values():
            price = entry["listing"].get("price")
            rate = price and market._rate(price["currency"])
            if rate:
                rows.append((price["amount"] * rate, "%g %s" % (price["amount"], price["currency"]),
                             "; ".join(m for f in ("fracturedMods", "explicitMods", "desecratedMods") for m in mods(entry["item"], f))))
        rows.sort()
        lines.append("== " + (log[-1] if log else label))
        lines += ["  %s, %s | %s" % (show(ex), amount, re.sub(r"\s+", " ", texts)) for ex, amount, texts in rows[:6]]
        if rows:
            lines.append("  " + link(market, next(iter(found.values()))["search"]))
        own_state = not (item["rarity"] == "Unique" and n == 2)
        if n >= len(asked) and len(rows) >= 3:
            base = suggestion([r[0] for r in rows]), label
        elif n < len(asked) and own_state and best is None and len(rows) >= 3:
            best = suggestion([r[0] for r in rows]), label
    if base and (best is None or base[0] > best[0]):
        best = base
    if best:
        lines.append("Ask about %s (from: %s)." % (show(best[0]), best[1]))
    else:
        lines.append("Fewer than three similar listings: there is no reliable price. Start high and lower it day by day.")
    general = market.unique(item) if item["rarity"] == "Unique" else None
    if general:
        lines.append("poe.ninja, any version and rolls: %s, %d listings." % (show(general["typical"]), general["matches"]))
    if unknown:
        lines.append("Not searchable on the site: " + "; ".join(unknown))
    lines.append("These are asking prices, not sales.")
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("item", help="file with the item text")
    args = parser.parse_args()
    try:
        with open(args.item, encoding="utf-8-sig") as f:
            text = value(Market(), f.read())
    except (OSError, ValueError, MarketError) as error:
        sys.exit(str(error))
    sys.stdout.buffer.write((text + "\n").encode("utf-8"))


if __name__ == "__main__":
    main()
