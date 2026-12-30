"""One item: its price now, a search with the modifiers chosen by hand, and the page of that search on the trade site.

Usage: python -m poe2.items.one ITEM_FILE [--mods FILE] [--details FILE] [--kept]
--mods: [[modifier, lowest value or null], ...] to search for instead of the usual choice. --details: the file of a stash
tab in which the price of this item is written. --kept: a price searched in the last hours is used, without a search. The last line is what the app reads.
"""
import argparse, contextlib, json, time

from poe2.core import cli, store
from poe2.items import triage
from poe2.items.items import bare, parse
from poe2.trade import rolls, worth as learned
from poe2.trade.history import History
from poe2.trade.listings import query_link
from poe2.trade.market import SEARCHED, Market, MarketError, RateLimited, base_query, unused

SHARE = 0.8  # a similar item may roll this much lower


def choices(market, item):
    """[(modifier, value asked for or None, ticked)]: what can be searched for. Weak rolls start unticked."""
    low, found = rolls.weak(item), []
    for mod in item["mods"]:
        stats = market.filters(dict(item, mods=[mod]))[0]
        if stats:
            value = stats[0][1]
            found.append((mod, None if value is None else round(value * SHARE if value > 0 else value, 2), mod not in low))
    if not any(ticked for _, _, ticked in found):  # every roll is weak: a search without modifiers says nothing
        found = [(mod, value, True) for mod, value, _ in found]
    return found


def query(market, item, chosen=None):
    """(search, how it compares). chosen: [(modifier, lowest value or None)]; without it every modifier that matters."""
    if chosen is None:
        chosen = [(mod, value) for mod, value, ticked in choices(market, item) if ticked]
    filters = []
    for mod, value in chosen:
        for stat, rolled in market.filters(dict(item, mods=[mod]))[0]:
            bound = {} if value is None else {"min": value} if (rolled or 0) >= 0 else {"max": value}
            filters.append({"id": stat, "value": bound})
    found = base_query(item) or {"status": {"option": "securable"}, "type": item["base"]}
    found["stats"] = [{"type": "and", "filters": filters}] + unused(item)
    return found, "%d chosen modifiers" % len(filters)


def link(market, item, chosen=None):
    """The search as a page of the trade site. Making it sends no search."""
    return query_link(market, query(market, item, chosen)[0], {"price": "asc"})


def search(market, item, chosen):
    """What the cheapest listings with the chosen modifiers ask."""
    wanted, how = query(market, item, chosen)
    return dict(market.summed(market.search(wanted), how, item), at=time.time())


def price(market, text, min_sell, chosen=None, fresh=True):
    """The entry of the window for this item, searched now; fresh=False: unless its price is still kept."""
    item = parse(text)
    if chosen is None:
        if fresh:
            market.forget(market.gear_key(item))
        verdict, why, value = triage.judge(market, item, None, min_sell, True)
        # asked for by hand: a price also for what a whole tab would not be searched for
        if item.get("price") is None and value is None and item["class"] in SEARCHED and not item["unidentified"]:
            item["price"] = market.gear(item)
            value = item["worth"] = (item["price"] or {}).get("typical")
        history = History(market)
        history.record(item, item.get("price"))
        history.save()
    else:
        item["price"] = search(market, item, chosen)
        value = item["worth"] = item["price"].get("typical")
    item["grade"] = learned.judge(learned.model(market), item)
    worth = item.get("worth") if item.get("worth") is not None else value
    if worth is not None:
        verdict, why = "SELL" if worth >= min_sell else "KEEP", "; ".join(filter(None, [(item.get("price") or {}).get("how")]))
    elif chosen is not None:
        verdict, why = "CHECK", "no listing with the chosen modifiers"
    rates = {}
    with contextlib.suppress(MarketError):  # the rates of this search, to say its price in orbs
        rates = {"divine": market.divine(), "chaos": market.rate("chaos")}
    return dict(triage.detail(market, None, dict(item, worth=worth), verdict, why, None, 1), state="done", rates=rates)


class Asks(Exception):
    """A request would be needed."""


def glance(text, min_sell, market=None):
    """(entry, sure): the price of an item from what is on this computer, at once. sure: as good as a search. Otherwise it is an old price or
    what similar items were worth, to be shown while the trade site is asked; (None, False) when nothing is known."""
    market = market or Market()

    def no_request(*_, **__):
        raise Asks()
    market.get = no_request
    try:
        entry = price(market, text, min_sell, None, False)
        return (entry, True) if entry["worth"] is not None else (None, False)
    except (Asks, MarketError):
        pass
    item = parse(text)
    try:
        old = market.cache.get(market._key(market.gear_key(item)))
        known = old and old["price"] or History(market).estimate(item)
        if not known or known.get("typical") is None:
            return None, False
        rates = {"divine": market.divine(), "chaos": market.rate("chaos")}
        item.update(price=known, worth=known["typical"], grade=None)
        return dict(triage.detail(market, None, item, "CHECK", known["how"], None, 1), state="done", rates=rates), False
    except (Asks, MarketError):
        return None, False


def keep(market, path, entry):
    """Writes the new price over that of the same item in the file of a tab."""
    try:
        rates = {"divine": market.divine(), "chaos": market.rate("chaos")}
    except MarketError:
        rates = None  # it may ask the site, so not inside the transaction
    with store.transaction(path):
        saved = store.load(path)
        items = saved.setdefault("items", [])
        same = [n for n, old in enumerate(items) if bare(old["text"]) == bare(entry["text"])]
        for n in same:
            items[n] = dict(items[n], **{key: entry[key] for key in ("verdict", "why", "worth", "price", "state", "grade")})
        if not same:
            items.append(entry)
        if rates:
            saved.setdefault("rates", rates)
        store.save(path, saved)


def main():
    options = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    options.add_argument("file")
    options.add_argument("--mods")
    options.add_argument("--details")
    options.add_argument("--kept", action="store_true")
    options.add_argument("--min-sell", type=float, default=2.0)
    args = options.parse_args()
    with open(args.file, encoding="utf-8-sig") as f:
        text = f.read().strip()
    chosen = None
    if args.mods:
        with open(args.mods, encoding="utf-8") as f:
            chosen = json.load(f)
    market = Market()

    def say(event):
        print(triage.PROGRESS + json.dumps(event), flush=True)

    def run():
        while True:
            try:
                entry = price(market, text, args.min_sell, chosen, not args.kept)
                break
            except RateLimited as error:
                say({"phase": "limit", "wait": error.wait})
                time.sleep(error.wait + 1)
        if args.details:
            keep(market, args.details, entry)
        say({"phase": "result", "item": entry})
        return ""
    cli.run(run)


if __name__ == "__main__":
    main()
