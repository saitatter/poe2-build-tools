"""Offline tests of the request pacing in market.py; nothing is sent. Usage: python test_market.py"""
import os, subprocess, sys, tempfile, time

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from poe2.core import store
from poe2.trade import market, site, worth
from poe2.trade.market import Market, MarketError

if len(sys.argv) > 1:  # a helper process that books requests at the same time as others
    site.RATE, site.GAP = sys.argv[1], {}
    site.TOTAL = 100000
    worker = Market()
    worker.rules = {"search": [(100000, 60)]}
    for _ in range(100):
        worker._pace("search")
    sys.exit()

folder = tempfile.mkdtemp()
for part, name in ((site, "RATE"), (site, "SITE"), (site, "LOG"), (market, "CACHE"), (worth, "LISTINGS"), (worth, "MODEL")):
    setattr(part, name, os.path.join(folder, name))
failures = []


def check(label, condition):
    print(("PASS " if condition else "FAIL ") + label)
    if not condition:
        failures.append(label)


def refused(call):
    try:
        call()
    except MarketError:
        return True
    return False


def headers(state):
    return {"X-Rate-Limit-Ip": "5:10:60,30:300:1800", "X-Rate-Limit-Ip-State": state}


first, second = Market(), Market()
check("the first search does not wait", first._wait("search") == 0)
clock, now = time.time, time.time()
site.time.time = lambda: now  # stands still: a busy computer may need more than a second for these lines
first._pace("search")
second._reload_rate()
second.rules = {"search": [(5, 10)]}  # what the site announces
check("the first few follow each other quickly, also from another program", second._wait("search") == 2)
second.history["data"] = [now - 200 + n for n in range(7)]
check("after that a search keeps the 12 s gap", second._wait("search") == 12)
second.history["data"] = []
second.blocked = now - 60
check("so it does soon after a refusal", second._wait("search") == 12)
second.blocked = 0
site.time.time = clock
first.history["data"] = [now - 100 + n for n in range(7)]
with store.transaction(site.RATE):
    first._save_rate()
first.until = time.time() + 5
before = len(first.history["search"])
check("a request that would come too late is not waited for", refused(lambda: first._pace("search")) and len(first.history["search"]) == before)
first.until = None
first.history["data"] = []
with store.transaction(site.RATE):
    first._save_rate()
check("downloads have their own shorter gap", second._wait("fetch") == 0)

first._note(headers("1:10:0,29:300:0"), "search")
third = Market()
check("a nearly full limit used by the browser is waited out", third._wait("search") > 200)
check("a penalty in the reply stops us", refused(lambda: first._note(headers("1:10:0,31:300:600"), "search")))
check("every program sees the refusal", refused(lambda: Market()._pace("fetch")))
refused(lambda: second._block(5, "search"))
check("a short refusal does not shorten a long one", Market().blocked > time.time() + 500)
check("refusals are logged", len(store.entries(site.LOG)) == 2)

calm = Market()
calm.blocked, now = 0, time.time()
calm.history = {"search": [now - 200 + n for n in range(7)], "fetch": [now - 100 + n for n in range(7)]}
calm.rules = calm.others = {}
check("14 requests of all kinds in 5 minutes are fine", calm._wait("data") == 0)
calm.history["exchange"] = [now - 50]
check("the 15th fills the shared limit", 95 < calm._wait("data") < 101)
calm.history = {"search": [now - 200 + n for n in range(8)]}
check("8 are fine in calm times", calm._wait("data") == 0)
calm.blocked = now - 60
check("but not soon after a refusal", 90 < calm._wait("data") < 101)

tick = Market()
tick.blocked, tick.rules, tick.others, tick.history = 0, {"search": [(1000, 10)]}, {}, {}
clock, site.GAP, site.TOTAL, site.time.time = time.time, {}, 1000, lambda: now + 1000
for _ in range(3):
    tick._pace("search")
tick._reload_rate()
site.time.time, site.TOTAL = clock, 15
check("requests in the same clock tick are all counted", sum(t >= now + 1000 for t in tick.history["search"]) == 3)

