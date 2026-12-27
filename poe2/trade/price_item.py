"""What people ask for an item like yours: the same special modifiers, similar rolls, and corrupted apart from not corrupted.

Usage: python -m poe2.trade.price_item ITEM.txt
ITEM.txt holds the item text (Ctrl+Alt+C in the game). Three searches at most. Read-only.
"""
import argparse, os, re, sys

from poe2.core import config  # noqa: F401  (stops early if config.json is missing)
from poe2.items.items import is_item, parse
from poe2.trade.listings import link, mods, search
from poe2.trade.market import CATEGORIES, Market, MarketError


def queries(market, item):
    """[(label, query)], closest first. Modifiers without a number (such as "Equipment has no Attribute Requirements") are
    always asked for: they split a unique into versions with very different prices."""
    found, unknown = market.filters(item)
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
    elif len(rolled) > 2:
        count = [{"type": "and", "filters": fixed}, {"type": "count", "value": {"min": len(rolled) - 1}, "filters": least(0.8)}]
        asked.append(("%s, all but one modifier, rolls at 80%% or more" % state, query(count, item["corrupted"])))
    return asked, unknown


def suggestion(values):
    """A price to list at: the cheapest listings that agree with each other. One far below the rest is ignored."""
    values = sorted(values)
    if len(values) >= 3 and values[0] < values[1] * 0.7:
        values = values[1:]
    return values[min(1, len(values) - 1)] if values else None


def estimate(market, text):
    """(price to list at, which search it comes from), or (None, None) with fewer than three similar listings."""
    item = parse(text)
    for label, query in queries(market, item)[0]:
        if item["rarity"] == "Unique" and not label.startswith("corrupted" if item["corrupted"] else "not corrupted"):
            continue
        failed = []
        found = search(market, [(label, query, {"price": "asc"})], open(os.devnull, "w"), failed, most=10)
        if failed:
            raise MarketError("the trade site stopped the price search; try again later")
        values = []
        for entry in found.values():
            price = entry["listing"].get("price")
            rate = price and market._rate(price["currency"])
            if rate:
                values.append(price["amount"] * rate)
        if len(values) >= 3:
            return suggestion(values), label
    return None, None


def value(market, text):
    text = text.strip()
    if not is_item(text):
        raise ValueError("this is not an item text: copy it in the game with Ctrl+Alt+C")
    item = parse(text)
    asked, unknown = queries(market, item)
    log = []

    class Log:
        write = staticmethod(lambda line: line.strip() and log.append(line.strip()))
        flush = staticmethod(lambda: None)
    lines = ["%s%s" % (item["title"], ", CORRUPTED" if item["corrupted"] else ", not corrupted")]
    divine, best = market.divine(), None
    show = lambda ex: "~%.0f ex" % ex + (" (%.1f divine)" % (ex / divine) if divine and ex >= divine else "")
    for n, (label, query) in enumerate(asked):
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
        if own_state and best is None and len(rows) >= 3:
            best = suggestion([r[0] for r in rows]), label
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
