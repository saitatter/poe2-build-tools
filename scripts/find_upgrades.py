"""Find upgrades for one or more equipment slots on the official trade site and rank them with Path of Building.

Usage: python find_upgrades.py SLOT... [--budgets 20,150,1000] [--build NAME] [--level N] [--replay] [--fresh]
SLOT: helmet, body, gloves, boots, amulet, ring, belt, quiver, bow, jewel. Several slots end with a summary of
where the exalted do most; two take about 5 minutes because requests are paced.
PoB first measures what each modifier is worth on this character; the site is then searched for the best of them, and
every listing found is equipped in PoB. An upgrade must keep resistances, attribute requirements, spirit, movement speed and
enough charm slots; empty armour sockets are also tried with a Greater resistance rune. Listings under 30 minutes
old are reused instead of searching again.
Read-only: it only searches; buying is up to the player. Raw listings are kept in data/upgrades_SLOT.json.
"""
import argparse, json, os, re, sys, tempfile, time
import xml.etree.ElementTree as ET

import config
from listings import item_link, mods, pob_text, search
from market import CATEGORIES, Market, MarketError, ROOT

HERE = os.path.dirname(os.path.abspath(__file__))
SLOTS = {  # name -> (item class, PoB slots, base used when nothing is worn)
    "helmet": ("Helmets", "Helmet", None), "body": ("Body Armours", "Body Armour", None),
    "gloves": ("Gloves", "Gloves", None), "boots": ("Boots", "Boots", None), "amulet": ("Amulets", "Amulet", None),
    "ring": ("Rings", "Ring 1,Ring 2", None), "belt": ("Belts", "Belt", None), "quiver": ("Quivers", "Weapon 2", None),
    "bow": ("Bows", "Weapon 1", None), "jewel": ("Jewels", "jewel", "Emerald"),
}
COMMON = ["+80 to maximum Life", "+30% to Fire Resistance", "+30% to Cold Resistance", "+30% to Lightning Resistance",
          "+15% to Chaos Resistance", "+20 to Dexterity", "+20 to Strength", "+20 to Intelligence"]
ATTACK = ["Adds 8 to 14 Physical Damage to Attacks", "Adds 2 to 40 Lightning Damage to Attacks",
          "Adds 12 to 20 Cold Damage to Attacks", "Adds 14 to 22 Fire Damage to Attacks"]
CRIT = ["30% increased Critical Hit Chance", "30% increased Critical Damage Bonus"]
ARMOUR = ["+100 to Evasion Rating", "60% increased Evasion Rating"]
# modifiers worth weighing, with a usual roll
MODS = {
    "helmet": COMMON + ARMOUR + ["30% increased Critical Hit Chance", "+200 to Accuracy Rating"],
    "body": COMMON + ARMOUR + ["+40 to Spirit"],
    "gloves": COMMON + ARMOUR + ATTACK + ["10% increased Attack Speed", "30% increased Critical Damage Bonus",
                                          "+200 to Accuracy Rating"],
    "boots": COMMON + ARMOUR + ["30% increased Movement Speed"],
    "amulet": COMMON + CRIT + ["+2 to Level of all Projectile Skills", "+40 to Spirit", "+10 to all Attributes",
                               "+12% to all Elemental Resistances", "6% increased maximum Life",
                               "30% increased Evasion Rating"],
    "ring": COMMON + ATTACK + ["+12% to all Elemental Resistances", "25% increased Lightning Damage",
                               "+200 to Accuracy Rating"],
    "belt": COMMON,
    "quiver": ATTACK + ["+2 to Level of all Projectile Skills", "12% increased Attack Speed",
                        "30% increased Critical Hit Chance for Attacks",
                        "30% increased Critical Damage Bonus for Attack Damage", "40% increased Damage with Bow Skills"],
    "jewel": ["15% increased Attack Damage", "12% increased Elemental Damage", "12% increased Lightning Damage",
              "4% increased Attack Speed", "4% increased Attack Speed with Bows", "15% increased Damage with Bows",
              "12% increased Projectile Damage", "12% increased Critical Hit Chance",
              "15% increased Critical Damage Bonus", "2% increased maximum Life", "15% increased Evasion Rating"],
}
MAX_MODS = 5
CAP = 75
REUSE_MINUTES = 30
ARMOUR_SLOTS = ("helmet", "body", "gloves", "boots")
RUNES = {"Greater Desert Rune": "+18% to Fire Resistance", "Greater Glacial Rune": "+18% to Cold Resistance",
         "Greater Storm Rune": "+18% to Lightning Resistance"}
