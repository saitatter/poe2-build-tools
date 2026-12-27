"""What passives are worth in PoB, and campaign rewards the build does not have.

Usage: python passives.py [--build NAME] [--guide-build NAME] [--loadout TITLE] [--conditions FLAG,FLAG] [--skill NAME]
       python passives.py --campaign [--build NAME]
"""
import argparse, os, sys
import xml.etree.ElementTree as ET

import config

HERE = os.path.dirname(os.path.abspath(__file__))


def guide_nodes(xml, loadout=None):
    """(loadout title, node ids) of a guide build."""
    specs = {s.get("title", "Default"): s.get("nodes") or "" for s in ET.fromstring(xml).iter("Spec")}
    if loadout and loadout not in specs:
        raise ValueError("no loadout %s: use one of %s" % (loadout, ", ".join(specs)))
    if not loadout and len(specs) > 1:
        raise ValueError("choose the guide loadout: " + ", ".join(specs))
    title = loadout or next(iter(specs))
    return title, specs[title]


def table(rows):
    """rows: (kind, points, damage %, EHP %, attribute points short, name)"""
    def worth(row):
        return (row[2] + config.EHP_WEIGHT * row[3]) / row[1]

    def show(row, sign=1):
        short = ", %d attribute points short" % row[4] if row[4] else ""
        return "  %5.2f per point | %d points | damage %+.1f%%, EHP %+.1f%%%s | %s" % (
            sign * worth(row) + 0.0, row[1], row[2], row[3], short, row[5])

    have = sorted((r for r in rows if r[0] == "have"), key=lambda r: -worth(r))
    guide = sorted((r for r in rows if r[0] == "guide"), key=lambda r: -worth(r))
    lines = ["Weakest allocated branches (change if refunded):"] + [show(r, -1) for r in have[:12]]
    if guide:
        lines += ["Guide passives not taken, with the path to them (change if taken):"] + [show(r) for r in guide[:15]]
    return "\n".join(lines + ["Per point = damage %% + %g x EHP %%. PoB shows nothing for pierce, ailment chance and conditional passives: "
                              "a zero is not proof that a passive is weak. Conditions can be switched on, "
                              "e.g. conditionEnemyShocked." % config.EHP_WEIGHT])


def value(engine, xml, guide_xml=None, loadout=None, conditions="", skill=None):
    title, nodes = guide_nodes(guide_xml, loadout) if guide_xml else (None, "")
    text = engine.run(os.path.join(HERE, "lua", "nodes.lua"), xml, {
        "guide": nodes, "cond": conditions, "skill": skill or config.SKILLS[0], "off": config.DISABLED, "boss": "Pinnacle"})
    rows = []
    for line in text.splitlines():
        kind, points, damage, ehp, short, name = line.split("\t")
        rows.append((kind, int(points), float(damage), float(ehp), int(short), name))
    return ("Guide loadout: %s\n" % title if title else "") + table(rows)


def campaign(engine, xml):
    rows = [line.split("\t") for line in engine.run(os.path.join(HERE, "lua", "campaign.lua"), xml).splitlines()]
    missing = ["  %s: %s" % (name, gives) for state, name, gives in rows if state == "missing"]
    if not rows:
        return "This version of PoB's tree data has no campaign rewards."
    return "%d of %d campaign rewards are in the build.%s" % (
        len(rows) - len(missing), len(rows), "\nNot in the build (check in game, the import may miss some):\n"
        + "\n".join(missing) if missing else "")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--build", default=config.BUILD)
    parser.add_argument("--guide-build", default=config.GUIDE_BUILD)
    parser.add_argument("--loadout", help="guide loadout to compare with")
    parser.add_argument("--conditions", default="", help="PoB config flags, comma separated")
    parser.add_argument("--skill")
    parser.add_argument("--campaign", action="store_true", help="list campaign rewards instead")
    args = parser.parse_args()
    from pob_engine import Engine, PobError, load_build
    from pob_mcp import build_path
    failed = False
    try:
        xml = load_build(build_path(args.build))
        if args.campaign:
            text = campaign(Engine(), xml)
        else:
            text = value(Engine(), xml, load_build(build_path(args.guide_build)), args.loadout, args.conditions, args.skill)
    except (ValueError, OSError, PobError) as error:
        text, failed = str(error), True
    sys.stdout.buffer.write((text + "\n").encode("utf-8"))
    sys.stdout.flush()
    os._exit(1 if failed else 0)  # skip the headless Lua teardown


if __name__ == "__main__":
    main()
