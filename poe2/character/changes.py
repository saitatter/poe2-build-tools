"""Any changes of the build measured together: items, runes, passives, instilled notable, supports, skills, levels, quality.

Usage: python -m poe2.character.changes CHANGE... [--conditions FLAG,FLAG] [--sometimes FLAG] [--uptime 0.3] [--build NAME] [--save]
CHANGE is one of
  "item: Dusk Joy @ Ring 2"  a listing found by find_upgrades, as for check_set; or "item: " and the text of an item
  "rune: Greater Storm Rune @ Weapon 1 2"      slot, then the number of the socket (1 without it)
  "take: Acceleration"    "refund: Flow State"      the passives on the way are taken too, those behind it are lost
  "instill: Stormkeeper"
  "supports: Lightning Arrow = Rapid Attacks II, Fork"      all supports of the skill
  "skill: Herald of Ice"   "off: Attrition"   "on: Attrition"
  "gem level: Lightning Arrow = 21"    "gem quality: Lightning Arrow"
  "quality: Helmet"        "catalyst: Esh's @ Ring 1"
Items are put on first, then runes, then passives are refunded and taken; the rest follows as given. --save writes the result as the
working copy, which every tool takes as build "working". The saved build is not changed.
"""
import argparse, os, re

from poe2.character import instills
from poe2.character.wear import augment
from poe2.core import builds, cli, config
from poe2.core.measure import (UPTIME, HIT, boss, cautions, change, combined, gains, legend, percent, states, text_file)
from poe2.core.pob_engine import Engine, PobError
from poe2.trade.check_set import ROWS, faults, parse
from poe2.trade.listings import pob_text
from poe2.trade.market import Market, MarketError

ORDER = ("item", "rune", "refund", "take")
SIMPLE = {"instill": "instill", "refund": "refund", "take": "take", "off": "off", "on": "on", "gem quality": "quality", "quality": "gear quality"}
KINDS = ORDER + ("instill", "supports", "skill", "off", "on", "gem level", "gem quality", "quality", "catalyst")


def read(text, folder=None):
    """{"kind", "name", "step": what steps.lua gets, "entry": the listing or None} of one change."""
    kind, colon, rest = text.strip().partition(":")
    kind, rest = kind.strip().lower(), rest.strip()
    if not colon or kind not in KINDS or not rest:
        raise ValueError("not a change: %s. Write one of %s, then a colon and what it is about" % (text.strip()[:60], ", ".join(KINDS)))
    row = {"kind": kind, "name": rest, "entry": None}
    if kind == "item":
        placed = re.match(r"(.*\n.*?)\s*@\s*([A-Z][\w ]+)$", rest, re.S)  # the text of an item, with its slot at the end
        label, slot, body, entry = parse(placed.group(1) if placed else rest, folder)
        slot = placed.group(2) if placed else slot
        if entry and body == pob_text(entry["item"]):  # no rune was added by hand: the sockets stay open for "rune:"
            body = pob_text(entry["item"], named=True)
        return dict(row, name=label, entry=entry, step=("item", slot, body))
    if kind == "rune":
        slot, number, name = augment(rest).split("\t")
        return dict(row, name=name, step=("augment", slot, "%s %s" % (number, name)))
    if kind == "catalyst":
        name, _, slot = (part.strip() for part in rest.partition("@"))
        return dict(row, step=("catalyst", slot, name))
    if kind in ("supports", "gem level"):
        gem, equals, value = (part.strip() for part in rest.partition("="))
        if not equals or not value or kind == "gem level" and not value.isdigit():
            raise ValueError("write it as: " + ("supports: Lightning Arrow = Rapid Attacks II, Fork" if kind == "supports" else "gem level: Lightning Arrow = 21"))
        return dict(row, step=("supports" if kind == "supports" else "level", gem, value))
    if kind == "skill":
        found = re.match(r"(.*?)(?:\s+(\d+))?$", rest)
        return dict(row, step=("skill", found.group(1), found.group(2) or ""))
    return dict(row, step=(SIMPLE[kind], rest, ""))


def in_order(rows):
    return sorted(rows, key=lambda r: ORDER.index(r["kind"]) if r["kind"] in ORDER else len(ORDER))


def split(text):
    """([numbers after each step], {step: [(kind, words)]}) of the answer of together.lua"""
    lines, notes = [], {}
    for line in text.splitlines():
        parts = line.split("\t")
        if parts[0] == "note":
            notes.setdefault(int(parts[1]), []).append((parts[2], parts[3]))
        else:
            lines.append(parts)
    return lines, notes


def measure(engine, xml, rows, conditions="", sometimes=""):
    """([numbers after each step], [state][step] -> damage per skill, EHP after a hit per step, notes)"""
    with text_file(["\t".join(r["step"]) for r in rows]) as path:
        run = lambda skill, state: split(engine.run("together.lua", xml, boss(skill, steps=path, conditions=state)))
        found = [[run(skill, state) for skill in config.SKILLS] for state in states(conditions, sometimes)]
        hit, _ = run(config.SKILLS[0], ",".join(c for c in (conditions, HIT) if c))
    steps = range(len(rows) + 1)
    numbers = [combined([lines[n] for lines, _ in found[0]], 1) for n in steps]
    damage = [[[float(lines[n][1]) for lines, _ in state] for n in steps] for state in found]
    return numbers, damage, [combined([line], 1) for line in hit], found[0][0][1]


