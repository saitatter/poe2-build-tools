"""Sort collected items: equip, sell (with an approximate price), keep as a crafting base, salvage or disenchant.

Usage: python triage.py [ITEMS_FILE] [--build NAME] [--min-sell EXALTED] [--no-upgrades] [--no-prices]
Default items file: the newer of data/stash_items.txt (collect_items.py) and data/stash_raw.txt.
The report is also saved to data/triage_report.md.
"""
import argparse, io, os, sys, tempfile

import config
from items import parse, read_items
from market import CATEGORIES, Market, MarketError

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
ITEMS = os.path.join(ROOT, "data", "stash_items.txt")
SCANNED = os.path.join(ROOT, "data", "stash_raw.txt")
REPORT = os.path.join(ROOT, "data", "triage_report.md")
BASE_CLASSES = {"Bows", "Quivers", "Helmets", "Body Armours", "Gloves", "Boots", "Rings", "Amulets", "Belts", "Jewels"}
MIN_BASE_ILVL = 75
ARMOUR = {"Helmets", "Body Armours", "Gloves", "Boots"}  # the build wants evasion bases
WEAPONS_MARTIAL = {"Bows", "Crossbows", "Quarterstaves", "Spears", "One Hand Maces", "Two Hand Maces", "Talismans"}
WEAPONS_CASTER = {"Wands", "Staves", "Sceptres"}
ORDER = ["ECHIPEAZA", "VINDE", "DE VERIFICAT", "BAZA", "SALVAGE", "DISENCHANT", "PASTREAZA"]


def default_items():
    found = [p for p in (ITEMS, SCANNED) if os.path.exists(p)]
    return max(found, key=os.path.getmtime) if found else ITEMS


def amount(market, value):
    divine = market.divine()
    return "%.1f div" % (value / divine) if value >= divine else "%.2g ex" % value if value < 10 else "%.0f ex" % value


def upgrades(engine, build_xml, items):
    """item index -> upgrade numbers from PoB, for the equippable ones."""
    with tempfile.NamedTemporaryFile("w", suffix=".txt", delete=False, encoding="utf-8") as f:
        f.write("\x1e".join(i["text"] for i in items))
    try:
        text = engine.run(os.path.join(HERE, "pob_triage.lua"), build_xml, {"items": f.name, "off": config.DISABLED})
    finally:
        os.remove(f.name)
    found = {}
    for line in text.splitlines():
        index, slot, dps, ehp, replaced, warnings, level, character = line.split("\t")
        found[int(index) - 1] = {"slot": slot, "dps": float(dps), "ehp": float(ehp), "replaced": replaced,
                                 "warnings": warnings, "level": int(level), "character": int(character)}
    return found


def worth_pricing(item):
    return item["class"] in CATEGORIES and (item["rarity"] in ("Rare", "Unique") or (
        item["rarity"] == "Magic" and len(item["mods"]) >= 2 and item["ilvl"] >= MIN_BASE_ILVL))


def breakdown(market, item):
    """What destroying the item gives, or None. market=None: without shard values."""
    if item["class"] not in CATEGORIES or item["class"] == "Jewels":
        return None
    salvage = []
    if item["sockets"]:
        worth = market and market.ninja().get("artificer's orb", 0) / 10
        salvage.append("Artificer's Shard" + (" (~%.2g ex bucata)" % worth if worth else ""))
    if item["quality"]:
        orb = ("Blacksmith's Whetstone" if item["class"] in WEAPONS_MARTIAL else
               "Arcanist's Etcher" if item["class"] in WEAPONS_CASTER else "Armourer's Scrap")
        salvage.append(orb)
    if salvage:
        return "SALVAGE", "la Salvage Bench: " + ", ".join(salvage)
    if item["rarity"] in ("Magic", "Rare"):
        shard = "Transmutation" if item["rarity"] == "Magic" else "Regal"
        return "DISENCHANT", "la vendorul caster: %s Shard" % shard
    return None


