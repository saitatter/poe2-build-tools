"""Another stage of a guide with your own or found items: is the whole change worth it, and what does it still miss?

The tree, jewels and skills come from a loadout of the guide build, the equipment and settings from your build, and the
given items replace what is worn.

Usage: python -m poe2.character.simulate --loadout "Mana Aspirational" [ITEM...] [--mods "Gain 92% of Damage as Extra Lightning Damage"]...
       [--conditions FLAG,FLAG] [--build NAME] [--guide-build NAME]
ITEM: as for check_set.py.
"""
import argparse, os

from poe2.core import builds, cli, config
from poe2.trade.check_set import change_lines, parse, place, price_lines
from poe2.trade.market import Market
from poe2.core.measure import CAP, gains, legend
from poe2.core.pob_engine import Engine


def missing(row):
    """What stops this set from being worn, or leaves it open to damage."""
    found = ["%s res %d, %d under the cap" % (r, row[r], CAP - row[r]) for r in ("fire", "cold", "lightning") if row[r] < CAP]
    if row["short"]:
        found.append("%d attribute points short: some items or gems cannot be used" % row["short"])
    if row["spirit"] < 0:
        found.append("%d spirit short: not all of the persistent skills can be on, so the numbers are too high" % -row["spirit"])
    if row["charms"] > row["charmslots"]:
        found.append("%d charms for %d charm slots" % (row["charms"], row["charmslots"]))
    return found


def simulate(engine, xml, guide_xml, loadout, texts=(), mods=(), conditions="", market=None):
    items = [parse(t) for t in texts]
    now = place(engine, xml, [], conditions=conditions)
    then = place(engine, builds.dress(guide_xml, xml, loadout), items, loadout=loadout, conditions=conditions,
                 mods="\n".join(mods))
    old = now["old"]
    slots, new = min(then["ways"], key=lambda way: (len(missing(way[1])), -gains(way[1], old)[2]))
    lines = ["Simulated: %s, %d passive points. Now: level %d, %d passive points." % (loadout, then["tree"][0], now["tree"][1], now["tree"][0])]
    if then["tree"][0] > now["tree"][0]:
        lines.append("The simulated tree has %d points more than you do; that is part of the gain." % (then["tree"][0] - now["tree"][0]))
    if items:
        lines += ["New items:"] + price_lines(items, slots, then["worn"], market)
    lines += ["Change against now:"] + ["  " + line for line in change_lines(new, old)]
    short = missing(new)
    lines.append("STILL MISSING: " + "; ".join(short) if short else "Resistances, attributes, spirit and charms are fine.")
    for key, unread in then["unread"].items():
        if isinstance(key, int) or key not in slots:
            lines.append("Not counted by PoB on %s: %s" % (items[key - 1][0] if isinstance(key, int) else key, " / ".join(unread)))
    if mods:
        lines.append("Added by hand, so only as good as the guess: " + "; ".join(mods))
    lines += ["Jewels are the guide's, gem levels are the ones saved in the guide build. Mana costs are not judged.",
              legend(conditions, "", 0)]
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("items", nargs="*", metavar="ITEM")
    parser.add_argument("--loadout", required=True)
    parser.add_argument("--mods", action="append", default=[], help="a modifier PoB does not calculate, written out")
    parser.add_argument("--conditions", default="", help="PoB config flags, comma separated")
    parser.add_argument("--build", default=config.BUILD)
    parser.add_argument("--guide-build", default=config.GUIDE_BUILD)
    args = parser.parse_args()
    items = [os.path.abspath(i) if os.path.isfile(i) else i for i in args.items]  # the engine changes directory
    cli.run(lambda: simulate(Engine(), builds.load(args.build), builds.load(args.guide_build), args.loadout, items, args.mods,
                             args.conditions, Market()))


if __name__ == "__main__":
    main()