both = {"X-Rate-Limit-Rules": "Account,Ip", "X-Rate-Limit-Account": "3:5:60", "X-Rate-Limit-Account-State": "2:5:0",
        "X-Rate-Limit-Ip": "5:10:60", "X-Rate-Limit-Ip-State": "1:10:0"}


class FakeLogin:
    sent, status = 0, 200

    def send(self, url, body):
        self.sent += 1
        return self.status, dict(both, **{"Retry-After": "700"}), b'{"ok": 1}'


logged = Market()
logged.blocked, logged.history, logged.others = 0, {}, {}
store.remove(site.RATE)
logged.login = FakeLogin()
check("a login sends the search", logged.get("https://x/search", {"a": 1}, policy="search") == {"ok": 1})
check("the account's limits count next to the IP's", logged.rules["search"] == [(3, 5), (5, 10)]
      and logged.others["search"]["5"][1] == 1)
logged.login.status = 429
logged.history = {}
check("a refusal of the account blocks everything", refused(lambda: logged.get("https://x/fetch", policy="fetch"))
      and logged.blocked > time.time() + 600)

loads = []
for _ in range(2):
    Market().cached("x", 1, lambda: loads.append(1) or {"a": 1})
check("slow data is downloaded once", len(loads) == 1)

sent = []


def refuse(url, body=None, policy=None):
    sent.append(policy)
    raise MarketError("HTTP 400")


for _ in range(3):  # three programs, or one that prices many items
    asking = Market()
    asking._ids, asking._ninja, asking.get = {"divine orb": "divine"}, {"divine orb": 300.0}, refuse
    prices = [asking.divine() for _ in range(4)]
check("what poe.ninja has needs no request", sent == [] and prices == [300.0] * 4)
asking._ninja = {}
check("what it lacks is asked once, also when the site refuses", refused(asking.divine) and refused(asking.divine) and sent == ["exchange"])
kept = store.entries(site.SITE)
kept["official %s divine orb" % asking.league]["time"] -= 3601
store.put(site.SITE, kept)
refused(asking.divine)
check("an hour later it is asked again", len(sent) == 2)
kept["official %s divine orb" % asking.league]["value"] = {"failed": "HTTP 401 from the site: Unauthorized"}
store.put(site.SITE, kept)
check("but not when it wants a login, and that is no failure", asking.value("Divine Orb") == (None, None) and len(sent) == 2)


def closed(url, body=None, policy=None):
    sent.append(policy)
    raise MarketError("HTTP 401 from the site: Unauthorized")


asking.get, asking._ids = closed, {"this omen": "a", "that omen": "b"}
check("then nothing else is asked there for a day", asking.value("This Omen") == asking.value("That Omen") == (None, None) and len(sent) == 3)
first._uniques = {"name|base": [70.0, 12], "cheap|base": [0.9, 10000]}
item = {"rarity": "Unique", "name": "Name", "base": "Base", "text": "u", "class": "Belts"}
from poe2.trade import search_item
first._ninja = {"divine orb": 300.0, "orb of chance": 2.0}
said = search_item.prices(first, "divine orb, name, nothing like it").split("\n")
check("prices knows orbs and uniques, and says where else to look", said[0] == "divine orb: 300 ex" and said[1].startswith("name, base: ~70 ex, unique")
      and "search_item" in said[2])
first._ninja = None
check("uniques are priced without the trade site", first.gear(item)["typical"] == 70.0)
first.search, first.prices = lambda query: {"total": 50}, lambda result, offers=None, item=None, listings=None: [3.0, 4.0, 5.0, 5.0, 5.0]
few = [5.0, 6.0, 8.0, 10.0, 12.0, 12.8, 15.2, 17.0, 17.0, 17.0]
check("with few listings the price comes from the cheap end, not from the middle of nearly all of them",
      (market.asking(few, 12), market.asking(few, 9000), market.asking([3.0], 1)) == (10.0, 12.8, 3.0))
check("a unique that is cheap on poe.ninja is asked on the trade site", first.gear(dict(item, name="Cheap", text="c"))["typical"] == 5.0)

