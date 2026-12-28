"""Equip several items together in PoB and report the total change. find_upgrades measures each listing alone, and two
good items can break a resistance or an attribute requirement when both are worn.

Usage: python -m poe2.trade.check_set ITEM ITEM... [--build NAME]
ITEM: the name of a listing found by find_upgrades (data/upgrades_*.json) or a text file with item text, then optionally
"+ Greater Storm Rune" for its empty sockets and "@ Ring 2" for the slot. Example: "Dusk Joy" "Rapture Glisten @ Jewel 36634"
"""
import argparse, glob, json, os, re

from poe2.core import config
from poe2.core import builds, cli
from poe2.trade.find_upgrades import RUNES, with_rune
from poe2.trade.listings import pob_text
from poe2.trade.market import Market, ROOT
from poe2.core.measure import CAP, boss, cautions, gains, numbers, problems, text_file
from poe2.core.pob_engine import Engine

ROWS = [("Life", "life"), ("Energy shield", "es"), ("Mana", "mana"), ("Fire res", "fire"), ("Cold res", "cold"),
        ("Lightning res", "lightning"), ("Chaos res", "chaos"), ("Free spirit", "spirit"), ("Str", "str"),
        ("Dex", "dex"), ("Int", "int"), ("Move speed %", "move"), ("Charm slots", "charmslots"),
        ("Mana cost/s", "manacost"), ("Mana regen/s", "manaregen"), ("Physical hit", "physhit"), ("Chaos hit", "chaoshit"), ("Elemental hit", "elementhit")]


def saved(name, folder=None):
    """The saved listing with this item name."""
    found = {}
    for path in glob.glob(os.path.join(folder or os.path.join(ROOT, "data"), "upgrades_*.json")):
        with open(path, encoding="utf-8") as f:
            listings = json.load(f).get("listings")
        for entry in (listings or {}).values():
            if (entry["item"].get("name") or "").lower() == name.lower():
                found[entry["id"]] = entry
    if not found:
        raise ValueError("no saved listing is called %s: run find_upgrades first, or pass the item text" % name)
    if len(found) > 1:
        raise ValueError("%d saved listings are called %s: pass the item text" % (len(found), name))
    return next(iter(found.values()))


def parse(text, folder=None):
    """(label, slot or "", PoB text, listing or None) of one item given as a name, file or item text."""
    text = text.strip()
    if "\n" in text:  # item text, optionally after a line "slot: Ring 2"
        match = re.match(r"slot:\s*(.+)\n", text, re.I)
        body = text[match.end():] if match else text
        named = [line for line in body.split("\n") if line.strip()]
        at = next((n for n, line in enumerate(named) if line.startswith("Rarity:")), 0)
        return named[min(at + 1, len(named) - 1)].strip(), match.group(1).strip() if match else "", body, None
    name, _, slot = (part.strip() for part in text.partition("@"))
    name, _, rune = (part.strip() for part in name.partition("+"))
    if os.path.isfile(name):
        with open(name, encoding="utf-8-sig") as f:
            body = f.read().strip()
        if rune:
            raise ValueError("write the rune in the item text of " + name)
        return os.path.basename(name), slot, body, None
    entry = saved(name, folder)
    body = pob_text(entry["item"])
    if rune:
        known = {r.lower(): r for r in RUNES}
        if rune.lower() not in known:
            raise ValueError("unknown rune %s: use one of %s" % (rune, ", ".join(RUNES)))
        count, body = with_rune(entry["item"], known[rune.lower()])
        if not count:
            raise ValueError("%s has no empty socket" % name)
        name = "%s + %d x %s" % (name, count, known[rune.lower()])
    return name, slot, body, entry


def faults(new, old):
    """What the set breaks, and resistances it leaves under the cap."""
    known = problems(new, old)
    return known + ["%s res still %d" % (r, new[r]) for r in ("fire", "cold", "lightning") if old[r] <= new[r] < CAP]


def place(engine, xml, items, **more):
    """Wear the items (from parse()) in every way they fit. Returns {worn: {slot: name}, old: numbers, ways: [(slots, numbers)],
    tree: (points, level), unread: {slot or item number: [modifier]}}."""
    found = {"worn": {}, "tree": (0, 0), "unread": {}}
    results = {}
    with text_file(["%s\n%s" % (slot, body) for _, slot, body, _ in items]) as path:
        for skill in config.SKILLS:
            for line in engine.run("set.lua", xml, boss(skill, items=path, **more)).splitlines():
                parts = line.split("\t")
                if parts[0] == "worn":
                    found["worn"][parts[1]] = parts[2]
                elif parts[0] == "tree":
                    found["tree"] = int(parts[1]), int(parts[2])
                elif parts[0] == "unread":
                    lines = found["unread"].setdefault(int(parts[1]) if parts[1].isdigit() else parts[1], [])
                    if parts[2] not in lines:
                        lines.append(parts[2])
                else:
                    row = numbers(parts[3:])
                    kept = results.setdefault(int(parts[1]), (parts[2].split("|") if parts[2] else [], dict(row, dps=[])))[1]
                    kept["dps"].append(row["dps"])
    found["old"] = results.pop(0)[1]
    found["ways"] = list(results.values())
    return found


def price_lines(items, slots, worn, market):
    """What goes where, with the listed prices and their total."""
    lines, total = [], 0
    for (label, _, _, entry), slot in zip(items, slots):
        price = entry and entry["listing"].get("price")
        rate = price and market and market._rate(price["currency"])
        total += price["amount"] * rate if rate else 0
        lines.append("  %-12s %s, instead of %s%s" % (slot, label, worn[slot],
                                                      " | %g %s" % (price["amount"], price["currency"]) if price else ""))
    if total:
        lines.append("  listed prices together: ~%.0f ex (runes and items without a listing not counted)" % total)
    return lines


def change_lines(new, old):
    dps, ehp, _ = gains(new, old)
    return (["%-16s %+.1f%%" % (skill, change) for skill, change in zip(config.SKILLS, dps)] + ["%-16s %+.1f%%" % ("EHP", ehp)] +
            ["%-16s %.0f -> %.0f" % (label, old[key], new[key]) for label, key in ROWS if abs(new[key] - old[key]) >= 1])


def check(engine, xml, texts, market=None):
    items = [parse(t) for t in texts]
    if not items:
        raise ValueError("no items given")
    found = place(engine, xml, items)
    old = found["old"]
    # the way of placing them that breaks least, then the strongest
    slots, new = min(found["ways"], key=lambda r: (len(faults(r[1], old)), -gains(r[1], old)[2]))
    lines = ["Worn together:"] + price_lines(items, slots, found["worn"], market) + change_lines(new, old)
    broken = faults(new, old)
    lines.append("PROBLEMS: " + ", ".join(broken) if broken else
                 "Resistances, attributes, spirit, speed and charm slots and jewel limits are all fine.")
    lines += ["CAREFUL: " + text for text in cautions(new, old)]
    lines += ["Not counted by PoB on %s: %s" % (items[key - 1][0], " / ".join(mods))
              for key, mods in found["unread"].items() if isinstance(key, int)]
    lines.append("PoB numbers against a Pinnacle boss with %s off." % (config.DISABLED or "nothing"))
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("items", nargs="+", metavar="ITEM")
    parser.add_argument("--build", default=config.BUILD)
    args = parser.parse_args()
    # the engine changes the working directory
    items = [os.path.abspath(i) if os.path.isfile(i) else i for i in args.items]
    cli.run(lambda: check(Engine(), builds.load(args.build), items, Market()))

if __name__ == "__main__":
    main()
