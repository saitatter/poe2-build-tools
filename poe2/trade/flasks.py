"""Flasks and charms for find_upgrades. PoB's DPS does not include them, so nothing is ranked: they are compared by what PoB reads
from them (amount recovered, duration, charges and charges per use)."""

from poe2.core import store
from poe2.core.measure import text_file
from poe2.trade.listings import item_link, mods, quality, search, summary
from poe2.trade.kinds import KINDS
from poe2.trade.market import MarketError
from poe2.trade.searches import restrict

AMOUNT, PER_SECOND, COSTS_LIFE = "explicit.stat_700317374", "explicit.stat_1873752457", "explicit.stat_959641748"
INSTANT_PART, INSTANT, ON_KILL = "explicit.stat_2503377690", "explicit.stat_1526933524", "explicit.stat_828533480"

# kind -> (label, base or None, unique name or None, required stats, at least one of)
SEARCHES = {
    "life flask": [("amount + charges/s", "Ultimate Life Flask", None, [(AMOUNT, 50), (PER_SECOND, 0.1)], []),
                   ("instant", "Ultimate Life Flask", None, [(AMOUNT, 40)], [(INSTANT, None), (INSTANT_PART, 20)])],
    "mana flask": [("amount + charges/s", "Ultimate Mana Flask", None, [(AMOUNT, 60), (PER_SECOND, 0.1)], []),
                   ("instant + charges/s", "Ultimate Mana Flask", None, [(PER_SECOND, 0.1)], [(INSTANT, None), (INSTANT_PART, 20)])],
    "charm": [("bleed", "Staunching Charm", None, [], [(PER_SECOND, 0.1), (ON_KILL, 20)]),
              ("stun", "Stone Charm", None, [], [(PER_SECOND, 0.1), (ON_KILL, 20)]),
              ("Sanguis Heroum", "Staunching Charm", "Sanguis Heroum", [], []),
              ("Rite of Passage", "Golden Charm", "Rite of Passage", [], [])],
}


def queries(kind, level, budget, base=None):
    """[(label, query, sort)], cheapest first. With a base only that base is searched, in every way that is not about another one."""
    found, seen = [], set()
    stat = lambda i, least: {"id": i, "value": {"min": least}} if least is not None else {"id": i}
    for label, usual, unique, need, any_of in SEARCHES[kind]:
        shape = str((need, any_of))
        if base and (unique and usual != base or shape in seen):
            continue
        seen.add(shape)
        stats = [{"type": "and", "filters": [stat(*s) for s in need]}]
        if kind == "mana flask":  # "Removes 15% of Mana Recovered from Life when used"
            stats.append({"type": "not", "filters": [{"id": COSTS_LIFE}]})
        if any_of:
            stats.append({"type": "count", "value": {"min": 1}, "filters": [stat(*s) for s in any_of]})
        query = {"status": {"option": "securable"}, "type": base or usual, "stats": stats, "filters": {
            "type_filters": {"filters": {"category": {"option": KINDS[kind].category}}}, "req_filters": {"filters": {"lvl": {"max": level}}},
            "trade_filters": {"filters": {"price": {"max": budget}}}}}
        if unique:
            query["name"] = unique
        found.append(("%s: %s" % (base, label) if base and not unique and kind != "charm" else base if base and not unique else label,
                      query, {"price": "asc"}))
    return found


def flask_text(item):
    title = [item["name"], item["baseType"]] if item.get("name") else [item["typeLine"]]
    implicits = mods(item, "implicitMods")
    return "\n".join(["Rarity: " + item.get("rarity", "Normal")] + title + ["Quality: %d" % quality(item), "Implicits: %d" % len(implicits)]
                     + implicits + mods(item, "explicitMods"))


def describe(values, mana):
    life, mana_total, duration, instant, used, most, gain = values
    return "%.0f %s over %.1fs, %.0f%% instant, %d/%d charges per use, x%.2f charge gain" % (
        mana_total if mana else life, "mana" if mana else "life", duration, instant, used, most, gain)


def report(engine, xml, market, kind, budgets, level, options, raw, replay=False):
    lines = []

    class Log:
        write = staticmethod(lambda text: text.strip() and lines.append(text.strip()))
        flush = staticmethod(lambda: None)
    if replay:
        groups = store.load(raw).get("groups")
        if not groups:
            raise ValueError("no saved listings for " + kind)
    else:
        only = {"require": options.get("require")}  # the base is already in the searches
        asked = restrict(queries(kind, level, budgets[-1], options.get("base")), only, market, KINDS[kind].item_class, wide=False)
        groups = []
        for one in asked:
            failed = []
            groups.append([one[0], list(search(market, [one], Log, failed, most=10).values())])
            if failed:
                break  # refused: nothing more until the site allows it
        entries = {e["id"]: e for _, found in groups for e in found}
        if not entries:
            raise MarketError("\n".join(lines + ["no listings"]))
        store.save(raw, {"groups": groups, "listings": entries})
    values, mana = {}, kind == "mana flask"
    if kind != "charm":
        with text_file([flask_text(e["item"]) for _, found in groups for e in found]) as path:
            rows = (line.split() for line in engine.run("flasks.lua", xml, {"items": path}).splitlines())
            values = {r[0]: [float(v) for v in r[1:]] for r in rows}
        worn = values.get("now_mana" if mana else "now_life")
        lines.append("Worn: " + (describe(worn, mana) if worn else "nothing"))
    number = 0
    for label, found in groups:
        lines.append("\n== " + label)
        for place, entry in enumerate(found):
            number += 1
            if place >= 6 or not entry["listing"].get("price"):
                continue
            lines.append(summary(entry))
            if str(number) in values:
                lines.append("      " + describe(values[str(number)], mana))
            lines.append("      " + item_link(market, entry))
    lines.append("\nPoB's damage does not include flasks and charms, so this is not a ranking. A resistance charm is wasted when that resistance is capped.")
    return "\n".join(lines)
