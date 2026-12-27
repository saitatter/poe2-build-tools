"""Is a Timeless jewel (Heroic Tragedy, Undying Hate) worth a socket of this tree?

Usage: python -m poe2.character.timeless [--socket ID] [--seen "Old Notable=New Passive;..."] [--conditions FLAG,FLAG] [--build NAME]

What each seed does is not published and Path of Building does not have it, so a seed cannot be looked up. PoB does know every
passive that can come out. This gives the value of an average and of a lucky jewel, and with --seen the exact value of one whose
changed passives the game shows (hover over the notables with the jewel in the socket).
"""
import argparse

from poe2.core import builds, cli, config
from poe2.core.measure import FIELDS, combined, gains, legend, problems, tables
from poe2.core.pob_engine import Engine

JEWELS = {"kalguur": "Heroic Tragedy (Kalguur)", "abyss": "Undying Hate (Abyssals)"}


def study(engine, xml, conditions="", **args):
    """[{id, worn, notables, small, keystones, lost, seen, groups: {group: [(score, damage, ehp, name, text, unread)]}}], changes against now."""
    found = tables(engine, xml, "timeless.lua", conditions, **args)[0]
    size, sockets = len(FIELDS), {}
    old = combined([lines[0] for lines in found], 1)
    first = {}
    for number, line in enumerate(found[0][1:], 1):
        if line[0] == "socket":
            sockets[line[1]] = {"id": line[1], "worn": line[2], "notables": [n for n in line[3].split("\x1f") if n], "small": int(line[4]),
                                "keystones": line[5], "lost": None, "seen": None, "groups": {}}
            continue
        new, at = combined([lines[number] for lines in found], len(line) - size), sockets[line[1]]
        if line[0] == "first":
            first[line[1]] = new
        elif line[0] in ("lost", "seen"):
            at[line[0]] = gains(new, old) + (problems(new, old),)
        else:
            dps, ehp, score = gains(new, first[line[1]])
            at["groups"].setdefault(line[2], []).append((score, sum(dps) / len(dps), ehp, line[3], line[5], line[4] == "1"))
    return list(sockets.values())


def report(sockets, conditions=""):
    lines = []
    for at in sockets:
        lines.append("Socket %s, now %s: %d notables taken in the Very Large radius%s" % (
            at["id"], at["worn"], len(at["notables"]), ": " + ", ".join(at["notables"]) if at["notables"] else ""))
        if at["keystones"]:
            lines.append("  CAREFUL: it also replaces the keystones %s" % at["keystones"])
        if not at["lost"]:
            lines.append("  a Timeless jewel would change nothing here")
            continue
        many, lost = len(at["notables"]), at["lost"][2]
        lines.append("  given up (the worn jewel and what these notables do now): score %+.1f" % lost)
        if at["seen"]:
            dps, ehp, score, broken = at["seen"]
            lines.append("  THIS JEWEL: score %+.1f | damage %s, EHP %+.1f%%%s" % (
                score, " / ".join("%+.1f%%" % d for d in dps), ehp, " | BREAKS: " + ", ".join(broken) if broken else ""))
            continue
        for group, rows in sorted(at["groups"].items()):
            rows = sorted(rows, reverse=True)
            mean = sum(r[0] for r in rows) / len(rows)
            top = sum(r[0] for r in rows[:many]) + max(0, many - len(rows)) * rows[-1][0]
            lines.append("  %s: an average jewel %+.1f in all, the best one imaginable %+.1f (each notable becomes one of %d; on average %+.1f)" % (
                JEWELS[group], lost + many * mean, lost + top, len(rows), mean))
            lines += ["    %+5.1f | damage %+.1f%%, EHP %+.1f%% | %s | %s%s" % (
                r[0], r[1], r[2], r[3], r[4], " | not all of it counted by PoB" if r[5] else "") for r in rows[:5] if r[0] > 0.2]
    return "\n".join(lines + [
        "The seed that gives a certain passive is not published, so no jewel can be picked by its number. All outcomes are taken as equally likely, "
        "which is an assumption, and values are added up. Before keeping one, put it in the socket, read the changed notables in the game and give "
        "them as seen.", legend(conditions, "", 0)])


def value(engine, xml, socket=None, seen=None, conditions=""):
    args = {k: v for k, v in (("socket", socket), ("seen", seen)) if v}
    if seen and not socket:
        raise ValueError("give the socket the jewel is in, too")
    return report(study(engine, xml, conditions, **args), conditions)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--socket", help="number of the socket, as in 'Jewel 36634'")
    parser.add_argument("--seen", help='what the game shows, e.g. "Careful Aim=Scorched Earth;Heavy Ammunition=Firedancer"')
    parser.add_argument("--conditions", default="", help="PoB config flags, comma separated")
    parser.add_argument("--build", default=config.BUILD)
    args = parser.parse_args()
    cli.run(lambda: value(Engine(), builds.load(args.build), args.socket, args.seen, args.conditions))


if __name__ == "__main__":
    main()
