"""What one bone or one trip to the Reforging Bench would do to every Rare item worn now: the chance that it gets better or worse.

Usage: python -m poe2.crafting.worn [--build NAME] [--slots Boots,Ring 1]
The rest of what worn items can take (quality, catalysts, runeforging, runes) is in character/polish.py and character/augments.py.
"""
import argparse, itertools, re

from poe2.core import builds, cli, config
from poe2.core.pob_engine import Engine
from poe2.crafting import craft_plan, crafting
from poe2.trade.market import Market, MarketError

RUNS = 1500
BETTER, WORSE = 1.5, -0.5  # score against the item as it is
POINT = 60  # exalted that one point of score is worth, as in what_next
MARKS = 3


def texts(engine, xml):
    """{slot: item text} of the worn Rare items."""
    return dict(re.findall(r"=====(.+?)\n(.*?)(?=\n=====|\Z)", engine.run("worn.lua", xml, {}), re.S))


def outcome(tools, act, runs=RUNS):
    """(chance of better, chance of worse, average change) of one step on the item, None when it cannot be used."""
    start = tools.item["mods"]
    now, changes = tools.worth(start), []
    for _ in range(runs):
        after = act(start)
        if after is None:
            return None
        score = tools.worth(after)
        changes.append(None if score == craft_plan.LOST else score - now)
    kept = [c for c in changes if c is not None]
    return (sum(c >= BETTER for c in kept) / runs, 1 - sum(c >= WORSE for c in kept) / runs, sum(kept) / len(kept) if kept else craft_plan.LOST)


def steps(tools):
    """[(way, what it takes, act, marked modifiers)]: every bone with its omens, every reforging material with one to three marks."""
    item, start = tools.item, tools.item["mods"]
    kind = craft_plan.BONES.get(item["class"], "Jawbone")
    lords = [None] + (list(craft_plan.LORDS) if kind in ("Jawbone", "Collarbone") else [])
    for (side, omen), lord in itertools.product([(None, None)] + list(craft_plan.SIDES.items()), lords):
        names = ["Preserved " + kind] + (["Omen of %s Necromancy" % omen] if omen else []) + ([craft_plan.LORDS[lord]] if lord else [])
        yield "desecrate", names, tools.desecrate(0, side, lord), ()
    order = sorted(start, key=lambda m: -tools.worth([o for o in start if o is not m]))
    for (_, minimum), metal in zip(craft_plan.GRADES, craft_plan.METALS.get(kind, ())):
        if minimum or item["level"] <= 64:
            for marks in range(1, MARKS + 1):
                yield "reforge", [metal] * marks, tools.reforge(minimum, marks), order[:marks]


def judge(slot, tools, known):
    """[row]: the best use of a bone and of the bench on this item, by the average change after the price."""
    found = {}
    start = tools.item["mods"]
    now = tools.worth(start)
    for way, names, act, marked in steps(tools):
        result = outcome(tools, act, RUNS // 5)
        if result is None:
            continue
        prices = [known.get(n.lower()) for n in names]
        price = None if None in prices else sum(prices)
        value = result[2] - result[1] - (price or 0) / POINT
        if way not in found or value > found[way][0]:
            found[way] = value, names, act, marked, price
    rows = []
    for way, (_, names, act, marked, price) in found.items():
        better, worse, mean = outcome(tools, act)
        blind = [" / ".join(m.lines) for m in marked if abs(tools.worth([o for o in start if o is not m]) - now) < 0.05]
        rows.append({"kind": "craft", "slot": slot, "way": way, "takes": ("%d x " % len(names) if way == "reforge" else "") + " + ".join(dict.fromkeys(names)),
                     "price": price, "better": better, "worse": worse, "mean": mean, "marked": [" / ".join(m.lines) for m in marked], "blind": blind})
    return rows


def rank(engine, xml, market, known, slots=None, share=(0, 1)):
    """(rows, notes) for the worn Rare items. share: (number, of how many) takes only that part of the items."""
    rows, notes = [], []
    for number, (slot, text) in enumerate(texts(engine, xml).items()):
        if slots and slot not in slots or number % share[1] != share[0]:
            continue
        if text.rstrip().endswith("Corrupted"):
            notes.append("%s: corrupted, nothing can be changed" % slot)
            continue
        try:
            item = crafting.study(engine, xml, market, text, slot, "", "")
        except (ValueError, StopIteration) as error:
            notes.append("%s: not judged (%s)" % (slot, error or "PoB cannot read it"))
            continue
        tools = craft_plan.Steps(item, crafting.Judge(item["worn"], item["start"], 0, item["shield"]), crafting.Bench(item["pool"], item["limit"]), known)
        done = [w for w, there in (("desecrated already", any(m.made == "desecrated" for m in item["mods"])),
                                   ("has a fractured modifier, so no reforging", any(m.fractured for m in item["mods"]))) if there]
        notes += ["%s: %s" % (slot, ", ".join(done))] if done else []
        rows += judge(slot, tools, known)
    return rows, notes


def worthwhile(row):
    """More likely to help than to harm, or nearly without risk."""
    return row["mean"] > 0 and (row["better"] >= 0.1 and row["better"] > row["worse"] or row["better"] >= 0.03 and row["worse"] < 0.02)


def lines(rows, notes=()):
    """The part of the report about these rows: what is worth a try first, then the rest in short."""
    price = lambda r: "price unknown" if r["price"] is None else "~%.0f ex" % r["price"]
    good = sorted((r for r in rows if worthwhile(r)), key=lambda r: -(r["mean"] - r["worse"] - (r["price"] or 0) / POINT))
    found = ["Bones and reforging on the worn items (one try each; better = score +%g or more, worse = %g or something needed lost):" % (BETTER, WORSE)]
    for r in good:
        found.append("  %s, %s | better %.0f%%, worse %.0f%%, average %+.1f | %s | %s%s" % (
            r["slot"], r["way"], r["better"] * 100, r["worse"] * 100, r["mean"], price(r), r["takes"],
            " | mark: " + "; ".join(r["marked"]) if r["marked"] else ""))
        if r["blind"]:
            found.append("      PoB counts nothing for %s: leave it alone if you need it" % "; ".join(r["blind"]))
    found += ["  nothing is worth a try"] if not good else []
    bad = ["%s %s (better %.0f%%, worse %.0f%%)" % (r["slot"], r["way"], r["better"] * 100, r["worse"] * 100) for r in rows if not worthwhile(r)]
    found += ["  Not worth it: " + ", ".join(bad)] if bad else []
    found += ["  " + note for note in notes]
    if any(r["way"] == "reforge" for r in good):
        found.append("  An item can be reforged once, so mark everything first. Read the material's tooltip for its highest item level.")
    return found + ["  Chances use community spawn weights; treat them as rough."]


def value(engine, xml, market, slots=None):
    try:
        known, note = market.ninja(), []
    except MarketError as error:
        known, note = {}, ["No prices: %s" % error]
    return "\n".join(lines(*rank(engine, xml, market, known, slots)) + note)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--build", default=config.BUILD)
    parser.add_argument("--slots", help="comma separated, default all")
    args = parser.parse_args()
    cli.run(lambda: value(Engine(), builds.load(args.build), Market(), args.slots and args.slots.split(",")))


if __name__ == "__main__":
    main()