def judge(market, item, upgrade, min_sell, price_it):
    notes = []
    if upgrade:
        gain = "%s in loc de %s: DPS %+.0f%%, EHP %+.0f%%" % (upgrade["slot"], upgrade["replaced"],
                                                             upgrade["dps"], upgrade["ehp"])
        better = (upgrade["dps"] >= 2 and upgrade["ehp"] >= -3) or (upgrade["ehp"] >= 5 and upgrade["dps"] >= -1)
        if better and not upgrade["warnings"] and upgrade["level"] <= upgrade["character"]:
            return "ECHIPEAZA", gain, None
        if upgrade["dps"] >= 5 or upgrade["ehp"] >= 10:
            notes.append("posibil upgrade (%s%s%s)" % (
                gain, "; " + upgrade["warnings"] if upgrade["warnings"] else "",
                "; cere nivel %d" % upgrade["level"] if upgrade["level"] > upgrade["character"] else ""))
    if item["unidentified"]:
        return "DE VERIFICAT", "neidentificat: identifica-l intai", None

    stack = market.stackable(item) if price_it is not False and item["class"] not in CATEGORIES else None
    if stack:
        text = "%s%s" % (amount(market, stack["total"]),
                         " (%d x %s)" % (item["stack"], amount(market, stack["each"])) if item["stack"] > 1 else "")
        return ("VINDE" if stack["total"] >= min_sell else "PASTREAZA"), text + " [%s]" % stack["source"], stack["total"]

    price = None
    if price_it and worth_pricing(item):
        price = market.gear(item)
    base = (item["rarity"] in ("Normal", "Magic") and item["class"] in BASE_CLASSES and item["ilvl"] >= MIN_BASE_ILVL
            and not item["corrupted"] and (item["class"] not in ARMOUR or item["evasion"]))
    destroy = breakdown(None if price_it is False else market, item)
    # never advise destroying something that could be valuable and has no price
    if price is None and worth_pricing(item):
        notes.append("fara pret: verifica inainte sa-l distrugi" +
                     ("; daca e slab, %s" % destroy[1] if destroy else ""))
        return "DE VERIFICAT", "; ".join(notes), None
    if price and price.get("typical") is not None:
        text = "~%s (de la %s; %s listari, %s)" % (amount(market, price["typical"]), amount(market, price["low"]),
                                                  price["matches"], price["how"])
        if price["typical"] >= min_sell:
            if price["matches"] < 4:
                return "DE VERIFICAT", "putine comparabile: " + "; ".join([text] + notes), price["typical"]
            return "VINDE", "; ".join([text] + notes), price["typical"]
        notes.append("pe trade doar " + text)
    elif price:
        return "DE VERIFICAT", "; ".join(["nicio listare comparabila (%s)" % price["how"]] + notes), None

    if notes and notes[0].startswith("posibil upgrade"):
        return "DE VERIFICAT", "; ".join(notes), None
    if base:
        return "BAZA", "; ".join(["ilvl %d, %s" % (item["ilvl"], item["base"])] + notes), None
    if destroy:
        return destroy[0], "; ".join([destroy[1]] + notes), None
    return "PASTREAZA", "; ".join(notes) or "nu am pret sau regula pentru %s" % (item["class"] or "acest item"), None


def triage(texts, engine=None, build_xml=None, min_sell=2.0, prices=True, max_searched=None, market=None,
           save=True):
    market = market or Market()
    items = [parse(t) for t in texts]
    found, problem = {}, None
    if engine and items:
        found = upgrades(engine, build_xml, items)
    rows, searched = [], 0
    for n, item in enumerate(items):
        needs_search = worth_pricing(item)
        # after a refusal stop searching the trade site; currency prices still come from the digest
        price_it = prices and (not needs_search or (problem is None and (max_searched is None or searched < max_searched)))
        try:
            verdict, why, value = judge(market, item, found.get(n), min_sell, price_it)
        except MarketError as error:
            problem = str(error)
            verdict, why, value = "DE VERIFICAT", "fara pret: %s" % error, None
        searched += bool(price_it and needs_search)
        rows.append((verdict, -(value or 0), item["title"], why))

    lines = ["# Triaj iteme (%d)" % len(rows)]
    if prices:
        try:
            lines.append("Liga %s. 1 divine = %.0f exalted. Preturile sunt cele cerute in listari, nu vanzari "
                         "sigure." % (market.league, market.divine()))
        except MarketError as error:
            problem = str(error)
    for verdict in ORDER:
        group = sorted(r for r in rows if r[0] == verdict)
        if group:
            lines.append("\n## %s (%d)" % (verdict, len(group)))
            lines += ["- **%s** - %s" % (title, why) for _, _, title, why in group]
    lines.append("\nRegulile salvage/disenchant vin dintr-un ghid din dec. 2024: verifica in joc daca s-au schimbat. "
                 "Uniques nu au regula de distrugere aici.")
    if problem:
        lines.append("Preturi oprite: " + problem)
    report = "\n".join(lines)
    if save:
        with open(REPORT, "w", encoding="utf-8") as f:
            f.write(report + "\n")
    return report


def main():
    options = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    options.add_argument("file", nargs="?", default=default_items())
    options.add_argument("--build", default=config.BUILD)
    options.add_argument("--min-sell", type=float, default=2.0)
    options.add_argument("--no-upgrades", action="store_true")
    options.add_argument("--no-prices", action="store_true")
    args = options.parse_args()
    texts = read_items(os.path.abspath(args.file))
    if not texts:
        sys.exit("no items in " + args.file)
    engine = xml = None
    if not args.no_upgrades:
        from pob_engine import Engine, load_build
        from pob_mcp import build_path
        xml = load_build(build_path(args.build))
        engine = Engine()
    report = triage(texts, engine, xml, args.min_sell, not args.no_prices)
    sys.stdout = io.TextIOWrapper(sys.stdout.buffer, encoding="utf-8")
    print(report)
    sys.stdout.flush()
    os._exit(0)


if __name__ == "__main__":
    main()
