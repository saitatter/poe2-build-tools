"""What fight conditions and affinities are worth to the build.

Usage: python -m poe2.character.extras [conditions | affinities] [--conditions FLAG,FLAG] [--build NAME]
An affinity (granted by the unique jewel Pale Sovereign's Demand) gives one bonus after another, one per worn item with a modifier of its tag.
"""
import argparse, re

from poe2.core import builds, cli, config
from poe2.core.measure import legend, tables
from poe2.core.pob_engine import Engine


def rank(engine, xml, script, conditions=""):
    """[(line of the script without its numbers, damage % averaged over the skills, EHP %, score)], best first."""
    found = tables(engine, xml, script, conditions)[0]
    rows = []
    for n, line in enumerate(found[0][1:], 1):
        start = 2 if script == "conditions.lua" else 5  # where the four numbers of passiveNumbers() are
        base = [lines[0][1:3] for lines in found]
        now = [lines[n][start:start + 2] for lines in found]
        damage = [(float(a[0]) / float(b[0]) - 1) * 100 if float(b[0]) else 0.0 for a, b in zip(now, base)]
        ehp = (float(now[0][1]) / float(base[0][1]) - 1) * 100
        mean = sum(damage) / len(damage)
        rows.append((line[:start] + line[start + 4:], mean, ehp, mean + config.EHP_WEIGHT * ehp))
    return sorted(rows, key=lambda r: -r[3])


def conditions_value(engine, xml, conditions=""):
    words = lambda name: re.sub(r"(?<=[a-z])(?=[A-Z0-9])", " ", re.sub("^(condition|buff)", "", name)).lower()
    lines = ["What each condition adds while it holds (PoB name in brackets, for the other tools' conditions= and sometimes=):"]
    lines += ["  %+5.1f | damage %+.1f%%, EHP %+.1f%% | %s (%s)" % (score, damage, ehp, words(row[1]), row[1])
              for row, damage, ehp, score in rank(engine, xml, "conditions.lua", conditions) if abs(score) >= 0.5]
    return "\n".join(lines + ["Only a gain if the build can cause it: PoB does not say whether it does, nor how often. Shock counts at PoB's default strength.",
                              legend(conditions, "", 0)])


def affinities_value(engine, xml, conditions=""):
    lines = ["Affinities with what is worn now (bonuses reached / all of them):"]
    for row, damage, ehp, score in rank(engine, xml, "affinities.lua", conditions):
        if score < 1:
            continue
        name, tag, items, count, bonuses = row[1], row[2], int(row[3]), int(row[4]), row[5].split("\x1f")
        lines.append("  %+5.1f | damage %+.1f%%, EHP %+.1f%% | %s | %d of %d, %d worn items count (tag %s)%s" % (
            score, damage, ehp, name.title(), min(items, count), count, items, tag.replace("_", " "),
            " | next: " + bonuses[items] if items < count and bonuses[items:] else ""))
    lines += ["  none adds anything"] if len(lines) == 1 else []
    return "\n".join(lines + ["The unique jewel Pale Sovereign's Demand grants them, one roll per strength (lesser, moderate, greater); find_upgrades jewel looks for the best.",
                              "Changing an item changes the count: check_set counts it.", legend(conditions, "", 0)])


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("what", choices=("conditions", "affinities"))
    parser.add_argument("--conditions", default="", help="PoB config flags that are always on, comma separated")
    parser.add_argument("--build", default=config.BUILD)
    args = parser.parse_args()
    run = conditions_value if args.what == "conditions" else affinities_value
    cli.run(lambda: run(Engine(), builds.load(args.build), args.conditions))


if __name__ == "__main__":
    main()