RES = "pseudo.pseudo_total_elemental_resistance"
SPIRIT = "explicit.stat_3981240776"
MOVE = "explicit.stat_2250533757"
FIELDS = ("dps", "ehp", "fire", "cold", "lightning", "chaos", "short", "spirit", "life", "move", "charmslots", "charms",
          "str", "dex", "int")


def measure(engine, xml, texts, slots):
    """({(index, slot): numbers}, {slot: (worn item, its base)}); index 0 = as worn; "dps" is one value per skill."""
    results, worn = {}, {}
    with tempfile.TemporaryDirectory(prefix="upgrades_") as folder:
        path = os.path.join(folder, "items.txt")
        with open(path, "w", encoding="utf-8") as f:
            f.write("\x1e".join(texts))
        for skill in config.SKILLS:
            text = engine.run(os.path.join(HERE, "pob_upgrades.lua"), xml, {
                "items": path.replace("\\", "/"), "slots": slots, "skill": skill, "off": config.DISABLED,
                "boss": "Pinnacle"})
            for line in text.splitlines():
                parts = line.split("\t")
                if parts[0] == "worn":
                    worn[parts[1]] = tuple(parts[2:4])
                    continue
                row = dict(zip(FIELDS, map(float, parts[3:])))
                kept = results.setdefault((int(parts[1]), parts[2]), dict(row, dps=[]))
                kept["dps"].append(row["dps"])
    return results, worn


def gains(new, old):
    """(damage % per skill, effective hit pool %, score)."""
    dps = [(n / o - 1) * 100 if o else 0.0 for n, o in zip(new["dps"], old["dps"])]
    ehp = (new["ehp"] / old["ehp"] - 1) * 100 if old["ehp"] else 0.0
    return dps, ehp, sum(dps) / len(dps) + config.EHP_WEIGHT * ehp


def problems(new, old):
    found = ["%s res %d -> %d" % (r, old[r], new[r]) for r in ("fire", "cold", "lightning") if new[r] < old[r]]
    if new["short"] > old["short"]:
        found.append("%d attribute points short" % new["short"])
    if new["spirit"] < min(0, old["spirit"]):
        found.append("spirit %d" % new["spirit"])
    if new["move"] <= old["move"] - 1:
        found.append("move speed %d%% -> %d%%" % (old["move"], new["move"]))
    if new["charmslots"] < min(old["charmslots"], new["charms"]):
        found.append("only %d charm slots for %d charms" % (new["charmslots"], new["charms"]))
    return found


def weights(engine, xml, market, name):
    """What modifiers are worth, measured on an otherwise empty item of the worn base.

    Returns [(modifier, trade stat id, score per point, score of a usual roll)], best first, and what a replacement
    must bring: {"res": total elemental resistance, "spirit": amount, "move": movement speed, "base": worn base}.
    """
    item_class, slots, default = SLOTS[name]
    _, worn = measure(engine, xml, [], slots)
    slot, (_, base) = sorted(worn.items())[0]
    base = base or default
    if not base:
        raise ValueError("nothing is worn in %s, so there is no base to measure with" % slot)
    blank = "Rarity: Rare\nBlank\n%s\nItem Level: 80\nImplicits: 0" % base
    results, _ = measure(engine, xml, [blank] + [blank + "\n" + m for m in MODS[name]], slots)
    if (1, slot) not in results:
        raise ValueError("PoB cannot equip a %s in %s" % (base, slot))
    old, empty = results[0, slot], results[1, slot]
    needs = {"res": sum(max(0, old[r] - empty[r]) for r in ("fire", "cold", "lightning")),
             "spirit": max(0, min(0, old["spirit"]) - empty["spirit"]), "base": base, "have": {a: int(old[a]) for a in ("str", "dex", "int")},
             "move": old["move"] - empty["move"] if name == "boots" else 0}
    # a resistance already under the cap has to be brought back by the replacement, not just left alone
    needs["low"] = {r: CAP - old[r] + max(0, old[r] - empty[r])
                    for r in ("fire", "cold", "lightning") if old[r] < CAP}
    needs["res"] += sum(CAP - old[r] for r in needs["low"])
    # attributes the worn item provides and something else needs (e.g. Dexterity on a quiver)
    lost = [a for a in ("str", "dex", "int") if old[a] - empty[a] >= 1]
    short = int(empty["short"] - old["short"])
    needs["attribute"] = None
    if short > 0 and len(lost) == 1:
        full = {"str": "Strength", "dex": "Dexterity", "int": "Intelligence"}[lost[0]]
        ids, _ = market.filters({"class": item_class, "mods": ["+20 to " + full]})
        needs["attribute"] = ids and (ids[0][0], short, full)
    found = []
    for index, mod in enumerate(MODS[name], 2):
        score = gains(results[index, slot], results[1, slot])[2]
        if mod.endswith("Movement Speed"):
            score += 15  # PoB gives speed no damage or defence value
        ids, _ = market.filters({"class": item_class, "mods": [mod]})
        if score > 0.05 and ids:
            found.append((mod, ids[0][0], score / ids[0][1], score))
    return sorted(found, key=lambda w: -w[3]), needs


