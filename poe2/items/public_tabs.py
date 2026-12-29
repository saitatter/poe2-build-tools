"""Your public stash tabs, read from the trade site: what you list there, with its place and price. Nothing is sent to the game.

Usage: python -m poe2.items.public_tabs ACCOUNT [--open data/stash_open.txt]
Only public tabs can be seen, and only what is listed. Each becomes a tab of stash_map, in data/tabs.
"""
import argparse, functools, json, os, re, time

from poe2.core import cli, config
from poe2.core.pob_engine import INSTALL
from poe2.items import stash_icons, stash_jobs, triage
from poe2.items.items import parse
from poe2.trade.kinds import KINDS
from poe2.trade.listings import mods, quality
from poe2.trade.market import TRADE, Market, RateLimited

PAGE = 10  # listings in one answer of the site
CLASSES = dict({kind.item: kind.item_class for kind in KINDS.values()}, Shield="Shields")
BASE = re.compile(r'itemBases\["([^"]+)"\]\s*=\s*\{\s*type = "([^"]+)"(?:,\s*subType = "([^"]+)")?')
RULE = "\n--------\n"


@functools.lru_cache(maxsize=None)
def bases(folder=INSTALL):
    """{base type: item class as the game writes it}, from Path of Building's data."""
    found = {}
    path = os.path.join(folder, "Data", "Bases")
    for name in os.listdir(path) if os.path.isdir(path) else []:
        with open(os.path.join(path, name), encoding="utf-8") as f:
            for base, kind, sub in BASE.findall(f.read()):
                found[base] = "%s Flasks" % sub if kind == "Flask" and sub in ("Life", "Mana") else CLASSES.get(kind, kind)
    return found


def text_of(entry, known):
    """A listing as the text the game copies. known: bases()"""
    item, price = entry["item"], (entry.get("listing") or {}).get("price")
    shown = {p.get("type"): p["name"] for p in item.get("properties", [])}
    kind = "Stackable Currency" if item.get("frameType") == 5 else known.get(item.get("baseType")) or shown.get(109, "")
    head = ["Item Class: " + kind, "Rarity: " + item.get("rarity", "Currency" if item.get("frameType") == 5 else "Normal")]
    sections = [head + [line for line in (item.get("name"), item.get("typeLine") or item.get("baseType")) if line]]
    stats = ["Stack Size: %s" % item["stackSize"]] if item.get("stackSize") else []
    stats += ["Quality: +%d%%" % quality(item)] if quality(item) else []
    for prop in item.get("properties", []):
        name = re.sub(r"\[(?:[^\]|]*\|)?([^\]]*)\]", r"\1", prop["name"])
        if name in ("Evasion Rating", "Armour", "Energy Shield") and prop.get("values"):
            stats.append("%s: %s" % (name, prop["values"][0][0]))
    sections.append(stats)
    sections.append(["Sockets: " + " ".join("S" for _ in item["sockets"])] if item.get("sockets") else [])
    sections.append(["Item Level: %d" % item["ilvl"]] if item.get("ilvl") else [])
    for field, tag in (("enchantMods", " (enchant)"), ("runeMods", " (rune)"), ("implicitMods", " (implicit)")):
        sections.append([mod + tag for mod in mods(item, field)])
    sections.append([mod + " (fractured)" for mod in mods(item, "fracturedMods")] + mods(item, "explicitMods")
                    + mods(item, "craftedMods") + [mod + " (desecrated)" for mod in mods(item, "desecratedMods")])
    sections.append(["Unidentified"] if item.get("identified") is False else [])
    sections.append(["Corrupted"] if item.get("corrupted") else [])
    sections.append(["Note: %s %g %s" % (price.get("type") or "~price", price["amount"], price["currency"])] if price else [])
    return RULE.join("\n".join(lines) for lines in sections if lines)


