"""What passives are worth in PoB, which swaps gain damage, and campaign rewards the build does not have.

Usage: python -m poe2.character.passives [--build NAME] [--guide-build NAME] [--loadout TITLE] [--conditions FLAG,FLAG] [--skill NAME]
       python -m poe2.character.passives --swaps [--points N] [--near N] [--conditions FLAG,FLAG] [--sometimes FLAG] [--uptime 0.3]
       python -m poe2.character.passives --campaign [--build NAME]
"""
import argparse, re
import xml.etree.ElementTree as ET

from poe2.core import builds, cli, config
from poe2.core.measure import UPTIME, after_hit, average, boss, change, lasting, legend, percent, tables, text_file, unless_hit
from poe2.core.pob_engine import Engine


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
                              "e.g. conditionEnemyShocked. passive_swaps also looks outside the guide." % config.EHP_WEIGHT])


def value(engine, xml, guide_xml=None, loadout=None, conditions="", skill=None):
    title, nodes = guide_nodes(guide_xml, loadout) if guide_xml else (None, "")
    lines = [line.split("\t") for line in engine.run("nodes.lua", xml, boss(
        skill or config.SKILLS[0], guide=nodes, conditions=conditions)).splitlines()]
    damage, pool = map(float, lines[0][1:3])
    rows = [(kind, len(ids.split(",")), (float(dps) / damage - 1) * 100 if damage else 0.0, (float(ehp) / pool - 1) * 100,
             int(short), name) for kind, name, dps, ehp, short, _, ids, _, _ in lines[1:]]
    return ("Guide loadout: %s\n" % title if title else "") + table(rows)


class Tree:
    """The passives of a build, measured for every skill and state."""

    def __init__(self, engine, xml, near, conditions="", sometimes="", uptime=UPTIME, skills=None):
        self.engine, self.xml, self.uptime = engine, xml, uptime
        self.asked = {"conditions": conditions, "sometimes": sometimes, "skills": skills}
        found = tables(engine, xml, "nodes.lua", near=near, **self.asked)
        base = found[0][0][0]
        self.short, self.spirit, self.used, self.level = map(int, base[3:7])
        self.have, self.near = [], []
        hit = {(line[0], line[1]): line for line in after_hit(engine, xml, "nodes.lua", conditions, skills, near=near)}
        hit_base = next(line for key, line in hit.items() if key[0] not in ("have", "near"))
        keyed = [[{(line[0], line[1]): line for line in lines[1:]} for lines in state] for state in found]
        for key, line in keyed[0][0].items():
            damage = change([[float(s[key][2]) for s in state] for state in keyed],
                            [[float(lines[0][1]) for lines in state] for state in found])
            ids = lambda text: frozenset(i for i in text.split(",") if i)
            node = {"name": key[1], "damage": damage,
                    **lasting((float(line[3]) / float(base[2]) - 1) * 100, (float(hit[key][3]) / float(hit_base[2]) - 1) * 100),
                    "ids": ids(line[6]), "neighbours": ids(line[7]), "effect": line[8],
                    "short": int(line[4]), "spirit": int(line[5])}
            (self.have if key[0] == "have" else self.near).append(node)

    def score(self, row):
        return average(row["damage"], self.uptime) + config.EHP_WEIGHT * row["ehp"]

    def allowed(self, row):
        return row["short"] <= self.short and row["spirit"] >= min(0, self.spirit)

    def together(self, changes):
        """Measure [(ids added, ids removed)], each as a whole."""
        with text_file(["%s|%s" % (",".join(sorted(add)), ",".join(sorted(remove))) for add, remove in changes]) as path:
            found = tables(self.engine, self.xml, "combos.lua", items=path, **self.asked)
            hit = after_hit(self.engine, self.xml, "combos.lua", self.asked["conditions"], self.asked["skills"], items=path)
        base, first = [[float(lines[0][1]) for lines in state] for state in found], found[0][0]
        return [{"damage": change([[float(lines[n][1]) for lines in state] for state in found], base),
                 **lasting(*((float(lines[n][2]) / float(lines[0][2]) - 1) * 100 for lines in (first, hit))), "short": int(first[n][3]), "spirit": int(first[n][4])}
                for n in range(1, len(changes) + 1)]


def pairs(tree, most=90):
    """[(passive to take, branches to refund)] that fit, best estimate first. A path must still start at an allocated node."""
    found = []
    refunds = sorted((h for h in tree.have if tree.score(h) > -12), key=lambda h: -tree.score(h))
    for new in tree.near:
        options = []
        for one in refunds:
            options.append(([one], one["ids"]))
            options += [([one, two], one["ids"] | two["ids"]) for two in refunds
                        if len(one["ids"]) < len(new["ids"]) and not one["ids"] & two["ids"] and one["name"] < two["name"]]
        for removed, ids in options:
            if len(ids) >= len(new["ids"]) and new["neighbours"] - ids:
                estimate = tree.score(new) + sum(map(tree.score, removed))
                if estimate > 0.5:
                    found.append((estimate, new, removed, ids))
    found.sort(key=lambda f: (-f[0], f[1]["name"], len(f[3])))
    kept, seen = [], {}
    for estimate, new, removed, ids in found:
        # a few ways to pay for each passive; those that cost spirit or attributes must not crowd out the ones that fit
        way = new["name"], all(map(tree.allowed, removed))
        if seen.get(way, 0) < 3:
            seen[way] = seen.get(way, 0) + 1
            kept.append((new, removed, ids))
    return kept[:most]


