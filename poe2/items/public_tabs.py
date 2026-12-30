"""Your public stash tabs, read from the trade site: what is in them, with its place and price if it has one. Nothing is sent to the game.

Usage: python -m poe2.items.public_tabs ACCOUNT [--open data/stash_open.txt]
Only public tabs can be seen. Each becomes a tab of the app, in data/tabs.
"""
import argparse, functools, json, os, re, time
from concurrent.futures import ThreadPoolExecutor

from poe2.core import cli, config, store
from poe2.core.pob_engine import INSTALL
from poe2.items import affixes, stash_icons, stash_jobs, stash_tab, triage
from poe2.items.items import bare, parse
from poe2.trade.kinds import KINDS
from poe2.trade import sales
from poe2.trade.listings import mods, quality
from poe2.trade.market import TRADE, Market, MarketError, RateLimited

AT_ONCE = 6  # pictures fetched at the same time, from GGG's image server and not the trade site
PAGE = 10  # listings in one answer of the site
CLASSES = dict({kind.item: kind.item_class for kind in KINDS.values()}, Shield="Shields")
# the key is the name in older versions of Path of Building; in newer ones it is an id and the name is the first field
BASE = re.compile(r'itemBases\["([^"]+)"\]\s*=\s*\{\s*(?:name = "([^"]+)",\s*)?type = "([^"]+)"(?:,\s*subType = "([^"]+)")?')
RULE = "\n--------\n"


@functools.lru_cache(maxsize=None)
def bases(folder=INSTALL):
    """{base type: item class as the game writes it}, from Path of Building's data."""
    found = {}
    path = os.path.join(folder, "Data", "Bases")
    for name in os.listdir(path) if os.path.isdir(path) else []:
        with open(os.path.join(path, name), encoding="utf-8") as f:
            for key, name, kind, sub in BASE.findall(f.read()):
                found[name or key] = "%s Flasks" % sub if kind == "Flask" and sub in ("Life", "Mana") else CLASSES.get(kind, kind)
    return found


def class_of(kind):
    """The item class for the kind of item the site names, which is written like Path of Building's."""
    return CLASSES.get(kind, kind)


def plain(text):
    """Without the links of the site: "[Mace|Two Hand Mace]" is "Two Hand Mace"."""
    return re.sub(r"\[(?:[^\]|]*\|)?([^\]]*)\]", r"\1", text)


def text_of(entry, known):
    """A listing as the text the game copies. known: bases()"""
    item, price = entry["item"], (entry.get("listing") or {}).get("price")
    shown = {p.get("type"): p["name"] for p in item.get("properties", [])}
    kind = "Stackable Currency" if item.get("frameType") == 5 else known.get(item.get("baseType")) or class_of(plain(shown.get(109, "")))
    head = ["Item Class: " + kind, "Rarity: " + item.get("rarity", "Currency" if item.get("frameType") == 5 else "Normal")]
    sections = [head + [line for line in (item.get("name"), item.get("typeLine") or item.get("baseType")) if line]]
    stats = ["Stack Size: %s" % item["stackSize"]] if item.get("stackSize") else []
    stats += ["Quality: +%d%%" % quality(item)] if quality(item) else []
    for prop in item.get("properties", []):
        name = plain(prop["name"])
        if name in ("Evasion Rating", "Armour", "Energy Shield") and prop.get("values"):
            stats.append("%s: %s" % (name, prop["values"][0][0]))
    sections.append(stats)
    sections.append(["Sockets: " + " ".join("S" for _ in item["sockets"])] if item.get("sockets") else [])
    sections.append(["Item Level: %d" % item["ilvl"]] if item.get("ilvl") else [])
    for field, tag in (("enchantMods", " (enchant)"), ("runeMods", " (rune)"), ("implicitMods", " (implicit)")):
        sections.append([mod + tag for mod in mods(item, field)])
    marks = [next((" (%s)" % kind for kind in ("fractured", "desecrated", "crafted") if isinstance(m, dict) and (m.get("flags") or {}).get(kind)), "")
             for m in item.get("explicitMods") or []]
    sections.append([mod + " (fractured)" for mod in mods(item, "fracturedMods")] + [mod + mark for mod, mark in zip(mods(item, "explicitMods"), marks)]
                    + mods(item, "craftedMods") + [mod + " (desecrated)" for mod in mods(item, "desecratedMods")])
    sections.append(["Unidentified"] if item.get("identified") is False else [])
    sections.append(["Corrupted"] if item.get("corrupted") else [])
    sections.append(["Note: %s %g %s" % (price.get("type") or "~price", price["amount"], price["currency"])] if price else [])
    return RULE.join("\n".join(lines) for lines in sections if lines)


