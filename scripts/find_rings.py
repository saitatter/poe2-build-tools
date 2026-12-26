"""Search the official trade site for rings and rank single swaps and pairs with Path of Building.

Usage: python find_rings.py [--build "My build"] [--level 70] [--min-dex N] [--replay]
A swap only counts if the capped elemental resistances stay where they are and attributes are still met.
Read-only: it only searches. Raw listings are kept in data/rings.json.
"""
import argparse, json, os, sys, tempfile
import xml.etree.ElementTree as ET

import config
from listings import mods, pob_text, search
from market import Market, ROOT
from pob_engine import Engine, load_build

RAW = os.path.join(ROOT, "data", "rings.json")
PHYS = "explicit.stat_3032590688"
LIGHTNING = "explicit.stat_1754445556"
LIFE = "pseudo.pseudo_total_life"
RES = "pseudo.pseudo_total_elemental_resistance"
SKILLS = ["Lightning Arrow", "Bow Shot"]


def queries(level):
    def query(need, any_of=None, price=None, base=None):
        filters = {"type_filters": {"filters": {"category": {"option": "accessory.ring"}}},
                   "req_filters": {"filters": {"lvl": {"max": level}}}}
        if price:
            filters["trade_filters"] = {"filters": {"price": {"max": price}}}
        stats = [{"type": "and", "filters": [{"id": i, "value": {"min": v}} for i, v in need]}]
        if any_of:
            stats.append({"type": "count", "value": {"min": 1},
                          "filters": [{"id": i, "value": {"min": v}} for i, v in any_of]})
        q = {"status": {"option": "securable"}, "filters": filters, "stats": stats}
        if base:
            q["type"] = base
        return q

    cheap, lightning = {"price": "asc"}, {"stat." + LIGHTNING: "desc"}
    either = [(PHYS, 5), (LIGHTNING, 15)]
    return [
        ("phys+lightning+res", query([(PHYS, 5), (LIGHTNING, 15), (RES, 50)]), cheap),
        ("phys+lightning+life", query([(PHYS, 5), (LIGHTNING, 15), (LIFE, 40)]), cheap),
        ("lightning+life+res", query([(LIGHTNING, 15), (LIFE, 40), (RES, 60)]), cheap),
        ("phys+life+res", query([(PHYS, 5), (LIFE, 40), (RES, 60)]), cheap),
        ("breach ring", query([(LIFE, 40), (RES, 40)], either, base="Breach Ring"), cheap),
        ("lightning+high res", query([(LIGHTNING, 20), (RES, 80)]), cheap),
        ("best lightning <= 50 ex", query([(PHYS, 4), (RES, 40)], price=50), lightning),
        ("best lightning <= 400 ex", query([(RES, 40), (LIFE, 50)], either, price=400), lightning),
        ("best lightning <= 2000 ex", query([(PHYS, 7), (LIGHTNING, 25)], price=2000), lightning),
    ]


LUA = r'''
prepare()
local file = assert(io.open(ARGS.items, "rb"))
local all = file:read("*a")
file:close()
local items, index = {}, 0
for raw in all:gmatch("[^\30]+") do
  index = index + 1
  local ok, item = pcall(function() return new("Item"):Item(raw) end)
  if ok and item and item.base then build.itemsTab:AddItem(item, true); items[index] = item.id end
end
local slots = { build.itemsTab.slots["Ring 1"], build.itemsTab.slots["Ring 2"] }
local worn = { slots[1].selItemId, slots[2].selItemId }
local function measure()
  build.buildFlag = true
  local o = recalc()
  local short = math.max(0, math.max(o.ReqDex or 0, tonumber(ARGS.mindex) or 0) - (o.Dex or 0))
    + math.max(0, (o.ReqStr or 0) - (o.Str or 0)) + math.max(0, (o.ReqInt or 0) - (o.Int or 0))
  return string.format("%.1f\t%.1f\t%d\t%d\t%d\t%d\t%d\t%.0f\t%.0f\t%.0f", o.CombinedDPS or 0, o.TotalEHP or 0,
    o.FireResist or 0, o.ColdResist or 0, o.LightningResist or 0, o.ChaosResist or 0, short, o.Life or 0,
    o.Dex or 0, o.ManaUnreserved or 0)
end
for n = 1, 2 do
  local item = build.itemsTab.items[worn[n]]
  out("worn", n, item and item.title or "nothing")
end
for pair in ARGS.pairs:gmatch("[^,]+") do
  local a, b = pair:match("(%d+)%-(%d+)")
  local ids = { tonumber(a), tonumber(b) }
  local ok = true
  for n = 1, 2 do
    local id = ids[n] == 0 and worn[n] or items[ids[n]]
    if id then slots[n]:SetSelItemId(id) else ok = false end
  end
  if ok then out(pair, measure()) end
end
'''