def queries(name, weighted, needs, level, budgets):
    """Searches in shapes the site accepts without a login (it refuses weighted ones as too complex)."""
    if name == "bow":  # the site can filter on the bow's own DPS
        import find_bows
        return find_bows.queries(level, budgets)
    res = int(needs["res"]) - (18 if name in ARMOUR_SLOTS else 0)  # one rune can make up for this much
    must = [{"id": RES, "value": {"min": res}}] if res >= 1 else []
    for r, value in needs.get("low", {}).items():
        value = int(value) - (18 if name in ARMOUR_SLOTS else 0)
        if value >= 1:
            must.append({"id": "pseudo.pseudo_total_%s_resistance" % r, "value": {"min": value}})
    if needs["spirit"] and name == "body":
        must.append({"id": SPIRIT, "value": {"min": int(needs["spirit"])}})
    if needs["attribute"]:
        must.append({"id": needs["attribute"][0], "value": {"min": needs["attribute"][1]}})
    if needs["move"] >= 1:
        must.append({"id": MOVE, "value": {"min": int(needs["move"])}})
    # single resistances are covered by the total above, movement speed by its own minimum
    useful = [w for w in weighted if w[1] != MOVE and not re.search("(Fire|Cold|Lightning) Resistance", w[0])]
    useful = useful[:MAX_MODS] + [w for w in useful[MAX_MODS:] if w[0].endswith("to maximum Life")]
    if not useful:
        raise ValueError("PoB sees no value in any known modifier for this slot")

    def wanted(share):
        return [{"id": i, "value": {"min": max(1, int(share * score / weight))}} for _, i, weight, score in useful]

    limits = {"lvl": {"max": level}}
    if name in ARMOUR_SLOTS:  # elsewhere there are no attribute requirements and the filter drops everything
        limits.update({a: {"max": v} for a, v in needs["have"].items()})

    def query(share, price, sort=None):
        filters = {"type_filters": {"filters": {"category": {"option": CATEGORIES[SLOTS[name][0]]}}},
                   "req_filters": {"filters": limits},
                   "trade_filters": {"filters": {"price": {"max": price}}}}
        found = {"status": {"option": "securable"}, "filters": filters,
                 "stats": [{"type": "and", "filters": must + ([wanted(share)[sort]] if sort is not None else [])},
                           {"type": "count", "value": {"min": min(3, len(useful))}, "filters": wanted(share)}]}
        if needs["spirit"] and name == "amulet":
            found["type"] = needs["base"]  # its implicit spirit keeps a reservation running
        return found

    def best(place, budget):
        label = re.sub(r"^\S*\d\S*( to \d+)? (to )?", "", useful[place][0]).replace("Adds 2 to 40 ", "")
        return ("best %s up to %d ex" % (label, budget), query(0.6, budget, place), {"stat." + useful[place][1]: "desc"})

    found = [best(0, b) for b in budgets]
    if len(useful) > 1:
        found.append(best(1, budgets[-1]))  # the top modifier alone would hide items strong in the second one
    found.append(("cheapest with 3 good modifiers", query(0.5, budgets[-1]), {"price": "asc"}))
    return found


def variants(item, name):
    """(runes to add or "", PoB text): empty sockets of armour are also tried with a Greater resistance rune."""
    text = pob_text(item)
    yield "", text
    empty = len(item.get("sockets", [])) - len(item.get("socketedItems", []))
    if name not in ARMOUR_SLOTS or empty <= 0 or item.get("corrupted"):
        return
    lines = text.split("\n")
    at = next(n for n, line in enumerate(lines) if line.startswith("Implicits:"))
    for rune, mod in RUNES.items():
        changed = list(lines)
        changed[at] = "Implicits: %d" % (int(lines[at].split()[1]) + empty)
        changed[at + 1:at + 1] = ["{enchant}{rune}" + mod] * empty
        yield "%d x %s" % (empty, rune), "\n".join(changed)


