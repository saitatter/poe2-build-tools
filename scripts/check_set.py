"""Equip several items together in PoB and report the total change. find_upgrades measures each listing alone, and two
good items can break a resistance or an attribute requirement when both are worn.

Usage: python check_set.py ITEM ITEM... [--build NAME]
ITEM: the name of a listing found by find_upgrades (data/upgrades_*.json) or a text file with item text, then optionally
"+ Greater Storm Rune" for its empty sockets and "@ Ring 2" for the slot. Example: "Dusk Joy" "Rapture Glisten @ Jewel 36634"
"""
import argparse, glob, json, os, re, sys, tempfile

import config
from find_upgrades import CAP, FIELDS, HERE, RUNES, gains, problems, with_rune
from listings import pob_text
from market import MarketError, ROOT

ROWS = [("Life", "life"), ("Energy shield", "es"), ("Mana", "mana"), ("Fire res", "fire"), ("Cold res", "cold"),
        ("Lightning res", "lightning"), ("Chaos res", "chaos"), ("Free spirit", "spirit"), ("Str", "str"),
        ("Dex", "dex"), ("Int", "int"), ("Move speed %", "move"), ("Charm slots", "charmslots")]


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


def check(engine, xml, texts, market=None):
    items = [parse(t) for t in texts]
    if not items:
        raise ValueError("no items given")
    worn, results = {}, {}
    with tempfile.TemporaryDirectory(prefix="set_") as folder:
        path = os.path.join(folder, "items.txt")
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            f.write("\x1e".join("%s\n%s" % (slot, body) for _, slot, body, _ in items))
        for skill in config.SKILLS:
            text = engine.run(os.path.join(HERE, "lua", "set.lua"), xml, {
                "items": path.replace("\\", "/"), "skill": skill, "off": config.DISABLED, "boss": "Pinnacle"})
            for line in text.splitlines():
                parts = line.split("\t")
                if parts[0] == "worn":
                    worn[parts[1]] = parts[2]
                    continue
                row = dict(zip(FIELDS, map(float, parts[3:])))
                kept = results.setdefault(int(parts[1]), (parts[2].split("|"), dict(row, dps=[])))[1]
                kept["dps"].append(row["dps"])
    old = results.pop(0)[1]
    # the way of placing them that breaks least, then the strongest
    slots, new = min(results.values(), key=lambda r: (len(faults(r[1], old)), -gains(r[1], old)[2]))
    lines, total = ["Worn together:"], 0
    for (label, _, _, entry), slot in zip(items, slots):
        price = entry and entry["listing"].get("price")
        rate = price and market and market._rate(price["currency"])
        total += price["amount"] * rate if rate else 0
        lines.append("  %-12s %s, instead of %s%s" % (slot, label, worn[slot],
                                                      " | %g %s" % (price["amount"], price["currency"]) if price else ""))
    if total:
        lines.append("  listed prices together: ~%.0f ex (runes and items without a listing not counted)" % total)
    dps, ehp, _ = gains(new, old)
    lines += ["%-16s %+.1f%%" % (skill, change) for skill, change in zip(config.SKILLS, dps)]
    lines.append("%-16s %+.1f%%" % ("EHP", ehp))
    lines += ["%-16s %.0f -> %.0f" % (label, old[key], new[key]) for label, key in ROWS if abs(new[key] - old[key]) >= 1]
    broken = faults(new, old)
    lines.append("PROBLEMS: " + ", ".join(broken) if broken else
                 "Resistances, attributes, spirit, speed and charm slots are all fine.")
    lines.append("PoB numbers against a Pinnacle boss with %s off." % (config.DISABLED or "nothing"))
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("items", nargs="+", metavar="ITEM")
    parser.add_argument("--build", default=config.BUILD)
    args = parser.parse_args()
    from market import Market
    from pob_engine import Engine, PobError, load_build
    from pob_mcp import build_path
    # the engine changes the working directory
    items = [os.path.abspath(i) if os.path.isfile(i) else i for i in args.items]
    failed = False
    try:
        xml = load_build(build_path(args.build))
        text = check(Engine(), xml, items, Market())
    except (ValueError, OSError, MarketError, PobError) as error:
        text, failed = str(error), True
    sys.stdout.buffer.write((text + "\n").encode("utf-8"))
    sys.stdout.flush()
    os._exit(1 if failed else 0)  # skip the headless Lua teardown


if __name__ == "__main__":
    main()