shared = os.path.join(folder, "shared")
started = [subprocess.Popen([sys.executable, os.path.abspath(__file__), shared]) for _ in range(3)]
codes = [p.wait() for p in started]
check("three programs at once lose nothing", codes == [0, 0, 0] and len(store.load(shared)["history"]["search"]) == 300)
check("no other file is left", os.listdir(folder) == [store.NAME])


# answers that are none
class Answer:
    headers = {}

    def __init__(self, data):
        self.data = data

    def __enter__(self):
        return self

    def __exit__(self, *_):
        pass

    def read(self):
        if isinstance(self.data, Exception):
            raise self.data
        return self.data


def said(data):
    site.urllib.request.urlopen = lambda *_, **__: Answer(data)
    try:
        return Market().get("https://example.com/x")
    except MarketError as error:
        return str(error)


real = site.urllib.request.urlopen
check("a page about maintenance is an error of the site, not a crash", "maintenance" in said(b"<html>back soon</html>"))
check("so is an answer that breaks off", "cannot reach example.com" in said(site.http.client.IncompleteRead(b"{")))
check("and a good answer is read", said(b'{"a": 1}') == {"a": 1})
site.urllib.request.urlopen = real

late = Market()
late.get = refuse
store.put(site.SITE, {"ninja " + late.league: {"time": time.time() - 5 * 3600, "value": {"chaos": 15.0}}})
check("rates of some hours ago serve while there are no new ones, and it is said", late.ninja() == {"chaos": 15.0} and "5 h old" in late.aged)
store.put(site.SITE, {"ninja " + late.league: {"time": time.time() - 100 * 3600, "value": {"chaos": 15.0}}})
late._ninja = None
check("rates of last week do not", refused(late.ninja))
one, other = Market(), Market()
one.remember("a", lambda: {"typical": 5.0})
other.remember("b", lambda: {"typical": 6.0})
check("two programs keep the prices of each other", all(Market().remembers(name) for name in "ab"))
# what is no gear
from poe2.items.items import parse
tablet = parse("Item Class: Tablet\nRarity: Magic\nTeeming Breach Tablet of the Form\n--------\nItem Level: 80\n--------\n18% increased Quantity of Items found in Map")
asked = market.base_query(tablet)
check("a tablet is compared with tablets of its own kind", asked["type"] == "Breach Tablet" and asked["filters"]["type_filters"]["filters"]["category"]["option"] == "map.tablet")
names = {"Waystones": "Waystone (Tier 15)", "Charms": "Vibrant Antidote Charm of the Sylvan", "Life Flasks": "Seething Ultimate Life Flask of the Sky"}
check("so are waystones, charms and flasks", [market.base_query(dict(tablet, base=base, **{"class": kind}))["type"] for kind, base in names.items()]
      == ["Waystone (Tier 15)", "Antidote Charm", "Ultimate Life Flask"])
check("gear is compared over all bases, and what has no kind is not searched", "type" not in market.base_query(dict(tablet, **{"class": "Rings"})) and market.base_query(dict(tablet, **{"class": "Omens"})) is None)
other = Market()
other.search, other.prices, other.filters = lambda query: asked.update(sent=query) or {"total": 50}, lambda result, offers=None, item=None, listings=None: [3.0, 4.0, 5.0], lambda item: ([], item["mods"])
check("without a modifier that can be searched the base alone gives a price", other._estimate(tablet)["typical"] == 4.0 and "same base" in other._estimate(tablet)["how"]
      and other._estimate(dict(tablet, **{"class": "Rings"})) is None)

# how many uses a tablet has left, and searches that are not read
used = dict(tablet, text="Item Class: Tablet\n--------\n3 uses remaining (implicit)\n--------\n18% increased")
found = other._estimate(used)
check("a used tablet is searched among unused ones", asked["sent"]["stats"][-1]["filters"][0] == {"id": "pseudo.pseudo_number_of_uses_remaining", "value": {"min": 10}})
check("and gets the part of their price that it has uses left", abs(found["typical"] - 1.2) < 1e-9 and "30% of the uses" in found["how"])
check("an unused one gets the whole price, and other items know no uses", other._estimate(dict(used, text="10 uses remaining"))["typical"] == 4.0
      and market.unused(dict(used, **{"class": "Rings"})) == [] and market.unused(tablet) == [])