def plan(tree, points):
    """Spend points one passive at a time, always measuring everything chosen so far together."""
    chosen, taken, last, steps = [], frozenset(), 0.0, []
    while len(taken) < points:
        options = [n for n in tree.near if n["name"] not in chosen and n["ids"] - taken and len(n["ids"] | taken) <= points]
        options = sorted(options, key=lambda n: -tree.score(n) / len(n["ids"] - taken))[:15]
        if not options:
            break
        rows = tree.together([(n["ids"] | taken, ()) for n in options])
        ranked = [((tree.score(row) - last) / len(node["ids"] - taken), n) for n, (node, row) in enumerate(zip(options, rows))
                  if tree.allowed(row)]
        if not ranked or max(ranked)[0] <= 0:
            break
        node, row = options[max(ranked)[1]], rows[max(ranked)[1]]
        steps.append((node, len(node["ids"] - taken), row))
        chosen.append(node["name"])
        taken, last = taken | node["ids"], tree.score(row)
    return steps


def best_swaps(tree):
    """[(passive to take, branches to refund, their ids, measured row)], best first, one per passive."""
    tried, best, named = pairs(tree), [], set()
    rows = tree.together([(new["ids"], ids) for new, _, ids in tried]) if tried else []
    for (new, removed, ids), row in sorted(zip(tried, rows), key=lambda r: -tree.score(r[1])):
        if tree.allowed(row) and tree.score(row) > 0.5 and new["name"] not in named:
            named.add(new["name"])
            best.append((new, removed, ids, row))
    return best


NEEDS = {  # words of an effect -> the flag without which PoB counts nothing for it
    r"affected by (Elemental )?Ailments|against Shocked": "conditionEnemyShocked",
    r"Critical Hit (in the past|Recently)": "conditionCritRecently",
}


def not_counted(effect, conditions):
    """A warning for a refund that looks free only because its condition is off."""
    missing = [flag for words, flag in NEEDS.items() if re.search(words, effect or "") and flag not in conditions]
    return " [NOT COUNTED while off, run again with conditions=%s]" % ",".join(missing) if missing else ""


def swaps(engine, xml, points=0, near=5, conditions="", sometimes="", uptime=UPTIME):
    tree = Tree(engine, xml, near, conditions, sometimes, uptime)
    lines = ["Level %d, %d passive points used. Notables up to %d points away." % (tree.level, tree.used, near)]
    good = sorted((n for n in tree.near if tree.score(n) > 0.2), key=lambda n: -tree.score(n) / len(n["ids"]))
    lines.append("Best passives for the next points, each measured alone:")
    lines += ["  %5.2f per point | %d points | damage %s, EHP %+.1f%% | %s | %s" % (
        tree.score(n) / len(n["ids"]), len(n["ids"]), percent(n["damage"]), n["ehp"], n["name"] + unless_hit(n), n["effect"]) for n in good[:15]]
    if points:
        lines.append("Plan for %d points, measured together:" % points)
        used = 0
        for node, cost, row in plan(tree, points):
            used += cost
            lines.append("  %d points (%d in total): %s -> damage %s, EHP %+.1f%%" % (
                cost, used, node["name"], percent(row["damage"]), row["ehp"]))
    best = ["  damage %s, EHP %+.1f%% | take %s (%d points) | refund %s (%d points)" % (
        percent(row["damage"]), row["ehp"], new["name"], len(new["ids"]), " and ".join(r["name"] for r in removed), len(ids)) + unless_hit(row) + "".join(
            "\n      lost: " + r["effect"] + not_counted(r["effect"], conditions + "," + sometimes) for r in removed if r["effect"]) for new, removed, ids, row in best_swaps(tree)]
    lines.append("Swaps without new points, each measured as a whole:")
    lines += best[:10] or ["  none gains anything"]
    lines += ["Before refunding, read what the passive does: PoB gives nothing for pierce, ailment chance and many conditional "
              "effects, so a branch that looks free may not be. Refunding costs gold.", legend(conditions, sometimes, uptime)]
    return "\n".join(lines)


def campaign(engine, xml):
    rows = [line.split("\t") for line in engine.run("campaign.lua", xml).splitlines()]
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
    parser.add_argument("--swaps", action="store_true", help="search the whole tree nearby and test swaps")
    parser.add_argument("--points", type=int, default=0, help="plan this many new points")
    parser.add_argument("--near", type=int, default=5, help="most points on the way to a passive")
    parser.add_argument("--sometimes", default="", help="PoB config flags that hold part of the time")
    parser.add_argument("--uptime", type=float, default=UPTIME, help="how much of the time, 0-1")
    args = parser.parse_args()

    def answer():
        xml = builds.load(args.build)
        if args.campaign:
            return campaign(Engine(), xml)
        if args.swaps:
            return swaps(Engine(), xml, args.points, args.near, args.conditions, args.sometimes, args.uptime)
        return value(Engine(), xml, builds.load(args.guide_build), args.loadout, args.conditions, args.skill)
    cli.run(answer)


if __name__ == "__main__":
    main()
