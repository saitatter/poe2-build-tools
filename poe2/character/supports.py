"""Support gems for a skill, also for one that sits inside another skill (Mirage Deadeye and other gems that hold skills).

Usage: python -m poe2.character.supports SKILL [--sockets 5] [--lineage] [--conditions FLAG,FLAG] [--build NAME]
"""
import argparse
import xml.etree.ElementTree as ET

from poe2.core import builds, cli, config
from poe2.core.pob_engine import Engine

KEYS = ("skill", "sockets", "lineage", "off", "exclude", "top", "loadout", "boss", "conditions")
CONDITIONAL = "Hit and Run,Ambrosia"
COLOURS = {"1": "R", "2": "G", "3": "B", "4": "W"}


def holder(xml, skill):
    """The first gem of the group that holds this skill: itself, or for example Mirage Deadeye."""
    inside = None
    for group in builds.active(ET.fromstring(xml), "Skills", "SkillSet", "activeSkillSet").findall("Skill"):
        names = [gem.get("nameSpec") for gem in group.findall("Gem")]
        if names[:1] == [skill]:
            return skill
        inside = inside or (names[0] if skill in names[1:] else None)
    return inside or skill


def meta(engine, xml, skill, asked):
    """What meta.lua measured: {"inner", "gems", "room", "alone", "rows"}"""
    found = {"inner": "", "gems": [], "room": {}, "alone": None, "rows": []}
    for line in engine.run("meta.lua", xml, dict(asked, skill=skill)).splitlines():
        kind, *parts = line.split("\t")
        if kind == "inner":
            found["inner"] = parts[0] if parts else ""
        elif kind == "gem":
            found["gems"].insert(0, parts)
        elif kind == "room":
            found["room"][parts[0]] = int(parts[1]), int(parts[2])
        elif kind == "alone":
            found["alone"] = float(parts[0])
        elif kind == "row":
            found["rows"].append({"kind": parts[0], "name": parts[1], "colour": parts[2], "lineage": bool(parts[3]), "hidden": bool(parts[4]),
                                  "damage": float(parts[5]), "own": float(parts[6]), "active": float(parts[7]), "cooldown": float(parts[8]), "text": parts[9]})
    return found


def meta_report(skill, own, found, exclude=CONDITIONAL, most=12):
    if not found["inner"]:
        return "PoB has no damage for the skills inside %s." % skill
    now = next(r for r in found["rows"] if r["kind"] == "now")
    percent = lambda new, old: (new / old - 1) * 100 if old else 0.0
    left_out = [name for name in exclude.split(",") if name]

    def show(row, back=False):
        if back:  # what is lost without it, as the gain of having it
            damage, mine = percent(now["damage"], row["damage"]), percent(now["own"], row["own"])
            active, cooldown = now["active"] - row["active"], now["cooldown"] - row["cooldown"]
        else:
            damage, mine = percent(row["damage"], now["damage"]), percent(row["own"], now["own"])
            active, cooldown = row["active"] - now["active"], row["cooldown"] - now["cooldown"]
        parts = ["%+.1f%% %s" % (damage, found["inner"])]
        parts += ["%+.1f%% your %s" % (mine, own)] if abs(mine) >= 0.05 else []
        parts += ["active %+.1f s" % active] if abs(active) >= 0.05 else []
        parts += ["cooldown %+.1f s" % cooldown] if abs(cooldown) >= 0.05 else []
        full = "" if back or fits(row) else " | NO ROOM: needs more of its attribute"
        return "  %s [%s]%s: %s%s%s" % (row["name"], COLOURS.get(row["colour"], "?"), " {lineage}" if row["lineage"] else "", ", ".join(parts),
                                        " | partly NOT CALCULATED by PoB" if row["hidden"] else "", full)

    def fits(row):
        used, room = found["room"].get(row["colour"], (0, 1))
        return used < room

    def changes(row):
        return abs(percent(row["damage"], now["damage"])) + abs(percent(row["own"], now["own"])) >= 0.05
    lines = ["%s holds %s" % (skill, ", ".join("%s%s" % (n, "" if kind == "support" else " (skill)") for n, kind, _ in found["gems"])),
             "Damage of %s inside it: %.0f DPS while it is active%s" % (found["inner"], now["damage"],
                                                                      ": %.1f s, cooldown %.1f s" % (now["active"], now["cooldown"]) if now["active"] else "")]
    if now["own"]:
        lines.append("Your own %s: %.0f DPS%s" % (own, now["own"], ", of which %.0f because of %s (a debuff or buff it gives; assumed always on)" % (
            now["own"] - found["alone"], found["inner"]) if found["alone"] and now["own"] - found["alone"] > 1 else ""))
    lines.append("Supports in it now, what each one gives:")
    lines += [show(r, True) for r in found["rows"] if r["kind"] == "without"] or ["  none"]
    more = [r for r in found["rows"] if r["kind"] == "add" and not any(r["name"].startswith(name) for name in left_out)]
    total = lambda r: percent(r["damage"], now["damage"]) * now["damage"] + percent(r["own"], now["own"]) * now["own"]
    good = sorted((r for r in more if changes(r) and total(r) > 0), key=lambda r: (not fits(r), -total(r), r["name"]))
    lines.append("For a free socket:")
    for row in good[:most]:
        lines += [show(row), "      " + row["text"]]
    timing = [r for r in more if not changes(r) and (r["active"] > now["active"] + 0.05 or r["cooldown"] < now["cooldown"] - 0.05)]
    lines += ["Longer or more often active:"] + [show(r) for r in timing] if timing else []
    quiet = sorted(r["name"] for r in more if r["hidden"] and not changes(r))
    lines += ["Not calculated by PoB; read their text before calling them useless: " + ", ".join(quiet)] if quiet else []
    return "\n".join(lines + ["The two damage numbers do not add up to one: they are different skills. Excluded: %s." % (exclude or "nothing")])


def value(engine, xml, arguments):
    asked = {key: arguments[key] for key in KEYS if arguments.get(key) not in (None, "")}
    asked.setdefault("exclude", CONDITIONAL)
    asked["skill"] = holder(xml, arguments["skill"])
    text = engine.run("supports.lua", xml, asked)
    if text.split("\n")[-1].strip() != "META":
        return text + ("\nDisabled for the comparison: %s. Excluded: %s. Extra projectiles or Lightning Rods are counted as one, so judge "
                       "Multishot yourself. Support capacity is shared by all skills: two results cannot both use the last free slot of a "
                       "colour." % (asked.get("off", "nothing"), asked["exclude"]))
    own = next((s for s in config.SKILLS if s != asked["skill"]), "")
    found = meta(engine, xml, asked["skill"], dict({"boss": "Pinnacle"}, own=own, **{k: v for k, v in asked.items() if k not in ("skill", "sockets", "top", "exclude")}))
    return meta_report(asked["skill"], own, found, asked["exclude"])


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("skill")
    parser.add_argument("--sockets", type=int)
    parser.add_argument("--lineage", action="store_true", help="also try lineage supports")
    parser.add_argument("--conditions", default="", help="PoB config flags, comma separated")
    parser.add_argument("--build", default=config.BUILD)
    args = parser.parse_args()
    cli.run(lambda: value(Engine(), builds.load(args.build), {"skill": args.skill, "sockets": args.sockets, "lineage": "1" if args.lineage else None,
                                                             "conditions": args.conditions, "off": config.DISABLED}))


if __name__ == "__main__":
    main()
