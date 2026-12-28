"""Every skill of the build side by side: damage to a boss and to a normal enemy, what it costs, and what it reaches.

Usage: python -m poe2.character.skills [--conditions FLAG,FLAG] [--build NAME]
"""
import argparse

from poe2.core import builds, cli, config
from poe2.core.pob_engine import Engine

FIELDS = ("dps", "speed", "mana_second", "mana", "ward", "projectiles", "chains", "forks", "pierces", "radius")


def read(text):
    """{(group, holder, name, part): row} of the lines of skills.lua"""
    rows = {}
    for line in text.splitlines():
        kind, group, holder, name, part, *values = line.split("\t")
        rows[group, holder, name, part] = dict(zip(FIELDS, map(float, values)), holder=holder, name=name, part=part,
                                               hidden=[h for h in values[len(FIELDS)].split(", ") if h])
    return rows


def reach(row):
    words = [("%g projectiles", row["projectiles"], 1), ("%g chains", row["chains"], 0), ("%g forks", row["forks"], 0),
             ("pierces %g", row["pierces"], 0), ("%.1f m area", row["radius"], 0)]
    return ", ".join(text % number for text, number, least in words if number > least) or "one target"


def report(boss, normal, mana=0.0, regeneration=0.0, conditions=""):
    """boss, normal: read() against a Pinnacle boss and a normal enemy."""
    rows = sorted(boss.items(), key=lambda r: -r[1]["dps"])
    if not rows:
        return "PoB has no damage for any skill of this build."
    best = rows[0][1]["dps"]
    lines = ["Damage to ONE target, best first (boss / normal enemy, share of the best):"]
    for key, row in rows:
        if row["dps"] < 0.01 * best:
            continue
        name = row["name"] + (" (%s)" % row["part"] if row["part"] else "") + (" in %s" % row["holder"] if row["holder"] else "")
        drain = row["mana_second"] - regeneration
        cost = "no mana" if not row["mana"] else "%.0f mana a use%s" % (
            row["mana"], ", empty after %.0f s of use" % (mana / drain) if mana and drain > 0 and not row["holder"] else "")
        lines.append("  %7.0f / %7.0f  %3.0f%% | %s | %s%s | %s%s" % (
            row["dps"], normal.get(key, row)["dps"], 100 * row["dps"] / best, name, cost, ", %.0f Runic Ward" % row["ward"] if row["ward"] else "",
            reach(row), " | not all calculated: " + ", ".join(row["hidden"]) if row["hidden"] else ""))
    own = [row for _, row in rows if not row["holder"] and row["speed"] > 0]
    if len(own) > 1 and own[0]["name"] != own[1]["name"] and own[0]["dps"] > 1.5 * own[1]["dps"]:
        lines.append("For a single strong enemy use %s: %.1f times the damage of %s." % (own[0]["name"], own[0]["dps"] / own[1]["dps"], own[1]["name"]))
    return "\n".join(lines + [
        "One projectile and one part of a skill are counted: extra projectiles, chains, forks and parts such as a beam hit other enemies, so they "
        "matter in packs and not in this order.",
        "A skill inside another one works only while that one is active. Always on: %s." % (conditions or "no extra condition")])


def value(engine, xml, conditions="", loadout=None):
    args = {"off": config.DISABLED, "conditions": conditions, "loadout": loadout}
    found = [read(engine.run("skills.lua", xml, dict(args, boss=boss))) for boss in ("Pinnacle", "None")]
    state = dict(line.split("\t")[1:] for line in engine.run("weak.lua", xml, dict(args, boss="Pinnacle")).splitlines() if line.startswith("value"))
    return report(*found, float(state["Mana"]), float(state["ManaRegenRecovery"]), conditions)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--build", default=config.BUILD)
    parser.add_argument("--conditions", default="", help="PoB config flags, comma separated")
    args = parser.parse_args()
    cli.run(lambda: value(Engine(), builds.load(args.build), args.conditions))


if __name__ == "__main__":
    main()