def listings(market, account, say=lambda event: None):
    """(what the site shows of this account, how many it says there are). Waits out the limits."""
    def patient(call):
        while True:
            try:
                return call()
            except RateLimited as error:
                say({"phase": "limit", "wait": error.wait})
                time.sleep(error.wait + 1)

    query = {"status": {"option": "any"}, "stats": [{"type": "and", "filters": []}],
             "filters": {"trade_filters": {"filters": {"account": {"input": account}}}}}
    url = "%s/search/poe2/%s" % (TRADE, market.league.replace(" ", "%20"))
    found, ids, total = [], [], 0
    for order in ("asc", "desc"):  # one search names 100 listings; from the other end come 100 more
        result = patient(lambda: market._get(url, {"query": query, "sort": {"price": order}}, policy="search"))
        total = result.get("total", 0)
        new = [i for i in result.get("result", []) if i not in ids]
        ids += new
        for start in range(0, len(new), PAGE):
            say({"phase": "public", "done": len(found), "total": total})
            page = patient(lambda: market._get("%s/fetch/%s?query=%s" % (TRADE, ",".join(new[start:start + PAGE]), result["id"]), policy="fetch"))
            found += [entry for entry in page["result"] if entry]
        if total <= len(ids):
            break
    return found, total


def save(market, open_path, entries, known, get=stash_icons.download, say=lambda event: None):
    """Writes each stash tab as a tab of the window. {name of the tab: number of items}"""
    tabs, pictures = {}, {}
    folder = os.path.join(os.path.dirname(open_path), "tabs")
    for number, entry in enumerate(entries):
        stash = (entry.get("listing") or {}).get("stash") or {}
        name = "public " + ("".join(c for c in str(stash.get("name", "")) if c.isalnum() or c in " -_").strip()[:20] or "tab")
        tabs.setdefault(name, []).append((stash.get("y", 0), stash.get("x", 0), entry["item"].get("h", 1), entry["item"].get("w", 1), text_of(entry, known)))
        say({"phase": "pictures", "done": number, "total": len(entries)})
        picture = stash_icons.item_picture(entry["item"].get("icon", ""), os.path.join(os.path.dirname(open_path), "icons", "items"), get)
        if picture:
            pictures.setdefault(name, {})["%d,%d" % (stash.get("y", 0), stash.get("x", 0))] = os.path.relpath(picture, folder).replace(os.sep, "/")
    os.makedirs(folder, exist_ok=True)
    try:
        rates = {"divine": market.divine(), "chaos": market._rate("chaos")}
    except ValueError:
        rates = {}
    for name, items in tabs.items():
        path = os.path.join(folder, name)
        stash_jobs._write(path + ".icons.json", pictures.get(name, {}))  # "row,column": the picture of the item there
        with open(path + ".txt", "w", encoding="utf-8", newline="\n") as f:
            f.writelines("===== public %d,%d %dx%d =====\n%s\n" % item for item in sorted(items))
        # the listed prices show before anything is searched; prices found earlier are kept
        priced = market._load(path + ".json")
        old = {d["text"] for d in priced.get("items", [])}
        new = [dict(triage.detail(market, None, dict(parse(item[4]), worth=None), None, "", None, 1), state="waiting")
               for item in items if item[4] not in old]
        market._save(path + ".json", {"time": time.time(), "rates": rates, "problem": None, "left": len(new), "items": priced.get("items", []) + new})
    return {name: len(items) for name, items in tabs.items()}


def main():
    options = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    options.add_argument("account", help="Name#1234")
    options.add_argument("--open", default=os.path.join(config.ROOT, "data", "stash_open.txt"))
    args = options.parse_args()

    def say(event):
        print(triage.PROGRESS + json.dumps(event), flush=True)

    def run():
        market = Market(stash_jobs.settings().get("league") or config.LEAGUE)
        entries, total = listings(market, args.account, say)
        tabs = save(market, os.path.abspath(args.open), entries, bases(), say=say)
        say({"phase": "imported", "tabs": tabs, "got": len(entries), "total": total})
        return ""
    cli.run(run)


if __name__ == "__main__":
    main()
