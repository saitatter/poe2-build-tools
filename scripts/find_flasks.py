"""Search the trade site for better life/mana flasks and charms, and compare flask numbers with PoB.

Usage: python find_flasks.py [--build "My build"] [--replay]
PoB's DPS does not include flasks, so flasks are compared by what PoB reads from them: amount recovered, duration,
charges and charges per use. Read-only: it only searches. Raw listings are kept in data/flasks.json.
"""
import argparse, json, os, sys, tempfile, time

import config
from listings import clean, mods
from pob_mcp import build_path
from market import Market, MarketError, ROOT, TRADE
from pob_engine import Engine, load_build

RAW = os.path.join(ROOT, "data", "flasks.json")
AMOUNT, MANA_MORE, PER_SECOND = "explicit.stat_700317374", "explicit.stat_1811130680", "explicit.stat_1873752457"
INSTANT_PART, INSTANT, ON_KILL = "explicit.stat_2503377690", "explicit.stat_1526933524", "explicit.stat_828533480"
CHARM_STATS = [PER_SECOND, ON_KILL, "explicit.stat_3196823591", "explicit.stat_2541588185"]

# label -> (category, base type or None, unique name or None, required stats, at least one of)
SEARCHES = [
    ("life: amount + charges/s", "flask.life", "Ultimate Life Flask", None, [(AMOUNT, 50), (PER_SECOND, 0.1)], []),
    ("life: instant", "flask.life", "Ultimate Life Flask", None, [(AMOUNT, 40)], [(INSTANT, None), (INSTANT_PART, 20)]),
    ("mana: amount + charges/s", "flask.mana", "Ultimate Mana Flask", None, [(PER_SECOND, 0.1)],
     [(AMOUNT, 60), (MANA_MORE, 55)]),
    ("mana: instant + charges/s", "flask.mana", "Ultimate Mana Flask", None, [(PER_SECOND, 0.1)],
     [(INSTANT, None), (INSTANT_PART, 20)]),
    ("charm: bleed", "flask.charm", "Staunching Charm", None, [], [(PER_SECOND, 0.1), (ON_KILL, 20)]),
    ("charm: stun", "flask.charm", "Stone Charm", None, [], [(PER_SECOND, 0.1), (ON_KILL, 20)]),
    ("charm: Sanguis Heroum", "flask.charm", "Staunching Charm", "Sanguis Heroum", [], []),
    ("charm: Rite of Passage", "flask.charm", "Golden Charm", "Rite of Passage", [], []),
]


def search(market):
    found = {}
    url = "%s/search/poe2/%s" % (TRADE, market.league.replace(" ", "%20"))
    for label, category, base, name, need, any_of in SEARCHES:
        def stat(i, v):
            return {"id": i, "value": {"min": v}} if v is not None else {"id": i}

        stats = [{"type": "and", "filters": [stat(*s) for s in need]}]
        if any_of:
            stats.append({"type": "count", "value": {"min": 1}, "filters": [stat(*s) for s in any_of]})
        query = {"status": {"option": "securable"}, "type": base, "stats": stats,
                 "filters": {"type_filters": {"filters": {"category": {"option": category}}}}}
        if name:
            query["name"] = name
        try:
            result = market._get(url, {"query": query, "sort": {"price": "asc"}}, policy="search")
            entries = []
            if result["result"]:
                time.sleep(2)
                data = market._get("%s/fetch/%s?query=%s" % (TRADE, ",".join(result["result"][:10]), result["id"]),
                                   policy="fetch")
                entries = [e for e in data["result"] if e]
            found[label] = {"search": result["id"], "total": result.get("total"), "entries": entries}
            print("%-28s %s matches" % (label, result.get("total")), flush=True)
        except MarketError as error:
            print("%s: %s" % (label, error), flush=True)
            if "rate limit" in str(error) or "too many" in str(error):
                break  # nothing more until the site allows it
    return found