read, ring = [], dict(tablet, mods=["+30 to maximum Life"], text="many", **{"class": "Rings"})
other.filters = lambda item: ([("explicit.life", 30.0)] if item["mods"] else [], [])
other.search, other.prices = lambda query: {"total": 9000}, lambda result, offers=None, item=None, listings=None: read.append(1) or [1.0, 1.0]
other.skim = True
skimmed = other.gear(ring)
check("of very many matches the listings are not downloaded for a tab", skimmed["typical"] == 1.0 and skimmed["matches"] == 9000 and not read and other.gear(ring) == skimmed)
other.skim = False
check("but they are when the item is asked for by hand", other.gear(ring)["matches"] == 9000 and read == [1])

# what is known at once
from poe2.items import one
from poe2.trade import history
history.FILE = os.path.join(folder, "glance history")
RING = "Item Class: Rings\nRarity: Rare\nDire Loop\nRuby Ring\n--------\nItem Level: 80\n--------\n+30 to maximum Life"
quick = lambda: Market()
said = Market()
store.put(site.SITE, {"ninja " + said.league: {"time": time.time(), "value": {"divine orb": 300.0, "divine": 300.0, "chaos": 15.0, "regal orb": 0.9}},
                      "uniques " + said.league: {"time": time.time(), "value": {}}, "stat ids": {"time": time.time(), "value": {}}})
entry, sure = one.glance("Item Class: Stackable Currency\nRarity: Currency\nRegal Orb\n--------\nStack Size: 11/20", 2.0)
check("an orb has its price at once, without a request", sure and abs(entry["worth"] - 9.9) < 1e-9)
check("an item nobody asked for has none", one.glance(RING, 2.0) == (None, False))
at = lambda hours: store.put(market.CACHE, {said._key(said.gear_key(parse(RING))): {"time": time.time() - hours * 3600, "price": {
    "typical": 40.0, "low": 30.0, "high": 50.0, "matches": 30, "how": "x", "at": time.time() - hours * 3600}}})
at(20)
entry, sure = one.glance(RING, 2.0)
check("a price of today is as good as a search", sure and entry["worth"] == 40.0 and entry["rates"]["divine"] == 300.0)
check("and is not taken for a new one later", time.time() - history.History(said).rows[-1]["time"] > 19 * 3600)
at(50)
entry, sure = one.glance(RING, 2.0)
check("an older one is shown while the site is asked", not sure and entry["worth"] == 40.0)

# the choices of a remnant, as Windows reads them
from poe2.items import remnants
from poe2.trade import worth
with tempfile.TemporaryDirectory() as folder:
    kept_whole, worth.LISTINGS = worth.LISTINGS, os.path.join(folder, "listings")
    listed = [({"id": str(n), "item": {"n": n}, "listing": {}}, value) for n, value in enumerate((1.0, 9.0, 11.0, 90.0))]
    worth.keep_whole(type("M", (), {"league": "test"}), "Rings", listed, 10.0)
    check("the listings near a price are kept whole, the others not", [r["worth"] for r in store.entries(worth.whole_file(), "test|").values()] == [9.0, 11.0])
    worth.LISTINGS = kept_whole
from poe2.trade import rates
check("a skill or support of a remnant is a gem with a name and maybe a level", [remnants.gem_of(n) for n in ("skill Level 20: Fragments Of The Past", "Support: Concussive Runes", "Verisium Pile")]
      == [("Fragments Of The Past", 20), ("Concussive Runes", None), None])
asked_gems = []
shop = type("S", (), {"cached": lambda self, *a: ["Fragments of the Past"], "remember": lambda self, key, load: load(),
                      "search": lambda self, query: asked_gems.append(query) or {"total": 50},
                      "prices": lambda self, result, offers, item, listings: listings.append(({"item": {"icon": "a.png"}}, 7.0)) or [7.0, 8.0, 8.0, 8.0, 9.0]})()
check("it is priced by the cheapest listings of that name and level, as the site writes it", remnants.gem_price(shop, "Skill Level 20: Fragments Of The Past") == (market.asking([7.0, 8.0, 8.0, 8.0, 9.0], 50), "a.png")
      and asked_gems[0]["type"] == "Fragments of the Past" and asked_gems[0]["filters"]["misc_filters"]["filters"]["gem_level"] == {"min": 20, "max": 20}
      and remnants.gem_price(shop, "Skill: Nothing Like It") == (None, ""))
