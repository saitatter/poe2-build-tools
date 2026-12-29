"""Is a second weapon set worth it? Passives that only count with one weapon set, and a different weapon per skill.

Usage: python -m poe2.character.weapon_sets [--near 5] [--budget 300] [--conditions FLAG,FLAG] [--build NAME]

A passive point spent for one weapon set gives a point for the other set, up to a limit (24 from the campaign). So one skill can keep the
tree as it is while the other, used with set 2, has some passives swapped for ones that suit it better. The game switches by itself when a
skill is tied to a set. Set 2 needs its own weapon (and quiver or off hand); the same goes for a weapon that only one skill likes.
"""
import argparse

from poe2.core import builds, cli, config, store
from poe2.core.measure import gains, legend, measure, problems
from poe2.core.pob_engine import Engine
from poe2.character.passives import Tree, best_swaps
from poe2.trade.find_upgrades import item_link, saved_file
from poe2.trade.kinds import KINDS
from poe2.trade.listings import pob_text
from poe2.trade.market import Market

POINTS = 24  # weapon set points of the campaign


def shared(engine, xml, near, conditions):
    """{passive: score} of the swaps that are good for all skills together: they belong on the normal tree."""
    tree = Tree(engine, xml, near, conditions)
    return {new["name"]: tree.score(row) for new, _, _, row in best_swaps(tree)}


def specialise(tree, common, most=POINTS):
    """Swaps better for one skill than for all of them (common: shared()), added up while they help together: [(taken, refunded, points used so far, measured row)]."""
    chosen, taken, gone, steps, last = [], frozenset(), frozenset(), [], 0.0
    options = [o for o in best_swaps(tree) if tree.score(o[3]) >= common.get(o[0]["name"], 0) + 1]
    while options:
        fits = [o for o in options if not o[0]["ids"] & taken and not o[2] & gone and not o[2] & taken and o[0]["neighbours"] - gone - o[2]
                and max(len(taken | o[0]["ids"]), len(gone | o[2])) <= most]
        if not fits:
            break
        rows = tree.together([(taken | o[0]["ids"], gone | o[2]) for o in fits[:12]])
        good = [(tree.score(row), n) for n, row in enumerate(rows) if tree.allowed(row)]
        if not good or max(good)[0] < last + 0.5:
            break
        last, at = max(good)
        new, removed, ids, _ = fits[at]
        taken, gone = taken | new["ids"], gone | ids
        steps.append((new["name"], [r["name"] for r in removed], max(len(taken), len(gone)), rows[at]))
        chosen.append(new["name"])
        options = [o for o in options if o[0]["name"] not in chosen]
    return steps


def weapons(engine, xml, market, budget):
    """Saved listings for either hand that beat the worn weapon for one skill: {skill: [(damage %, price, entry, slot)]}, best first."""
    best = {skill: [] for skill in config.SKILLS}
    for name, kind in KINDS.items():
        if not kind.slots.startswith("Weapon") or not store.exists(saved_file(name)):
            continue
        priced = []
        for entry in (market._load(saved_file(name)).get("listings") or {}).values():
            price = entry["listing"].get("price")
            rate = price and market._rate(price["currency"])
            if rate and price["amount"] * rate <= budget:
                priced.append((price["amount"] * rate, entry))
        if not priced:
            continue
        results, _ = measure(engine, xml, [pob_text(entry["item"]) for _, entry in priced], kind.slots)
        for (index, slot), new in results.items():
            if index:
                dps, _, _ = gains(new, results[0, slot])
                broken = [p for p in problems(new, results[0, slot]) if "attribute" in p]
                for skill, change in zip(config.SKILLS, dps):
                    if change >= 3 and not broken:
                        best[skill].append((change,) + priced[index - 1] + (slot,))
    return {skill: sorted(rows, key=lambda r: -r[0])[:3] for skill, rows in best.items()}


def value(engine, xml, market, near=5, budget=300, conditions=""):
    lines = ["Passives for one weapon set: what each skill gains if it alone uses set 2 (the other keeps the tree as it is):"]
    common = shared(engine, xml, near, conditions)
    for skill in config.SKILLS:
        tree = Tree(engine, xml, near, conditions, skills=[skill])
        steps = specialise(tree, common)
        if not steps:
            lines.append("  %s: nothing nearby that suits it more than the other skills" % skill)
            continue
        end = steps[-1][3]
        lines.append("  %s: damage %+.1f%%, EHP %+.1f%% with %d weapon set points (of %d):" % (skill, end["damage"][0], end["ehp"], steps[-1][2], POINTS))
        lines += ["    %2d points: take %s for %s -> damage %+.1f%%, EHP %+.1f%%" % (
            points, name, " and ".join(removed), row["damage"][0], row["ehp"]) for name, removed, points, row in steps]
    if common:
        lines.append("%d swaps are as good for all skills: make them on the normal tree (passive_swaps)" % len(common))
    lines.append("Weapons and off hands of the last searches (up to %g ex) that are better for one skill:" % budget)
    found = weapons(engine, xml, market, budget)
    for skill, rows in found.items():
        lines += ["  %s: damage %+.1f%% | ~%.0f ex | %s, %s in %s\n      %s" % (
            skill, change, price, entry["item"].get("name") or "-", entry["item"]["typeLine"], slot.replace("Weapon", "set 2, hand"), item_link(market, entry))
            for change, price, entry, slot in rows]
    if not any(found.values()):
        lines.append("  none")
    return "\n".join(lines + [
        "Set 2 is empty until it has a weapon the skill can use, plus a quiver or off hand; without one as strong as the worn one, these gains are lost "
        "again. Damage is per use of that skill only. Points set to one weapon set count only while it is in use, EHP included.",
        "Before refunding, read what a passive does: PoB gives nothing for pierce, ailment chance and many conditional effects.",
        legend(conditions, "", 0)])


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--near", type=int, default=5, help="most points on the way to a passive")
    parser.add_argument("--budget", type=float, default=300, help="most exalted for a weapon")
    parser.add_argument("--conditions", default="", help="PoB config flags, comma separated")
    parser.add_argument("--build", default=config.BUILD)
    args = parser.parse_args()
    cli.run(lambda: value(Engine(), builds.load(args.build), Market(), args.near, args.budget, args.conditions))


if __name__ == "__main__":
    main()