def quality(item):
    for prop in item.get("properties", []):
        if "Quality" in clean(prop["name"]) and prop.get("values"):
            return int("".join(c for c in prop["values"][0][0] if c.isdigit()) or 0)
    return 0


def flask_text(item):
    rarity = item.get("rarity", "Normal")
    title = [item["name"], item["baseType"]] if item.get("name") else [item["typeLine"]]
    lines = ["Rarity: " + rarity] + title + ["Quality: %d" % quality(item)]
    implicits = mods(item, "implicitMods")
    lines += ["Implicits: %d" % len(implicits)] + implicits + mods(item, "explicitMods")
    return "\n".join(lines)


LUA = r'''
local file = assert(io.open(ARGS.items, "rb"))
local all = file:read("*a")
file:close()
local function show(label, item)
  local d = item and item.flaskData
  if not d then return end
  out(label, d.lifeTotal or 0, d.manaTotal or 0, d.duration or 0, d.instantPerc or 0, d.chargesUsed or 0,
    d.chargesMax or 0, d.gainMod or 1)
end
for _, name in ipairs({ "Flask 1", "Flask 2" }) do
  local slot = build.itemsTab.slots[name]
  show(name == "Flask 1" and "now_life" or "now_mana", build.itemsTab.items[slot.selItemId])
end
local index = 0
for raw in all:gmatch("[^\30]+") do
  index = index + 1
  local ok, item = pcall(function() return new("Item"):Item(raw) end)
  if ok then show(tostring(index), item) end
end
'''


def numbers(xml, texts):
    folder = tempfile.mkdtemp(prefix="flasks_")
    script, items = os.path.join(folder, "flasks.lua"), os.path.join(folder, "items.txt")
    with open(script, "w", encoding="utf-8") as f:
        f.write(LUA)
    with open(items, "w", encoding="utf-8") as f:
        f.write("\x1e".join(texts))
    text = Engine().run(script, xml, {"items": items.replace("\\", "/")})
    return {p[0]: [float(v) for v in p[1:]] for p in (line.split() for line in text.splitlines())}


def describe(values, mana):
    life, mana_total, duration, instant, used, maximum, gain = values
    return "%.0f %s over %.1fs, %.0f%% instant, %d/%d charges per use, x%.2f charge gain" % (
        mana_total if mana else life, "mana" if mana else "life", duration, instant, used, maximum, gain)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--build", default=config.BUILD)
    parser.add_argument("--replay", action="store_true", help="show data/flasks.json again without searching")
    args = parser.parse_args()
    build = build_path(args.build)
    market = Market()
    if args.replay:
        found = json.load(open(RAW, encoding="utf-8"))
    else:
        found = search(market)
        with open(RAW, "w", encoding="utf-8") as f:
            json.dump(found, f)
    flasks = [e for label, group in found.items() if not label.startswith("charm") for e in group["entries"]]
    values = numbers(load_build(os.path.abspath(build)), [flask_text(e["item"]) for e in flasks])
    print("\nworn life flask: " + describe(values["now_life"], False))
    print("worn mana flask: " + describe(values["now_mana"], True))
    index = {e["id"]: str(n) for n, e in enumerate(flasks, 1)}
    for label, group in found.items():
        print("\n== %s (%s listings) search %s" % (label, group["total"], group["search"]))
        for entry in group["entries"][:6]:
            item, listing = entry["item"], entry["listing"]
            price = listing.get("price") or {}
            print("  %s %s | %s | q%d | seller %s | fee %s | id %s" % (
                price.get("amount"), price.get("currency"), " ".join(filter(None, [item.get("name"), item["typeLine"]])),
                quality(item), listing["account"]["name"], listing.get("fee"), entry["id"][:12]))
            print("      " + "; ".join(mods(item, "explicitMods")))
            if entry["id"] in index and index[entry["id"]] in values:
                print("      " + describe(values[index[entry["id"]]], label.startswith("mana")))
    sys.stdout.flush()
    os._exit(0)  # skip the headless Lua teardown


if __name__ == "__main__":
    main()