def price(row, notes, known, market):
    """Exalted, or None when it is not known here."""
    if row["kind"] in ("take", "refund", "off", "on"):
        return 0
    if row["entry"]:
        cost = row["entry"]["listing"].get("price")
        rate = cost and market.rate(cost["currency"])
        return cost["amount"] * rate if rate else None
    if row["kind"] == "rune":
        return known.get(row["name"].lower())
    if row["kind"] == "instill":
        recipe = next((words for kind, words in notes if kind == "recipe"), "")
        return instills.cost(recipe.split("+"), known) if recipe else None
    return None


def report(rows, found, known, market, asked):
    numbers, damage, hit, notes = found
    tough = [min(gains(numbers[n], numbers[0])[1], gains(hit[n], hit[0])[1]) for n in range(len(numbers))]
    total = [change([state[n] for state in damage], [state[0] for state in damage]) for n in range(len(numbers))]
    lines, spent, unknown, points = ["One after another (total change after each step):"], 0, [], 0
    for n, row in enumerate(rows, 1):
        said = notes.get(n, [])
        cost = price(row, said, known, market)
        spent += cost or 0
        unknown += [row["name"]] if cost is None else []
        points += sum(int(words) for kind, words in said if kind == "points")
        own = (total[n][0] - total[n - 1][0], tough[n] - tough[n - 1])
        lines.append("  %s: %s | damage %s, EHP %+.1f%% | this step %+.1f and %+.1f%s" % (
            row["kind"], row["name"], percent(total[n]), tough[n], *own, " | ~%.0f ex" % cost if cost else ""))
        lines += ["      " + words for kind, words in said if kind == "says"]
        if row["kind"] == "on" and row["name"] in config.DISABLED.split(","):
            lines.append("      CAREFUL: it is among the disabled skills of config.json because it does not work all the time; this counts it as if it did")
        if own[0] <= -1 and own[1] <= 1 and row["kind"] not in ("off", "refund"):
            lines.append("      CAREFUL: this one makes the rest worse")
    new, old = numbers[-1], numbers[0]
    lines.append("All of it: ~%.0f ex%s%s" % (spent, ", without a price: " + ", ".join(unknown) if unknown else "",
                                              "; %+d passive points" % points if points else ""))
    lines += ["  %-16s %+.1f%%" % (skill, (new["dps"][n] / old["dps"][n] - 1) * 100 if old["dps"][n] else 0) for n, skill in enumerate(config.SKILLS)]
    lines += ["  %-16s %.0f -> %.0f" % (label, old[key], new[key]) for label, key in ROWS if abs(new[key] - old[key]) >= 1]
    broken = faults(new, old) + (["%d more passive points than now" % points] if points > 0 else [])
    lines.append("PROBLEMS: " + ", ".join(broken) if broken else "Resistances, attributes, spirit, speed, charm slots and jewel limits are all fine.")
    lines += ["CAREFUL: " + text for text in cautions(new, old)]
    return "\n".join(lines + [legend(*asked)])


def value(engine, xml, market, texts, conditions="", sometimes="", uptime=UPTIME, save=False, folder=None):
    rows = in_order([read(text, folder) for text in texts])
    if not rows:
        raise ValueError("no changes given")
    try:
        found = measure(engine, xml, rows, conditions, sometimes)
    except PobError as error:  # a name that is wrong: without the place in the Lua file
        raise ValueError(re.sub(r"^.*?\.lua:\d+: ", "", str(error))) from error
    try:
        known, problem = market.ninja(), ""
    except MarketError as error:
        known, problem = {}, "\nNo prices: %s" % error
    text = report(rows, found, known, market, (conditions, sometimes, uptime)) + problem
    if save:
        os.makedirs(os.path.dirname(builds.WORKING), exist_ok=True)
        with text_file(["\t".join(r["step"]) for r in rows]) as path:
            engine.run("apply.lua", xml, {"steps": path, "out": builds.WORKING.replace("\\", "/")})
        text += "\nSaved as the working copy: pass build=\"working\" to the other tools. The saved build is unchanged."
    return text


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("changes", nargs="+", metavar="CHANGE")
    parser.add_argument("--build", default=config.BUILD)
    parser.add_argument("--conditions", default="", help="PoB config flags that are always on, comma separated")
    parser.add_argument("--sometimes", default="", help="PoB config flags that hold part of the time")
    parser.add_argument("--uptime", type=float, default=UPTIME, help="how much of the time, 0-1")
    parser.add_argument("--save", action="store_true", help="keep the result as the working copy")
    args = parser.parse_args()
    cli.run(lambda: value(Engine(), builds.load(args.build), Market(), args.changes, args.conditions, args.sometimes, args.uptime, args.save))


if __name__ == "__main__":
    main()