def collect(engine, xml, name, budgets, level, replay, fresh, market, lines):
    """Listings for the slot: saved ones if they answer the same question and are recent, or a new search."""
    raw = os.path.join(ROOT, "data", "upgrades_%s.json" % name)
    saved = market._load(raw)
    age = (time.time() - saved.get("time", 0)) / 60
    same = saved.get("level") == level and saved.get("budgets") == budgets and saved.get("league") == market.league
    if replay and not saved.get("listings"):
        raise ValueError("no saved listings for " + name)
    if replay or (same and age < REUSE_MINUTES and not fresh):
        lines.append("Saved listings%s, no new search" % (" from %d min ago" % age if saved.get("time") else ""))
        return saved["listings"]
    weighted, needs = ([], None) if name == "bow" else weights(engine, xml, market, name)
    if weighted:
        lines.append("Worth most here (score for a usual roll): " + ", ".join(
            "%s = %.1f" % (m, score) for m, _, _, score in weighted))
        lines.append("A replacement has to bring: %d%% elemental resistance, %d spirit%s" % (
            needs["res"], needs["spirit"], ", %d %s" % needs["attribute"][1:] if needs["attribute"] else ""))

    class Log:
        write = staticmethod(lambda text: text.strip() and lines.append(text.strip()))
        flush = staticmethod(lambda: None)
    failed = []
    listings = search(market, queries(name, weighted, needs, level, budgets), Log, failed, most=10)
    if not listings:
        raise MarketError("\n".join(lines + ["no listings"]))
    # an unfinished search is kept for --replay but not reused as if it were complete
    market._save(raw, {"time": 0 if failed else time.time(), "level": level, "budgets": budgets,
                       "league": market.league, "listings": listings})
    return listings


