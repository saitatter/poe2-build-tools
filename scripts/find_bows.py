"""Search the official trade site for bows and rank them with Path of Building.

Usage: python find_bows.py [--build "My build"] [--level 70] [--budgets 30,350,1700] [--replay]
Read-only: it only searches; buying is up to the player. Raw listings are kept in data/bows.json.
"""
import argparse, json, os, sys, tempfile
import xml.etree.ElementTree as ET

import config
from config import BUILDS
from listings import clean, link, mods, pob_text, search
from market import Market, ROOT
from pob_engine import Engine, load_build

RAW = os.path.join(ROOT, "data", "bows.json")
PROJECTILE = "stat_1202301673"   # +# to Level of all Projectile Skills
EXTRA_ARROW = "stat_2463230181"  # Bow Attacks have +#% Surpassing chance to fire an additional Projectile


def queries(level, budgets):
    def query(equipment=None, stat=None, price=None):
        filters = {"type_filters": {"filters": {"category": {"option": "weapon.bow"}}},
                   "req_filters": {"filters": {"lvl": {"max": level}}}}
        if equipment:
            filters["equipment_filters"] = {"filters": {k: {"min": v} for k, v in equipment.items()}}
        if price:
            filters["trade_filters"] = {"filters": {"price": {"max": price}}}
        stats = [{"type": "and", "filters": []}]
        if stat:
            ids, minimum, sources = stat
            stats = [{"type": "count", "value": {"min": 1}, "filters": [
                {"id": "%s.%s" % (source, ids), "value": {"min": minimum}} for source in sources]}]
        return {"status": {"option": "securable"}, "filters": filters, "stats": stats}

    cheap, by_dps = {"price": "asc"}, {"dps": "desc"}
    levels = (PROJECTILE, 3, ("explicit", "fractured", "desecrated"))
    arrows = (EXTRA_ARROW, 50, ("explicit", "implicit", "fractured", "desecrated"))
    found = [("dps 280+", query({"dps": 280}), cheap),
             ("dps 360+", query({"dps": 360}), cheap),
             ("+3 levels, dps 230+", query({"dps": 230}, levels), cheap),
             ("extra arrow, dps 250+", query({"dps": 250}, arrows), cheap),
             ("phys dps 280+", query({"pdps": 280}), cheap)]
    found += [("best dps up to %d ex" % b, query(price=b), by_dps) for b in budgets]
    return found


LUA = r'''
prepare()
local file = assert(io.open(ARGS.items, "rb"))
local all = file:read("*a")
file:close()
local slot = build.itemsTab.slots["Weapon 1"]
local function measure()
  build.buildFlag = true
  local o = recalc()
  return string.format("%.1f\t%.1f\t%.0f", o.CombinedDPS or 0, o.TotalEHP or 0,
    math.max(0, (o.ReqDex or 0) - (o.Dex or 0)))
end
out(0, measure())
local index = 0
for raw in all:gmatch("[^\30]+") do
  index = index + 1
  local ok, item = pcall(function() return new("Item"):Item(raw) end)
  if ok and item and item.base then
    build.itemsTab:AddItem(item, true)
    slot:SetSelItemId(item.id)
    out(index, measure())
  end
end
'''


def evaluate(build, texts, skills):
    """skill -> {index: (dps, ehp, missing dex)}; index 0 is the bow worn now."""
    folder = tempfile.mkdtemp(prefix="bows_")
    script, items = os.path.join(folder, "bows.lua"), os.path.join(folder, "items.txt")
    with open(script, "w", encoding="utf-8") as f:
        f.write(LUA)
    with open(items, "w", encoding="utf-8") as f:
        f.write("\x1e".join(texts))
    xml = load_build(build)
    engine, results = Engine(), {}
    for skill in skills:
        text = engine.run(script, xml, {"items": items.replace("\\", "/"), "skill": skill, "off": "Barrage",
                                        "boss": "Pinnacle"})
        results[skill] = {int(p[0]): tuple(map(float, p[1:])) for p in
                          (line.split() for line in text.splitlines()) if len(p) == 4}
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", default=config.BUILD)
    parser.add_argument("--level", type=int, help="default: the character's level")
    parser.add_argument("--budgets", default="30,350,1700")
    parser.add_argument("--replay", action="store_true", help="re-rank data/bows.json without searching")
    args = parser.parse_args()
    build = args.build if os.path.isfile(args.build) else os.path.join(BUILDS, args.build + ".xml")
    build = os.path.abspath(build)
    level = args.level or int(ET.fromstring(load_build(build)).find("Build").get("level"))
    market = Market()
    if args.replay:
        listings = json.load(open(RAW, encoding="utf-8"))
    else:
        listings = search(market, queries(level, [int(b) for b in args.budgets.split(",")]))
        with open(RAW, "w", encoding="utf-8") as f:
            json.dump(listings, f)
    entries = list(listings.values())
    results = evaluate(build, [pob_text(e["item"]) for e in entries], ["Lightning Arrow", "Bow Shot"])
    now = {skill: values[0] for skill, values in results.items()}
    print("current bow: " + ", ".join("%s %.0f" % (s, v[0]) for s, v in now.items()))
    ranked = []
    for index, entry in enumerate(entries, 1):
        price = entry["listing"].get("price")
        if not price or any(index not in results[s] for s in results):
            continue
        rate = market._rate(price["currency"])
        if not rate:
            continue
        gains = [(results[s][index][0] / now[s][0] - 1) * 100 for s in results]
        if min(gains) > 3:
            ranked.append((price["amount"] * rate, gains, index, entry))
    ranked.sort(key=lambda r: r[0])
    best = -1e9
    print("%d listings checked, %d better on both skills; best for each price step:" % (len(entries), len(ranked)))
    for exalted, gains, index, entry in ranked:
        score = sum(gains) / len(gains)
        if score < best + 5:
            continue
        best = score
        item, listing = entry["item"], entry["listing"]
        price = listing["price"]
        dex = results["Bow Shot"][index][2]
        print("\n%g %s (~%.0f ex)  LA %+.0f%%, Bow Shot %+.0f%%%s" % (
            price["amount"], price["currency"], exalted, gains[0], gains[1],
            "  [needs %.0f more Dex]" % dex if dex else ""))
        print("  %s, %s | seller %s | id %s | %s" % (
            item.get("name"), item.get("typeLine"), listing.get("account", {}).get("name"), entry["id"][:12],
            link(market, entry["search"])))
        for field in ("enchantMods", "runeMods", "implicitMods", "fracturedMods", "explicitMods", "desecratedMods"):
            for mod in mods(item, field):
                print("    %s%s" % ("(%s) " % field[:-4] if field != "explicitMods" else "", mod))
        print("    sockets %d%s, requires %s" % (
            len(item.get("sockets", [])), ", corrupted" if item.get("corrupted") else "",
            ", ".join("%s %s" % (clean(r["name"]), r["values"][0][0]) for r in item.get("requirements", []))))
    sys.stdout.flush()
    os._exit(0)  # skip the headless Lua teardown


if __name__ == "__main__":
    main()
