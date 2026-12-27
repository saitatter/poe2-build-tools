"""Ways to meet the attribute requirements of an item (or of what is worn): attribute passives that can be switched, runes, and a
spare amulet for the moment of equipping.

Usage: python -m poe2.character.requirements [ITEM] [--slot "Ring 1"] [--build NAME]
ITEM: the name of a listing found by find_upgrades or a text file with item text. Without it the worn items are checked.
"""
import argparse, math, os

from poe2.core import builds, cli, config
from poe2.core.measure import combined, gains, problems, tables, text_file
from poe2.core.pob_engine import Engine
from poe2.trade.check_set import parse
from poe2.trade.listings import query_link
from poe2.trade.market import Market, MarketError

FULL = {"Str": "Strength", "Dex": "Dexterity", "Int": "Intelligence"}
RUNES = {"Str": ("Greater Robust Rune", 12), "Dex": ("Greater Adept Rune", 12), "Int": ("Greater Resolve Rune", 12)}
NODE = 5  # attribute points of one attribute passive


def study(engine, xml, item=None, slot="", conditions=""):
    """What requirements.lua reports, with every change compared to the item simply worn."""
    runes = ",".join(name for name, _ in RUNES.values())
    if item:
        with text_file(["%s\n%s" % (slot, item)]) as path:
            found = tables(engine, xml, "requirements.lua", conditions, items=path, runes=runes)[0]
    else:
        found = tables(engine, xml, "requirements.lua", conditions, runes=runes)[0]
    first = found[0]
    facts = {"slot": next((l[1:3] for l in first if l[0] == "slot"), None),
             "have": {l[1]: tuple(map(int, map(float, l[2:5]))) for l in first if l[0] == "have"},
             "empty": {l[1]: tuple(map(int, map(float, l[2:4]))) for l in first if l[0] == "empty"},
             "nodes": [tuple(l[1:4]) for l in first if l[0] == "node"], "switch": {}, "runes": []}
    base = combined([next(l for l in lines if l[0] == "base") for lines in found], 1)
    for n, line in enumerate(first):
        same = [lines[n] for lines in found]
        if line[0] == "switch":
            new = combined(same, 4)
            facts["switch"][line[1], line[2], int(line[3])] = gains(new, base)
        elif line[0] == "rune":
            new = combined(same, 5)
            dps, ehp, score = gains(new, base)
            broken = [p for p in problems(new, base) if "attribute" not in p]
            facts["runes"].append({"slot": line[1], "socket": int(line[2]), "old": line[3], "new": line[4], "dps": dps, "ehp": ehp,
                                   "score": score, "broken": broken})
    return facts


def choices(facts, attribute, known=None):
    """The sockets a rune for this attribute could go in, the smallest loss first; a rune worth more than 20 ex counts as a loss too."""
    lost = lambda r: (known or {}).get(r["old"].lower(), 0) / 20
    return sorted((r for r in facts["runes"] if r["new"] == RUNES[attribute][0]), key=lambda r: (bool(r["broken"]), lost(r) - r["score"]))