def rank(engine, xml, name, budgets=None, level=None, replay=False, fresh=False, market=None):
    """(report, [(price, score, slot, item name)] of the results shown that break nothing)."""
    if name not in SLOTS:
        raise ValueError("unknown slot %s: use one of %s" % (name, ", ".join(SLOTS)))
    market = market or Market()
    budgets = sorted(budgets or config.BUDGETS)
    level = level or int(ET.fromstring(xml).find("Build").get("level"))
    lines = []
    listings = collect(engine, xml, name, budgets, level, replay, fresh, market, lines)
    owners, texts, checked = [], [], 0
    for entry in listings.values():
        price = entry["listing"].get("price")
        rate = price and market._rate(price["currency"])
        if rate:
            checked += 1
            for runes, text in variants(entry["item"], name):
                owners.append((entry, price["amount"] * rate, runes))
                texts.append(text)
    results, worn = measure(engine, xml, texts, SLOTS[name][1])
    options = {}  # (listing, slot) -> its best version
    for (index, slot), new in results.items():
        if not index:
            continue
        entry, price, runes = owners[index - 1]
        dps, ehp, score = gains(new, results[0, slot])
        low = [r for r in ("fire", "cold", "lightning") if results[0, slot][r] < CAP]
        fixes = low and all(new[r] >= CAP for r in low)
        if fixes or (score >= 2 and min(dps) > -3 and ehp > -5):
            broken = problems(new, results[0, slot])
            broken += ["%s res still %d" % (r, new[r]) for r in low if new[r] < CAP]
            # keeping everything intact comes first, then not needing runes unless they add something
            order = (not broken, score - (0.5 if runes else 0))
            key = entry["id"], slot
            if key not in options or order > options[key][0]:
                options[key] = order, (price, -score, index, slot, dps, ehp, new, broken)
    good = [row for _, row in options.values() if not row[-1]]
    flawed = [row for _, row in options.values() if row[-1]]
    whole = {owners[r[2] - 1][0]["id"] for r in good}
    lines.append("Worn: " + "; ".join("%s: %s" % (s, w[0]) for s, w in worn.items()))
    lines.append("%d listings checked for level %d, %d upgrades, %d more that break something" % (
        checked, level, len(whole), len({owners[r[2] - 1][0]["id"] for r in flawed} - whole)))

    def steps(rows):
        """Cheapest first, keeping only items clearly better than every cheaper one."""
        best, kept = -1000, []
        for row in sorted(rows, key=lambda r: r[:3]):
            if not kept or -row[1] >= best + 2:
                kept.append(row)
                best = -row[1]
        return kept[-5:]

    chosen = steps(good)
    best = [(r[0], -r[1], r[3], owners[r[2] - 1][0]["item"].get("name") or "-") for r in chosen]
    if not chosen and flawed:
        lines.append("Nothing keeps resistances, attributes, spirit, speed and charms. Closest, only with other changes:")
        chosen = steps(flawed)[-2:]
    for price, score, index, slot, dps, ehp, new, broken in chosen:
        entry, _, runes = owners[index - 1]
        old, item, listing = results[0, slot], entry["item"], entry["listing"]
        lines.append("\n== %g %s (~%.0f ex): %s, %s | %s, instead of %s" % (
            listing["price"]["amount"], listing["price"]["currency"], price, item.get("name") or "-", item["typeLine"],
            slot, worn[slot][0]))
        lines.append("  %s, EHP %+.1f%% | res %d/%d/%d chaos %d (%+d), life %+d%s%s%s" % (
            ", ".join("%s %+.1f%%" % p for p in zip(config.SKILLS, dps)), ehp, new["fire"], new["cold"],
            new["lightning"], new["chaos"], new["chaos"] - old["chaos"], new["life"] - old["life"],
            ", move speed %+d%%" % (new["move"] - old["move"]) if abs(new["move"] - old["move"]) >= 1 else "",
            ", charm slots %d -> %d" % (old["charmslots"], new["charmslots"])
            if new["charmslots"] != old["charmslots"] else "",
            " | BREAKS: " + ", ".join(broken) if broken else ""))
        if runes:
            lines.append("  counted with %s added to the empty sockets (not in the price)" % runes)
        for field in ("enchantMods", "runeMods", "implicitMods", "fracturedMods", "explicitMods", "craftedMods",
                      "desecratedMods"):
            lines += ["    %s%s" % ("(%s) " % field[:-4] if field != "explicitMods" else "", m)
                      for m in mods(item, field)]
        lines.append("    sockets %d%s | seller %s" % (len(item.get("sockets", [])),
                                                       ", corrupted" if item.get("corrupted") else "",
                                                       listing.get("account", {}).get("name")))
        lines.append("    " + item_link(market, entry))
    lines.append("\nPoB numbers against a Pinnacle boss with %s off; use them to compare, not as real damage." % (
        config.DISABLED or "nothing"))
    return "\n".join(lines), best


def find(*args, **kwargs):
    return rank(*args, **kwargs)[0]


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("slots", nargs="+", choices=list(SLOTS), metavar="SLOT")
    parser.add_argument("--build", default=config.BUILD)
    parser.add_argument("--budgets", help="exalted, comma separated")
    parser.add_argument("--level", type=int, help="highest required level, default the character's level")
    parser.add_argument("--replay", action="store_true", help="rank the listings saved last time")
    parser.add_argument("--fresh", action="store_true", help="search again even if the saved listings are recent")
    args = parser.parse_args()
    from pob_engine import Engine, PobError, load_build
    from pob_mcp import build_path
    failed, best = False, []
    try:
        xml = load_build(build_path(args.build))
        budgets = [int(b) for b in args.budgets.split(",")] if args.budgets else None
        engine, market = Engine(), Market()
        for name in args.slots:
            text, found = rank(engine, xml, name, budgets, args.level, args.replay, args.fresh, market)
            best += found
            sys.stdout.buffer.write(("######## %s\n%s\n\n" % (name, text)).encode("utf-8"))
            sys.stdout.flush()
    except (ValueError, OSError, MarketError, PobError) as error:
        sys.stdout.buffer.write((str(error) + "\n").encode("utf-8"))
        failed = True
    if len(args.slots) > 1 and best:
        lines = ["######## summary: score = damage %% + %g x EHP %%" % config.EHP_WEIGHT]
        lines += ["%5.1f  ~%5.0f ex  %-12s %s" % (score, price, slot, item)
                  for price, score, slot, item in sorted(best, key=lambda b: -b[1])]
        sys.stdout.buffer.write(("\n".join(lines) + "\n").encode("utf-8"))
    sys.stdout.flush()
    os._exit(1 if failed else 0)  # skip the headless Lua teardown


if __name__ == "__main__":
    main()
