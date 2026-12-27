"""What a Vaal Orb can add to an item and what it can take away, measured in PoB.

Usage: python -m poe2.crafting.corruption [ITEM.txt] [--slot "Weapon 1"] [--augment "Greater Iron Rune"] [--conditions FLAG,FLAG] [--build NAME]
Without ITEM the item worn in --slot is used.
"""
import argparse, os

from poe2.core import builds, cli, config
from poe2.core.measure import combined, gains, legend, tables
from poe2.core.pob_engine import Engine
from poe2.trade.check_set import parse

# www.switchbladegaming.com/path-of-exile-2/vaal-orb-outcomes, checked against patch 0.5.4, read 2026-12-27; GGG publishes no numbers
ODDS = 0.25
ODDS_NOTE = "Odds: four outcomes at about 25% each, from one community guide written for patch 0.5.4. GGG publishes no numbers."


def rank(engine, xml, item=None, slot=None, augment=None, conditions=""):
    """(facts about the item, {kind: [(text, dps per skill, ehp %, score, attribute points short)]})"""
    found = tables(engine, xml, "corruption.lua", conditions, item=item, slot=slot, socket=augment)[0]
    head = dict(zip(("slot", "name", "corrupted", "sockets"), found[0][0][1:]))
    old = combined([lines[1] for lines in found], 1)
    rows = {"enchant": [], "without": [], "socket": []}
    keyed = [{(l[0], l[1]): l for l in lines[2:]} for lines in found]
    for key in keyed[0]:
        new = combined([k[key] for k in keyed], 2)
        rows[key[0]].append((key[1],) + tuple(gains(new, old)) + (int(new["short"] - old["short"]),))
    return head, rows


def expected(rows):
    """Average score of the four outcomes: (nothing, enchantment, socket, new modifiers). What replaces a lost modifier is not
    known, so the last one is a floor: it counts two of the modifiers as lost."""
    mean = lambda kind: sum(r[3] for r in rows[kind]) / len(rows[kind]) if rows[kind] else 0.0
    return 0.0, mean("enchant"), mean("socket"), 2 * mean("without")


def report(head, rows, conditions=""):
    show = lambda r: "  %+6.1f | damage %s, EHP %+.1f%% | %s%s" % (
        r[3], " / ".join("%+.1f%%" % d for d in r[1]), r[2], r[0], " | %d attribute points short: it could not be worn" % r[4] if r[4] > 0 else "")
    _, enchant, socket, reroll = expected(rows)
    lines = ["%s in %s" % (head["name"], head["slot"]), "Corrupted enchantments (one at random, middle roll):"]
    lines += [show(r) for r in sorted(rows["enchant"], key=lambda r: (-r[3], r[0]))] or ["  none known for this base"]
    lines += ["One more socket:"] + ([show(r) for r in rows["socket"]] or ["  not measured: the item has no sockets, or no augment was given"])
    lines += ["1 to 3 modifiers replaced at random. What each one is worth now (change if it goes):"]
    lines += [show(r) for r in sorted(rows["without"], key=lambda r: (r[3], r[0]))]
    lines += ["Average score: enchantment %+.1f, socket %+.1f, modifiers replaced about %+.1f (two lost, nothing counted for the new ones)." % (
        enchant, socket, reroll), "All outcomes together: about %+.1f. %s" % (ODDS * (enchant + socket + reroll), ODDS_NOTE),
        "It cannot be undone, orbs and essences do not work on a corrupted item, and it usually sells for less: compare with price_item.",
        legend(conditions, "", 0)]
    return "\n".join(lines)


def value(engine, xml, item=None, slot=None, augment=None, conditions=""):
    if item:
        _, named, item, _ = parse(item)
        slot = slot or named or None
    if not item and not slot:
        raise ValueError("give an item or the slot it is worn in, e.g. Weapon 1")
    augment = augment or ("Greater Iron Rune" if (slot or "").startswith("Weapon") or "Bow" in (item or "") else "Greater Body Rune")
    head, rows = rank(engine, xml, item, slot, augment, conditions)
    if head["corrupted"] == "1":
        raise ValueError("%s is corrupted already" % head["name"])
    return report(head, rows, conditions)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("item", nargs="?")
    parser.add_argument("--slot")
    parser.add_argument("--augment", help="for the extra socket")
    parser.add_argument("--conditions", default="", help="PoB config flags, comma separated")
    parser.add_argument("--build", default=config.BUILD)
    args = parser.parse_args()
    item = os.path.abspath(args.item) if args.item and os.path.isfile(args.item) else args.item
    cli.run(lambda: value(Engine(), builds.load(args.build), item, args.slot, args.augment, args.conditions))


if __name__ == "__main__":
    main()