def solve(facts, attribute, most_runes=2, known=None):
    """[(number of runes, [rune rows], [(attribute given up, nodes)])]: every number of runes with the fewest switched passives."""
    amount, needed, _ = facts["have"][attribute]
    missing = needed - amount
    if missing <= 0:
        return []
    name, size = RUNES[attribute]
    sockets = choices(facts, attribute, known)
    held = {a: sum(node[1] == a for node in facts["nodes"]) for a in facts["have"]}
    spare = sorted(((min(held[a], max(0, have - need) // NODE), a) for a, (have, need, _) in facts["have"].items() if a != attribute),
                   reverse=True)
    ways = []
    for count in range(min(most_runes, len(sockets)) + 1):
        nodes, given = max(0, math.ceil((missing - count * size) / NODE)), []
        for most, source in spare:
            take = min(most, nodes)
            nodes -= take
            given += [(source, take)] if take else []
        if nodes == 0:
            ways.append((count, sockets[:count], given))
            if not given:
                break
    return ways


def at_equip(facts, attribute, gained):
    """Points short while the item is put on, if its own attributes do not count then: (now, with the amulet off)."""
    if attribute not in facts["empty"]:
        return 0, 0
    own = facts["have"][attribute][2]
    return tuple(max(0, own - amount - gained) for amount in facts["empty"][attribute])


def amulet_link(market, attribute, least, level):
    query = {"status": {"option": "securable"}, "stats": [{"type": "and", "filters": [
        {"id": "pseudo.pseudo_total_" + FULL[attribute].lower(), "value": {"min": least}}]}],
        "filters": {"type_filters": {"filters": {"category": {"option": "accessory.amulet"}}},
                    "req_filters": {"filters": {"lvl": {"max": level}}}}}
    return query_link(market, query, {"price": "asc"})


def report(facts, known, market, level):
    slot = facts["slot"]
    lines = ["%s in %s" % (slot[1], slot[0]) if slot else "Worn items"]
    lines += ["  %-12s %d of %d%s" % (FULL[a], have, need, "  MISSING %d" % (need - have) if need > have else "  (%d spare)" % (have - need))
              for a, (have, need, _) in facts["have"].items()]
    for attribute, (have, need, _) in facts["have"].items():
        gained = 0
        if need > have:
            ways = solve(facts, attribute, known=known)
            lines.append("Ways to get %d %s:" % (need - have, FULL[attribute]))
            if not ways:
                lines.append("  none with two runes and spare passives: a ring, amulet or armour with %s is needed" % FULL[attribute])
            for count, runes, given in ways:
                parts, dps, ehp = [], 0.0, 0.0
                for rune in runes:
                    price = known.get(rune["new"].lower())
                    parts.append("%s in %s socket %d, in place of %s%s%s" % (
                        rune["new"], rune["slot"], rune["socket"], rune["old"], " (~%.3g ex)" % price if price is not None else "",
                        " BREAKS: " + ", ".join(rune["broken"]) if rune["broken"] else ""))
                    dps, ehp = dps + sum(rune["dps"]) / len(rune["dps"]), ehp + rune["ehp"]
                for source, nodes in given:
                    near = [n[2] for n in facts["nodes"] if n[1] == source]
                    parts.append("switch %d %s passives to %s (yours are near %s)" % (
                        nodes, FULL[source], FULL[attribute], ", ".join(sorted(set(near)))))
                    change = facts["switch"].get((source, attribute, nodes))
                    if change:
                        dps, ehp = dps + sum(change[0]) / len(change[0]), ehp + change[1]
                lines.append("  - %s | damage %+.1f%%, EHP %+.1f%%" % (" AND ".join(parts), dps, ehp))
            if ways and ways[-1][0]:
                lines.append("  Sockets for the rune: " + "; ".join("%s %d (%s%s) damage %+.1f%%, EHP %+.1f%%%s" % (
                    r["slot"], r["socket"], r["old"], ", ~%.3g ex" % known[r["old"].lower()] if r["old"].lower() in known else "",
                    sum(r["dps"]) / len(r["dps"]), r["ehp"], ", breaks " + ", ".join(r["broken"]) if r["broken"] else "")
                    for r in choices(facts, attribute, known)))
                lines.append("  PoB may count nothing for the old rune: read what it does first.")
            gained = need - have
        now, bare = at_equip(facts, attribute, gained)
        if now:
            lines += ["While equipping it, %d %s are still short if its own attributes do not count at that moment (reported by players, "
                      "not confirmed by GGG)." % (now, FULL[attribute]),
                      "  Put on an amulet with %d %s, equip the item, then put your own amulet back: %s" % (
                          bare, FULL[attribute], amulet_link(market, attribute, bare, level))]
    if sum(need > have for have, need, _ in facts["have"].values()) > 1:
        lines.append("Several attributes are short: the same spare passives and sockets cannot be used twice.")
    lines.append("A replaced rune is destroyed. Attribute passives are switched for gold without refunding what is behind them. The effect of "
                 "several changes is added up, not measured together.")
    return "\n".join(lines)


def value(engine, xml, market, item=None, slot="", conditions=""):
    import xml.etree.ElementTree as ET
    body = None
    if item:
        _, named, body, _ = parse(item)
        slot = slot or named
    facts = study(engine, xml, body, slot or "", conditions)
    try:
        known = market.ninja()
    except MarketError:
        known = {}
    return report(facts, known, market, int(ET.fromstring(xml).find("Build").get("level")))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("item", nargs="?")
    parser.add_argument("--slot", default="")
    parser.add_argument("--conditions", default="", help="PoB config flags, comma separated")
    parser.add_argument("--build", default=config.BUILD)
    args = parser.parse_args()
    item = os.path.abspath(args.item) if args.item and os.path.isfile(args.item) else args.item
    cli.run(lambda: value(Engine(), builds.load(args.build), Market(), item, args.slot, args.conditions))


if __name__ == "__main__":
    main()
