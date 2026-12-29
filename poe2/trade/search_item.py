"""Cheapest instant-buyout listings of a named base or unique (trial keys, jewels, uniques...), or currency prices.

Usage: python -m poe2.trade.search_item "Inscribed Ultimatum" [--min-ilvl 75] [--max-price 50] [--mod "+1 to Level of ..."]... [--unique]
       python -m poe2.trade.search_item --prices "divine orb,regal orb"
Read-only.
"""
import argparse, sys

from poe2.core import config  # noqa: F401  (stops early if config.json is missing)
from poe2.trade.listings import clean, item_link, link, mods, search
from poe2.trade.report import listings_page
from poe2.trade.market import Market, MarketError


def query(market, name, unique=False, min_ilvl=None, max_price=None, wanted=()):
    stats = []
    for mod in wanted:
        ids, _ = market.filters({"class": "", "mods": [mod]})
        if not ids:
            raise ValueError("the trade site has no modifier like: " + mod)
        stats.append({"id": ids[0][0], "value": {} if ids[0][1] is None else {"min": ids[0][1]}})
    filters = {}
    if min_ilvl:
        filters["type_filters"] = {"filters": {"ilvl": {"min": min_ilvl}}}
    if max_price:
        filters["trade_filters"] = {"filters": {"price": {"max": max_price}}}
    return {"status": {"option": "securable"}, "name" if unique else "type": name,
            "stats": [{"type": "and", "filters": stats}], "filters": filters}


def find(market, name, unique=False, min_ilvl=None, max_price=None, wanted=(), most=10, long_links=False):
    log = []

    class Log:
        write = staticmethod(lambda text: text.strip() and log.append(text.strip()))
        flush = staticmethod(lambda: None)
    asked = query(market, name, unique, min_ilvl, max_price, wanted)
    found = search(market, [(name, asked, {"price": "asc"})], Log, most=most)
    lines, rows = log, []
    for entry in found.values():
        item, price = entry["item"], entry["listing"].get("price")
        if not price:
            continue
        rate = market.rate(price["currency"])
        properties = ["%s %s" % (clean(p["name"]), " ".join(str(v[0]) for v in p.get("values", []))) for p in item.get("properties", [])]
        lines.append("== %g %s%s | item level %s | %s" % (
            price["amount"], price["currency"], " (~%.0f ex)" % (price["amount"] * rate) if rate else "", item.get("ilvl"),
            "; ".join(p.strip() for p in properties)))
        texts = [m for field in ("implicitMods", "explicitMods") for m in mods(item, field)]
        lines += ["    " + m for m in texts]
        if long_links:
            lines.append("    " + item_link(market, entry))
        rows.append((item.get("name") or item["typeLine"], "%g %s" % (price["amount"], price["currency"]), texts, item_link(market, entry)))
    if rows:
        lines.append("All of them, cheapest first: " + link(market, next(iter(found.values()))["search"]))
        lines.append("Page with a link per listing: " + listings_page(name, rows))
    return "\n".join(lines)


def prices(market, names):
    """Values in exalted from poe.ninja: its digest of the in-game currency exchange, and its lists of uniques. Sends no search."""
    known, lines = market.ninja(), []
    for name in (n.strip().lower() for n in names.split(",") if n.strip()):
        # ids and page names use dashes; only the display names are shown
        hits = [name] if name in known else sorted(k for k in known if name in k and "-" not in k)[:15]
        uniques = market.uniques_named(name)[:15] if not hits or name not in known else []
        lines += ["%s: %.4g ex" % (k, known[k]) for k in hits]
        lines += ["%s: ~%.4g ex, unique, any rolls (%d listings)" % (k.replace("|", ", "), price, count) for k, price, count in uniques]
        if not hits and not uniques:
            lines.append("%s: not on poe.ninja; search_item finds what is listed on the trade site (uniques with unique=true)" % name)
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("name", nargs="?")
    parser.add_argument("--unique", action="store_true", help="NAME is a unique item, not a base")
    parser.add_argument("--min-ilvl", type=int)
    parser.add_argument("--max-price", type=float, help="exalted")
    parser.add_argument("--mod", action="append", default=[], help="required modifier; its number is the least accepted")
    parser.add_argument("--prices", metavar="NAMES", help="currency, essences, omens...; comma separated")
    args = parser.parse_args()
    if not args.name and not args.prices:
        parser.error("give an item name or --prices")
    try:
        market = Market()
        text = prices(market, args.prices) if args.prices else find(
            market, args.name, args.unique, args.min_ilvl, args.max_price, args.mod)
    except (ValueError, MarketError) as error:
        sys.exit(str(error))
    sys.stdout.buffer.write((text + "\n").encode("utf-8"))


if __name__ == "__main__":
    main()
