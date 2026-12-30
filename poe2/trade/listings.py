"""Trade site listings: run searches, download the results, turn a listing into text Path of Building can read."""
import json, re, sys, time, urllib.parse

from poe2.trade.market import MarketError, RateLimited, TRADE


def search(market, queries, log=sys.stderr, failed=None, most=20, left=None):
    """queries: (label, query, sort); the first "most" results of each are downloaded, 10 per request. Returns {listing id: entry}; entry["search"] is the search it came from.

    Labels of searches that did not finish are added to the list "failed", and to "left" those that only the limit stopped. After a refusal nothing is sent until the wait
    is over; if that is longer than market.patience allows, the search stops."""
    found = {}
    url = "%s/search/poe2/%s" % (TRADE, urllib.parse.quote(market.league))
    waiting = list(queries)
    while waiting:
        label, query, sort = waiting[0]
        try:
            result = market.get(url, {"query": query, "sort": sort}, policy="search")
            ids = [i for i in result["result"][:most] if i not in found]
            for start in range(0, len(ids), 10):
                data = market.get("%s/fetch/%s?query=%s" % (TRADE, ",".join(ids[start:start + 10]), result["id"]),
                                   policy="fetch")
                for entry in data["result"]:
                    if entry:
                        entry["search"] = result["id"]
                        found[entry["id"]] = entry
            print("%-28s %s matches" % (label, result.get("total")), file=log, flush=True)
        except RateLimited as error:
            print("%s: %s" % (label, error), file=log, flush=True)
            if error.wait + 5 > market.patience:
                if failed is not None:
                    failed += [q[0] for q in waiting]
                if left is not None:
                    left += [q[0] for q in waiting]
                break
            print("waiting, then going on with this search", file=log, flush=True)
            market.patience -= error.wait + 5
            time.sleep(error.wait + 5)
            continue
        except MarketError as error:
            print("%s: %s" % (label, error), file=log, flush=True)
            if failed is not None:
                failed.append(label)
        waiting.pop(0)
    return found


def link(market, search_id):
    return "https://www.pathofexile.com/trade2/search/poe2/%s/%s" % (urllib.parse.quote(market.league), search_id)


def query_link(market, query, sort):
    """A page that runs this search in the browser. The query travels in the address, so making it costs no request."""
    text = json.dumps({"query": query, "sort": sort}, separators=(",", ":"))
    return "https://www.pathofexile.com/trade2/search/poe2/%s?q=%s" % (
        urllib.parse.quote(market.league), urllib.parse.quote(text))


def item_link(market, entry):
    """A page that shows only this listing."""
    item = entry["item"]
    query = {"status": {"option": "securable"}, "type": item.get("baseType") or item["typeLine"],
             "stats": [{"type": "and", "filters": []}],
             "filters": {"trade_filters": {"filters": {"account": {"input": entry["listing"]["account"]["name"]}}}}}
    if item.get("name"):  # "name" only accepts uniques; rare names are free text
        query["name" if item.get("rarity") == "Unique" else "term"] = item["name"]
    return query_link(market, query, {"price": "asc"})


def clean(text):
    """Trade markup "[Physical|Physical] Damage" -> "Physical Damage"."""
    return re.sub(r"\[(?:[^\]|]*\|)?([^\]]*)\]", r"\1", text)


def mods(item, field):
    return [clean(m if isinstance(m, str) else m.get("description", "")) for m in item.get(field, [])]


def modifiers(item):
    """The modifiers that were rolled or crafted on a listing, without base, runes and enchantment."""
    return [m for field in ("fracturedMods", "explicitMods", "craftedMods", "desecratedMods") for m in mods(item, field)]


def drawbacks(item):
    """Modifiers that make an item worse in play while PoB counts nothing for them."""
    return [m + ", which PoB ignores" for field in ("implicitMods", "explicitMods") for m in mods(item, field) if "reduced Projectile Range" in m]


def quality(item):
    for prop in item.get("properties", []):
        if "Quality" in clean(prop["name"]) and prop.get("values"):
            return int(re.sub(r"\D", "", prop["values"][0][0]) or 0)
    return 0


def summary(entry):
    """A listing in one line: price, name, quality, damage or defences as the site counts them, modifiers."""
    item, price, known = entry["item"], entry["listing"]["price"], entry["item"].get("extended") or {}
    numbers = ["%s %.0f" % (name, known[key]) for key, name in (("dps", "DPS"), ("es", "energy shield"), ("ev", "evasion"), ("ar", "armour")) if known.get(key)]
    texts = [m for field in ("implicitMods", "fracturedMods", "explicitMods", "craftedMods", "desecratedMods") for m in mods(item, field)]
    return "  %g %s | %s | quality %d%s | %s%s" % (price["amount"], price["currency"], " ".join(filter(None, [item.get("name"), item["typeLine"]])), quality(item),
                                                 "".join(" | " + n for n in numbers), "; ".join(texts), " | corrupted" if item.get("corrupted") else "")


def pob_text(item, named=False):
    """The listing as item text for PoB. named=True also gives the sockets and the names of the augments, so that they can be
    replaced; without it PoB only gets their modifiers."""
    rarity = item.get("rarity", "Rare")
    lines = ["Rarity: " + rarity, item.get("name") or item["typeLine"], item.get("baseType") or item["typeLine"],
             "Quality: %d" % quality(item), "Item Level: %s" % item.get("ilvl", 80)]
    if named and item.get("sockets"):
        lines.append("Sockets: " + " ".join("S" for _ in item["sockets"]))
        inside = {s.get("socket", n): s.get("baseType") or s.get("typeLine") for n, s in enumerate(item.get("socketedItems", []))}
        lines += ["Rune: " + (inside.get(n) or "None") for n in range(len(item["sockets"]))]
    lines += ["Limited to: " + p["values"][0][0] for p in item.get("properties", []) if clean(p["name"]) == "Limited to" and p.get("values")]
    implicits = (["{enchant}" + m for m in mods(item, "enchantMods")] +
                 ["{enchant}{rune}" + m for m in mods(item, "runeMods")] + mods(item, "implicitMods"))
    lines.append("Implicits: %d" % len(implicits))
    lines += implicits
    for field, tag in (("fracturedMods", "{fractured}"), ("explicitMods", ""), ("craftedMods", "{crafted}"),
                       ("desecratedMods", "{desecrated}")):
        lines += [tag + m for m in mods(item, field)]
    if item.get("corrupted"):
        lines.append("Corrupted")
    return "\n".join(lines)