def listings(market, account, say=lambda event: None, seen=None, got=lambda entries: None):
    """(what the site shows of this account, how many it says there are). Waits out the limits.
    seen: {listing id: [when it was read, its price]}, filled in here. The listings not in it are read first, then those read
    longest ago, so that what is new shows soon and a stopped import goes on where it was. got: the listings of each answer."""
    seen = {} if seen is None else seen
    def patient(call):
        while True:
            try:
                return call()
            except RateLimited as error:
                say({"phase": "limit", "wait": error.wait})
                time.sleep(error.wait + 1)

    url = "%s/search/poe2/%s" % (TRADE, market.league.replace(" ", "%20"))
    ids, total, last = {}, 0, None  # ids: a dict keeps the order and drops what two searches both name

    def search(levels=None, order=("price", "asc")):
        nonlocal last
        # without "sale_type" the site shows only what has a price
        query = {"status": {"option": "any"}, "stats": [{"type": "and", "filters": []}],
                 "filters": {"trade_filters": {"filters": {"account": {"input": account}, "sale_type": {"option": "any"}}}}}
        if levels:
            query["filters"]["type_filters"] = {"filters": {"ilvl": {"min": levels[0], "max": levels[1]}}}
        result = patient(lambda: market.get(url, {"query": query, "sort": {order[0]: order[1]}}, policy="search"))
        ids.update(dict.fromkeys(result.get("result", [])))
        last = result.get("id") or last
        say({"phase": "listing", "done": len(ids), "total": max(total, result.get("total", 0))})
        return result.get("total", 0), len(result.get("result", []))

    def narrow(low, high):
        """A search names only so many listings: the item levels are halved until each half fits."""
        count, named = search((low, high))
        if count <= named:
            return
        if low < high:
            middle = (low + high) // 2
            narrow(low, middle)
            narrow(middle + 1, high)
        else:  # one item level with more than fit: from other ends
            for order in (("price", "desc"), ("indexed", "asc"), ("indexed", "desc")):
                search((low, high), order)

    total, named = search()
    if total > named:
        narrow(1, 100)
        for order in (("price", "desc"), ("indexed", "asc"), ("indexed", "desc")):  # what has no item level, as currency
            if len(ids) >= total:
                break
            search(None, order)
    found, wanted = {}, sorted(ids, key=lambda i: seen.get(i, [0])[0])  # never read: 0, so first
    for start in range(0, len(wanted), PAGE):
        say({"phase": "public", "done": len(found), "total": len(wanted)})
        asked = wanted[start:start + PAGE]
        page = patient(lambda asked=asked: market.get("%s/fetch/%s?query=%s" % (TRADE, ",".join(asked), last), policy="fetch"))
        for name, entry in zip(asked, page["result"]):  # in the order asked; null for one that is gone by now
            if entry:
                found[name] = entry
                seen[name] = [time.time(), (entry.get("listing") or {}).get("price")]
        got([entry for entry in page["result"] if entry])
    return [found[i] for i in ids if i in found], max(total, len(wanted))


def fetch_pictures(addresses, folder, get, say):
    """{address: file or None}. Those that are there already are not fetched again."""
    addresses, found = sorted(addresses), {}
    with ThreadPoolExecutor(AT_ONCE) as pool:
        for number, (address, path) in enumerate(zip(addresses, pool.map(lambda a: stash_icons.item_picture(a, folder, get), addresses))):
            found[address] = path
            say({"phase": "pictures", "done": number + 1, "total": len(addresses)})
    return found


def tab_name(entry):
    stash = (entry.get("listing") or {}).get("stash") or {}
    return "public " + ("".join(c for c in str(stash.get("name", "")) if c.isalnum() or c in " -_").strip()[:20] or "tab")


def changes(open_path, entries, known):
    """(the items that are not in the public tabs any more, public tabs that the site no longer shows). Ask before save().
    What left is kept until the user says whether it was sold (stash_tab.left_file); what is there again is taken off that list."""
    same = stash_tab.same_item
    now = {same(parse(text_of(entry, known))) for entry in entries}
    shown, left, missing = {tab_name(entry) for entry in entries}, [], []
    for name, (path, prices) in stash_jobs.tabs(open_path).items():
        if name.startswith("public "):
            if name not in shown:
                missing.append(name)
                continue
            rates = store.load(prices).get("rates", {})
            for item in (parse(row[4]) for row in stash_tab.read_scan(path)):
                if same(item) not in now:
                    left.append({"title": item["title"], "text": item["text"], "tab": name, "asked": stash_tab.noted(item["note"], rates), "time": time.time()})
    file = stash_tab.left_file(open_path)
    waiting = [e for e in store.load(file).get("items", []) if same(parse(e["text"])) not in now]
    known = {same(parse(e["text"])) for e in waiting}
    store.save(file, {"items": waiting + [e for e in left if same(parse(e["text"])) not in known]})
    return left, missing