static = type("T", (), {"cached": lambda self, *a: {"uncutskillgemlevel17": "/u.png", "verisium": "/v.png"}})()
check("other choices have the picture the site shows for that name", [remnants.picture_address(static, n)[-6:] for n in ("Uncut Skill Gem (Level 17-19)", "Verisium Pile", "Unique Jewellery")]
      == ["/u.png", "/v.png", ""])
check("the alloys a remnant offers are among the prices read", "Verisium" in rates.NINJA_TYPES)
have = {"gemcutter's prism": 5.0, "gemcutters-prism": 5.0, "glassblower's bauble": 3.0, "lesser jeweller's orb": 0.05, "greater jeweller's orb": 9.0, "orb of transmutation": 0.3,
        "uncut spirit gem (level 17)": 12.0, "uncut spirit gem (level 18)": 11.0, "uncut spirit gem (level 19)": 70.0, "uncut spirit gem (level 20)": 900.0}
seen = [(229, 715, "2x Gemcutter's Prism"), (292, 714, "x Glassblower's Bauble"), (355, 716, "IX Lesser Jeweller's Orb"), (418, 715, "Uncut Spirit Gem"), (440, 715, ".."),
        (481, 714, "2x Orbof Transmutatjon"), (530, 715, "3x Something New"), (900, 715, "Far Below"), (229, 180, "2x Gemcutter's Prism"), (410, 640, "Orb of Transmutation")]
rows = remnants.choices(seen, have, 1440)
check("the choices are found by their right edge, also when a letter was read wrong", [r["name"] for r in rows] == ["Gemcutter's Prism", "Glassblower's Bauble", "Lesser Jeweller's Orb",
      "Uncut Spirit Gem (Level 17-19)", "Orb of Transmutation", "Something New"])
check("a stack is priced whole, one with an unread number each", [(r["count"], r["low"]) for r in rows] == [(2, 10.0), (None, 3.0), (1, 0.05), (1, 11.0), (2, 0.6), (3, None)])
check("a gem has the range of the levels in maps, or the price of its own", rows[3]["high"] == 70.0 and remnants.known_price("Uncut Spirit Gem (Level 20)", have)[1:] == (900.0, 900.0))
skills = [(218, 714, "Skill Level 20: Conductive Runes"), (596, 715, "Vbrisium Pile"), (661, 714, "Support: Concussive Runes"), (162, 371, "Runeshape"), (1399, 579, "22")]
check("a list without a single price is still a list", [r["name"] for r in remnants.choices(skills, have, 1440)] == [s for _, _, s in skills[:3]]
      and remnants.choices(skills[:1] + skills[3:], have, 1440) == [])
apart = [(749, 449, "Skill:"), (751, 714, "Fragments Of The Past"), (812, 713, "Skill: Eternal March"), (875, 715, "Skill: Detonate Living")]
check("a prefix read apart from its name belongs to it, and each choice says where it is", [(r["name"], r["top"], r["edge"]) for r in remnants.choices(apart, have, 1440)]
      == [("Skill: Fragments Of The Past", 751, 715), ("Skill: Eternal March", 812, 715), ("Skill: Detonate Living", 875, 715)])
check("the name of one orb somewhere is no list, one with a number is", remnants.choices(seen[-1:], have, 1440) == [] and len(remnants.choices(seen[:1], have, 1440)) == 1
      and remnants.choices([], have, 1440) == [])
check("also when a skill without a price stands above it", len(remnants.choices([(218, 715, "Skill Level 20: Conductive Runes"), (229, 715, "2x Gemcutter's Prism")], have, 1440)) == 2)
from PIL import Image
check("only the side of the screen with the list is read", remnants.part_of(Image.new("RGB", (2560, 1440))).size == (792, 1440) and remnants.part_of(Image.new("RGB", (700, 900))).size == (700, 900))

print("%d failure(s)" % len(failures))
sys.exit(1 if failures else 0)