def evaluate(xml, texts, combos, min_dex, engine, folder):
    """combo (i, j; 0 = keep the worn ring) -> {skill: [dps, ehp, fire, cold, light, chaos, short, life, dex, mana]}."""
    script, items = os.path.join(folder, "rings.lua"), os.path.join(folder, "items.txt")
    with open(script, "w", encoding="utf-8") as f:
        f.write(LUA)
    with open(items, "w", encoding="utf-8") as f:
        f.write("\x1e".join(texts))
    results, worn = {}, []
    for skill in SKILLS:
        text = engine.run(script, xml, {
            "items": items.replace("\\", "/"), "skill": skill, "off": "Barrage", "boss": "Pinnacle",
            "mindex": str(min_dex), "pairs": ",".join("%d-%d" % c for c in combos)})
        for line in text.splitlines():
            parts = line.split("\t") if "\t" in line else line.split(" ")
            if line.startswith("worn"):
                worn.append(line.split(" ", 2)[2])
                continue
            head, first = parts[0].split(" ")
            a, b = map(int, head.split("-"))
            results.setdefault((a, b), {})[skill] = [float(first)] + [float(p) for p in parts[1:]]
    return results, worn[:2]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", default=config.BUILD)
    parser.add_argument("--level", type=int, help="default: the character's level")
    parser.add_argument("--min-dex", type=int, default=0)
    parser.add_argument("--replay", action="store_true", help="re-rank data/rings.json without searching")
    args = parser.parse_args()
    build = args.build if os.path.isfile(args.build) else os.path.join(config.BUILDS, args.build + ".xml")
    build = os.path.abspath(build)
    level = args.level or int(ET.fromstring(load_build(build)).find("Build").get("level"))
    market = Market()
    if args.replay:
        listings = json.load(open(RAW, encoding="utf-8"))
    else:
        listings = search(market, queries(level))
        with open(RAW, "w", encoding="utf-8") as f:
            json.dump(listings, f)
    entries = [e for e in listings.values() if e["listing"].get("price")
               and market._rate(e["listing"]["price"]["currency"])]
    price = [0.0] + [e["listing"]["price"]["amount"] * market._rate(e["listing"]["price"]["currency"])
                     for e in entries]
    texts = [pob_text(e["item"]) for e in entries]
    xml, engine, folder = load_build(build), Engine(), tempfile.mkdtemp(prefix="rings_")

    n = len(entries)
    singles = [(0, 0)] + [(i, 0) for i in range(1, n + 1)] + [(0, i) for i in range(1, n + 1)]
    results, worn = evaluate(xml, texts, singles, args.min_dex, engine, folder)
    now = results[(0, 0)]
    base = now[SKILLS[0]]
    print("worn: %s + %s | LA %.0f, Bow Shot %.0f, res %d/%d/%d chaos %d, life %d, dex %d" % (
        worn[0], worn[1], base[0], now[SKILLS[1]][0], base[2], base[3], base[4], base[5], base[7], base[8]))

    def rate(combo):
        r = results[combo]
        a = r[SKILLS[0]]
        gains = [(r[s][0] / now[s][0] - 1) * 100 for s in SKILLS]
        ehp = (a[1] / base[1] - 1) * 100
        lost = sum(max(0, base[k] - a[k]) for k in (2, 3, 4))
        return gains, ehp, lost, a[6]

    def score(combo):
        gains, ehp, _, _ = rate(combo)
        return sum(gains) / 2 + 0.5 * ehp

    def promise(i):
        best = max((i, 0), (0, i), key=lambda c: score(c) - rate(c)[2] * 0.2)
        return score(best) - rate(best)[2] * 0.2

    top = sorted(range(1, n + 1), key=promise, reverse=True)[:40]
    pairs = [(a, b) for x, a in enumerate(top) for b in top[x + 1:]]
    more, _ = evaluate(xml, texts, pairs, args.min_dex, engine, folder)
    results.update(more)

    valid = []
    for combo in results:
        if combo == (0, 0):
            continue
        gains, ehp, lost, short = rate(combo)
        if lost == 0 and short <= base[6] and min(gains) > 3 and ehp > -5:
            valid.append((price[combo[0]] + price[combo[1]], score(combo), combo))
    print("%d listings, %d valid swaps" % (n, len(valid)))

    shown = []
    for label, limit, count in (("one ring", 60, 1), ("one ring", 500, 1), ("two rings", 100, 2),
                                ("two rings", 500, 2), ("two rings", 2500, 2)):
        options = [v for v in valid if v[0] <= limit and sum(1 for i in v[2] if i) == count]
        if not options:
            print("\n== %s up to %d ex: nothing keeps resistances and adds damage" % (label, limit))
            continue
        total, _, combo = max(options, key=lambda v: v[1])
        if combo in shown:
            continue
        shown.append(combo)
        gains, ehp, _, _ = rate(combo)
        a = results[combo][SKILLS[0]]
        print("\n== %s up to %d ex: ~%.0f ex | LA %+.0f%%, Bow Shot %+.0f%%, EHP %+.0f%% | "
              "res %d/%d/%d chaos %d, life %d, dex %d" % (label, limit, total, gains[0], gains[1], ehp,
                                                          a[2], a[3], a[4], a[5], a[7], a[8]))
        for slot, i in enumerate(combo):
            if not i:
                print("  slot %d: keep %s" % (slot + 1, worn[slot]))
                continue
            entry = entries[i - 1]
            item, listing = entry["item"], entry["listing"]
            print("  slot %d (instead of %s): %s, %s | %g %s | fee %s | seller %s | id %s | search %s" % (
                slot + 1, worn[slot], item.get("name"), item.get("typeLine"), listing["price"]["amount"],
                listing["price"]["currency"], listing.get("fee"), listing["account"]["name"], entry["id"][:12],
                entry["search"]))
            for field in ("implicitMods", "fracturedMods", "explicitMods", "desecratedMods", "enchantMods"):
                for mod in mods(item, field):
                    print("      %s%s" % ("(%s) " % field[:-4] if field != "explicitMods" else "", mod))
            if item.get("corrupted"):
                print("      corrupted")
    sys.stdout.flush()
    os._exit(0)  # skip the headless Lua teardown


if __name__ == "__main__":
    main()