def save(market, open_path, entries, known, get=stash_icons.download, say=lambda event: None, partial=False):
    """Writes each stash tab as a tab of the window. {name of the tab: number of items}
    partial: the entries are only some of what is there, so they are added to the tabs and nothing is taken away."""
    tabs, pictures = {}, {}
    folder = os.path.join(os.path.dirname(open_path), "tabs")
    art = fetch_pictures({entry["item"].get("icon", "") for entry in entries}, os.path.join(os.path.dirname(open_path), "icons", "items"), get, say)
    for entry in entries:
        stash = (entry.get("listing") or {}).get("stash") or {}
        name = tab_name(entry)
        tabs.setdefault(name, []).append((stash.get("y", 0), stash.get("x", 0), entry["item"].get("h", 1), entry["item"].get("w", 1), text_of(entry, known)))
        picture = art[entry["item"].get("icon", "")]
        if picture:
            pictures.setdefault(name, {})["%d,%d" % (stash.get("y", 0), stash.get("x", 0))] = os.path.relpath(picture, folder).replace(os.sep, "/")
    os.makedirs(folder, exist_ok=True)
    sent = {text_of(entry, known): entry["item"] for entry in entries}
    affixes.keep(open_path, sent, partial)
    sales.keep_items(market.league, open_path, sent)
    try:
        rates = {"divine": market.divine(), "chaos": market.rate("chaos")}
    except MarketError:
        rates = {}
    same = stash_tab.same_item
    elsewhere = {}  # {tab: the items that are in the other public tabs or left this one}
    if partial:
        files = {name: path for name, (path, _) in stash_jobs.tabs(open_path).items() if name.startswith("public ")}
        have = {name: {same(parse(row[4])) for row in stash_tab.read_scan(path)} for name, path in files.items()}
        elsewhere = {name: set().union(*[items for other, items in have.items() if other != name]) for name in tabs}
    for name, items in tabs.items():
        path = os.path.join(folder, name)
        if partial:
            added = stash_tab.add(path + ".txt", sorted(items), elsewhere[name])
            drawn = {"%d,%d" % cell: pictures.get(name, {}).get("%d,%d" % cell) for cell in added}
            store.save(path + ".icons", dict(store.load(path + ".icons"), **{k: v for k, v in drawn.items() if v}))
            items = tabs[name] = stash_tab.read_scan(path + ".txt")
        else:
            store.save(path + ".icons", pictures.get(name, {}))  # "row,column": the picture of the item there
            with open(path + ".txt", "w", encoding="utf-8", newline="\n") as f:
                f.writelines("===== public %d,%d %dx%d =====\n%s\n" % item for item in sorted(items))
        # the listed prices show before anything is searched; prices found earlier are kept
        priced = store.load(path)
        here = {bare(item[4]) for item in items}
        now = {same(parse(text)): text for text in here}
        for old in priced.get("items", []):  # an older version did not mark what is fractured, desecrated or crafted
            text = now.get(same(parse(old["text"])))
            if text and bare(old["text"]) not in here and parse(text)["mods"]:
                old.update(text=text, craft=None)
        kept = [d for d in priced.get("items", []) if bare(d["text"]) in here]
        old = {bare(d["text"]) for d in kept}
        new = [dict(triage.detail(market, None, dict(parse(item[4]), worth=None), None, "", None, 1), state="waiting")
               for item in items if bare(item[4]) not in old]
        store.save(path, {"time": time.time(), "rates": rates, "problem": None, "left": sum(d.get("state") != "done" for d in kept + new), "items": kept + new})
    return {name: len(items) for name, items in tabs.items()}


def main():
    options = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    options.add_argument("account", help="Name#1234")
    options.add_argument("--open", default=os.path.join(config.ROOT, "data", "stash_open.txt"))
    options.add_argument("--keep-away", action="store_true", help="for the app: do not bring back tabs that were taken away in the window")
    args = options.parse_args()

    def say(event):
        print(triage.PROGRESS + json.dumps(event), flush=True)

    def run():
        market = Market(stash_jobs.settings().get("league") or config.LEAGUE)
        market.on_wait = lambda seconds: seconds > 3 and say({"phase": "limit", "wait": seconds})
        path = os.path.abspath(args.open)
        file = os.path.join(os.path.dirname(path), "listings_seen")
        seen = store.load(file)
        before = dict(seen)
        away = stash_jobs.removed_tabs(path) if args.keep_away else ()
        wanted = lambda found: [entry for entry in found if tab_name(entry) not in away]

        def got(page):
            try:
                store.save(file, seen)
                save(market, path, wanted(page), bases(), partial=True)
                say({"phase": "saved"})
            except (OSError, MarketError) as error:  # the window holds a file: the next answer or the end writes it
                print("not shown yet: %s" % error, flush=True)

        entries, total = listings(market, args.account, say, seen, got)
        repriced = sum(before[i][1] != seen[i][1] for i in before if i in seen)
        # only a complete answer can say what is gone
        left, missing = changes(path, entries, bases()) if entries and len(entries) >= total else ([], [])
        tabs = save(market, path, wanted(entries), bases(), say=say)
        store.save(os.path.join(os.path.dirname(path), "imported"), {"time": time.time()})
        say({"phase": "imported", "tabs": tabs, "got": len(entries), "total": total, "left": [e["title"] for e in left], "missing": missing, "repriced": repriced})
        return ""
    cli.run(run)


if __name__ == "__main__":
    main()
