"""Persistent skills that could use free spirit: what they cost and what PoB counts of them.

Usage: python -m poe2.character.spirit [--spirit N] [--conditions FLAG,FLAG] [--build NAME]
"""
import argparse

from poe2.core import builds, cli, config
from poe2.core.measure import legend, tables
from poe2.core.pob_engine import Engine


def value(engine, xml, spirit=None, conditions=""):
    limit = {} if spirit is None else {"limit": spirit}
    ask = lambda skills, **more: tables(engine, xml, "spirit.lua", conditions, skills=skills, **limit, **more)[0]
    first = ask(config.SKILLS[:1])[0]
    free = int(float(first[0][1]))
    limit_shown = free if spirit is None else spirit
    base, pool = float(first[1][1]), float(first[1][2])
    skills = {line[1]: line for line in first if line[0] == "skill"}
    damage = {name: [float(line[4]) / base - 1 if base else 0.0] for name, line in skills.items()}
    # the other skills only need the ones that did something for the first
    names = [name for name, line in skills.items() if abs(damage[name][0]) > 0.0005 or abs(float(line[5]) / pool - 1) > 0.0005]
    if names:
        for lines in ask(config.SKILLS[1:], only="|".join(names)) if config.SKILLS[1:] else []:
            for line in lines:
                if line[0] == "skill":
                    damage[line[1]].append(float(line[4]) / float(lines[1][1]) - 1)
    rows = [(sum(damage[name]) / len(damage[name]) * 100, (float(line[5]) / pool - 1) * 100, int(line[2]), name, int(line[3]),
             line[6], line[7]) for name, line in skills.items()]
    costs = [int(line[2]) for line in first if line[0] == "cost"]
    lines = ["Free spirit: %d. Shown: skills that cost up to %d." % (free, limit_shown)]
    counted = sorted((r for r in rows if abs(r[0]) > 0.05 or abs(r[1]) > 0.05), key=lambda r: -r[0] - config.EHP_WEIGHT * r[1])
    lines.append("With an effect in PoB:")
    lines += ["  damage %+.1f%%, EHP %+.1f%% | %d spirit | %s (level %d) | %s" % (d, e, cost, name, level, text)
              for d, e, cost, name, level, _, text in counted] or ["  none"]
    silent = sorted((r for r in rows if r not in counted), key=lambda r: (r[2], r[3]))
    if silent:
        lines.append("No effect in PoB. That does not mean useless: triggers, explosions and conditional buffs are not in the DPS.")
        lines += ["  %d spirit | %s (level %d) | %s" % (cost, name, level, text) for _, _, cost, name, level, _, text in silent]
    if not rows and costs:
        lines.append("Nothing fits. Cheapest: %d spirit. Pass spirit=N to see what more would buy." % min(costs))
    lines += ["Levels are the highest your level and attributes allow. Weapon requirements are not checked.", legend(conditions, "", 0)]
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--build", default=config.BUILD)
    parser.add_argument("--spirit", type=int, help="as if this much were free")
    parser.add_argument("--conditions", default="", help="PoB config flags, comma separated")
    args = parser.parse_args()
    cli.run(lambda: value(Engine(), builds.load(args.build), args.spirit, args.conditions))


if __name__ == "__main__":
    main()
