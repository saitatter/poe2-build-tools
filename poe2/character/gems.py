"""What 20% quality is worth on every skill gem, with its price in Gemcutter's Prisms.

Usage: python -m poe2.character.gems [--conditions FLAG,FLAG] [--build NAME]
"""
import argparse

from poe2.core import builds, cli, config
from poe2.core.measure import legend, tables
from poe2.core.pob_engine import Engine
from poe2.trade.market import Market, MarketError

PRISM = 5  # % quality from one Gemcutter's Prism


def rank(engine, xml, conditions=""):
    """[row]: skill, gem, level, quality, damage % (average of the skills), ehp %, effect."""
    found = tables(engine, xml, "gems.lua", conditions)[0]
    rows = []
    for n, line in enumerate(found[0][1:], 1):
        damage = [(float(lines[n][5]) / float(lines[0][1]) - 1) * 100 if float(lines[0][1]) else 0.0 for lines in found]
        rows.append({"skill": line[1], "gem": line[2], "level": line[3], "quality": int(line[4]), "damage": sum(damage) / len(damage),
                     "ehp": (float(line[6]) / float(found[0][0][2]) - 1) * 100, "effect": line[9]})
    return rows


def prisms(row):
    return -(-(20 - row["quality"]) // PRISM)


def report(rows, prism, conditions=""):
    def show(row):
        return "  %s%s | %d%% -> 20%% | %d Gemcutter's Prisms%s | %s" % (
            row["gem"], " (in %s)" % row["skill"] if row["skill"] != row["gem"] else "", row["quality"], prisms(row),
            ", ~%.0f ex" % (prisms(row) * prism) if prism else "", row["effect"])
    counted = sorted((r for r in rows if abs(r["damage"]) + abs(r["ehp"]) > 0.05), key=lambda r: -r["damage"] - config.EHP_WEIGHT * r["ehp"])
    silent = [r for r in rows if r not in counted]
    lines = ["Quality PoB can measure:"] + ["%s\n      damage %+.1f%%, EHP %+.1f%%" % (show(r), r["damage"], r["ehp"]) for r in counted]
    lines += [] if counted else ["  none"]
    if silent:
        lines += ["No effect in PoB; judge the text (it may still be worth it):"] + [show(r) for r in silent]
    return "\n".join(lines + ["Gems with no quality effect in PoB's data are not listed.", legend(conditions, "", 0)])


def value(engine, xml, market, conditions=""):
    rows = rank(engine, xml, conditions)
    try:
        prism = market.ninja().get("gemcutter's prism")
    except MarketError:
        prism = None
    return report(rows, prism, conditions)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--conditions", default="", help="PoB config flags, comma separated")
    parser.add_argument("--build", default=config.BUILD)
    args = parser.parse_args()
    cli.run(lambda: value(Engine(), builds.load(args.build), Market(), args.conditions))


if __name__ == "__main__":
    main()
