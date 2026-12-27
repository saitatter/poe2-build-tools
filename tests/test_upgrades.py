"""Offline tests of the upgrade search, set check, report and waiting; nothing is sent and PoB is not needed.
Usage: python test_upgrades.py"""
import json, os, sys, tempfile

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from poe2.trade import check_set, find_upgrades as fu, listings, price_item, report
from poe2.character import passives
from poe2.trade.market import MarketError, RateLimited

failures = []


def check(label, condition):
    print(("PASS " if condition else "FAIL ") + label)
    if not condition:
        failures.append(label)


def error_of(call):
    try:
        call()
    except ValueError as error:
        return str(error)
    return ""


class FakeMarket:
    league, patience = "Test", 0

    def filters(self, item):
        mod = item["mods"][0]
        return ([], [mod]) if "nonsense" in mod else ([("explicit." + mod.split(" ", 1)[1], 3.0)], [])


LIFE = ("+80 to maximum Life", "explicit.life", 0.025, 2.0)
SPEED = ("4% increased Attack Speed", "explicit.speed", 0.8, 3.1)
CRIT = ("15% increased Critical Damage Bonus", "explicit.crit", 0.07, 1.0)
PROJ = ("12% increased Projectile Damage", "explicit.proj", 0.15, 1.8)
needs = {"res": 40, "spirit": 0, "base": "Covert Hood", "have": {"str": 45, "dex": 149, "int": 67}, "move": 0,
         "low": {"lightning": 21}, "attribute": None}

# resistances under the cap must be brought back by the replacement
found = fu.queries("helmet", [LIFE, CRIT, PROJ], needs, 81, [20, 150])
must = {f["id"]: f["value"]["min"] for f in found[0][1]["stats"][0]["filters"] if "value" in f}
check("a low resistance has its own minimum, less one rune", must["pseudo.pseudo_total_lightning_resistance"] == 3)
check("the total resistance is asked for too", must[fu.RES] == 22)
check("attribute limits come from the character", found[0][1]["filters"]["req_filters"]["filters"]["int"] == {"max": 67})

wide = fu.restrict(found, {"min_es": 30, "min_ev": 100}, FakeMarket(), "Helmets")
check("hybrid armour is not asked for three other modifiers", all(len(q["stats"]) == 1 for _, q, _ in wide))
check("hybrid armour is sorted by its defences", [s for _, _, s in wide] == [{"price": "asc"}, {"es": "desc"}, {"ev": "desc"}])
check("the armour filter is set", wide[0][1]["filters"]["equipment_filters"]["filters"] == {"es": {"min": 30}, "ev": {"min": 100}})
check("the widest budget is used", wide[0][1]["filters"]["trade_filters"]["filters"]["price"]["max"] == 150)
based = fu.restrict(found, {"base": "Kamasan Tiara", "require": ["3% increased Attack Speed"]}, FakeMarket(), "Helmets")
check("a base replaces the attribute limits", all(q["type"] == "Kamasan Tiara" and set(q["filters"]["req_filters"]["filters"]) == {"lvl"}
                                                  for _, q, _ in based))
check("a required modifier keeps its number", {"id": "explicit.increased Attack Speed", "value": {"min": 3.0}}
      in based[-1][1]["stats"][0]["filters"])
check("the original searches are not changed", "type" not in found[0][1] and "int" in found[0][1]["filters"]["req_filters"]["filters"])
check("no options change nothing", fu.restrict(found, {"base": None}, FakeMarket(), "Helmets") is found)
check("an unknown modifier is reported", "nonsense" in error_of(
    lambda: fu.restrict(found, {"require": ["5% nonsense"]}, FakeMarket(), "Helmets")))
check("energy shield on a ring is refused", "armour" in error_of(
    lambda: fu.rank(None, b"", "ring", options={"min_es": 5})))

res = lambda fire, cold: {"fire": fire, "cold": cold, "lightning": 75}
check("of two rings the one giving less resistance sets the minimum", fu.least_needed(
    {(0, "Ring 1"): res(75, 75), (1, "Ring 1"): res(40, 75), (0, "Ring 2"): res(75, 75), (1, "Ring 2"): res(75, 70)},
    {"Ring 1": 0, "Ring 2": 0}) == "Ring 2")

jewels = fu.queries("jewel", [SPEED, PROJ, CRIT, ("x", "explicit.weak", 0.1, 0.2)], needs, 81, [20, 150, 1000])
check("jewels need three useful modifiers of any size", jewels[0][1]["stats"][1]["value"] == {"min": 3}
      and jewels[0][1]["stats"][1]["filters"] == [{"id": i} for i in ("explicit.speed", "explicit.proj", "explicit.crit")])
check("jewels take five searches", len(jewels) == 5)

full = [("+2 to Level of all Projectile Skills", "explicit.level", 5.2, 10.4)] + [
    ("m%d" % n, "explicit.m%d" % n, 0.1, 1.0) for n in range(60)]
query = fu.weighted_query("gloves", full, 30.0, needs, 81, 150)
check("the weighted search stays within the site's limit", 54 + 4 * sum(len(g["filters"]) for g in query["stats"]) + 14 <= 200)
check("it still asks for the resistances needed", query["stats"][1]["filters"] == fu.required("gloves", needs))
check("half of the worn item's value is the least", query["stats"][0]["value"] == {"min": 15.0})
_, cut, _ = fu.restrict([("w", query, {})], {"base": "Fine Bracers", "require": ["3% increased Attack Speed"], "min_es": 5},
                        FakeMarket(), "Gloves", wide=False)[0]
check("options make room among the weights", cut["stats"][1]["filters"][-1]["value"] == {"min": 3.0}
      and sum(len(g["filters"]) for g in cut["stats"]) + 2 <= fu.WEIGHTED_MODS)
missed = fu.overlooked("gloves", full, [SPEED], needs, 81, 150)
check("a strong modifier missing from the common list gets its own search", missed[0][2] == {"stat.explicit.level": "desc"})
check("a weak one does not", fu.overlooked("gloves", full[1:], [SPEED], needs, 81, 150) == [])


def row(price, score, damage, slot="Jewel 1", index=1):
    return (price, -score, index, slot, [damage], 0, {}, [])


cheap, strong, same, other = row(1, 4.6, 2.9), row(14, 5.2, 5.2), row(20, 5.5, 5.3), row(14, 3.0, 3.0, "Jewel 2", 2)
check("a much stronger item is shown even if the total score is close", fu.steps([same, strong, cheap]) == [cheap, strong])
check("every socket has its own list", fu.steps([cheap, other]) == [cheap, other])
check("an item is offered for one socket only", fu.steps([row(1, 3.0, 2.0, "Jewel 2"), cheap, other]) == [cheap, other])

old = {"fire": 75, "cold": 75, "lightning": 75, "short": 0, "spirit": 5, "move": 100, "charmslots": 2, "charms": 2}
broken = dict(old, lightning=54, short=3)
check("a lost resistance and attribute are problems", fu.problems(broken, old) == ["lightning res 75 -> 54", "3 attribute points short"])
check("a set that leaves a resistance low says so", check_set.faults(dict(old, cold=60), dict(old, cold=54)) == ["cold res still 60"])

item = {"id": "a", "name": "Dusk <Joy>", "typeLine": "Covert Hood", "baseType": "Covert Hood", "sockets": [{}, {}], "socketedItems": [{}],
        "implicitMods": ["+1 [Life|to maximum Life]"], "explicitMods": ["+5 to Strength"]}
count, text = fu.with_rune(item, "Greater Storm Rune")
check("a rune fills the empty sockets only", count == 1 and "Implicits: 2" in text and text.count("{rune}+18% to Lightning") == 1)
check("no rune in a corrupted item", fu.with_rune(dict(item, corrupted=True), "Greater Storm Rune") == (0, None))
check("no rune options for a ring", len(list(fu.variants(item, "ring"))) == 1 and len(list(fu.variants(item, "helmet"))) == 4)

folder = tempfile.mkdtemp()
entry = {"id": "a", "item": item, "listing": {"price": {"amount": 1, "currency": "chaos"}, "account": {"name": "x#1"}}}
with open(os.path.join(folder, "upgrades_helmet.json"), "w", encoding="utf-8") as f:
    json.dump({"listings": {"a": entry}}, f)
label, slot, body, listing = check_set.parse("dusk <joy> + greater storm rune @ Helmet", folder)
check("a saved listing is found by name, with rune and slot", slot == "Helmet" and "Lightning" in body and listing["id"] == "a")
check("an unknown name is reported", "find_upgrades" in error_of(lambda: check_set.parse("Nobody", folder)))
label, slot, body, _ = check_set.parse("slot: Ring 2\nItem Class: Rings\nRarity: Rare\nGood Ring\nLazuli Ring")
check("item text with a slot is read", (label, slot) == ("Good Ring", "Ring 2") and body.startswith("Item Class"))

html = report.page({"helmet": {"time": 0, "build": "b", "rows": [{
    "slot": "Helmet", "old": "Old", "name": item["name"], "base": "Covert Hood", "price": "1 chaos", "ex": 14, "dps": [1.0],
    "ehp": 2.0, "runes": "", "broken": "", "link": 'https://x/?q="a"&b', "mods": ["<b>"]}]}}, ["Lightning Arrow"])
check("the report escapes listing text", "Dusk &lt;Joy&gt;" in html and "&lt;b&gt;" in html and '"a"' not in html)

guide = b'<P><Tree><Spec title="A" nodes="1,2"/><Spec title="B" nodes="3"/></Tree></P>'
check("a guide loadout is chosen by title", passives.guide_nodes(guide, "B") == ("B", "3"))
check("several loadouts must be told apart", "A, B" in error_of(lambda: passives.guide_nodes(guide)))


class Refusing(FakeMarket):
    """Refuses the second request once."""
    def __init__(self, patience, wait):
        self.patience, self.wait, self.sent = patience, wait, 0

    def _get(self, url, body=None, policy=None):
        self.sent += 1
        if self.sent == 2:
            raise RateLimited("trade site rate limit", self.wait)
        if self.sent == 99:
            raise MarketError("other")
        return {"result": [], "total": 0, "id": "s"}


slept = []
listings.time.sleep = slept.append
quiet = open(os.devnull, "w")
three = [(n, {}, {}) for n in "abc"]
failed, market = [], Refusing(700, 600)
listings.search(market, three, quiet, failed)
check("a rate limit is waited out and the search goes on", failed == [] and slept == [605.0] and market.sent == 4)
check("the wait is taken off the patience", market.patience == 95)
failed, market = [], Refusing(0, 600)
listings.search(market, three, quiet, failed)
check("without patience the search stops and names what is missing", failed == ["b", "c"] and market.sent == 2)

asked = fu.rare_only(fu.queries("bow", [], None, 80, [100]))
check("copies of one unique bow cannot fill the search", asked and all(
    q["filters"]["type_filters"]["filters"]["rarity"] == {"option": "nonunique"} for _, q, _ in asked))

# what is left out is named
def entry(number, base, rarity="Rare", name="N"):
    return {"id": "i%d" % number, "item": {"name": name, "typeLine": base, "baseType": base, "rarity": rarity}, "listing": {}, "search": "s"}


copies = [entry(n, "Tribal Bow", "Unique", "Copy") for n in range(8)] + [entry(n, "Gemini Bow") for n in range(8, 12)]
check("copies of one item give a warning", "8 of 12 listings are Copy" in "".join(fu.one_kind(copies)))
check("a mixed or short search gives none", fu.one_kind(copies[4:]) == [] and fu.one_kind(copies[:5]) == [])
fu.item_link = lambda market, e: "link"
rows = [(30.0, 900, copies[0], "Weapon 1", ["12 attribute points short"]), (5.0, 20, copies[1], "Weapon 1", []), (1.0, 5, copies[2], "Weapon 1", ["score only +1.0"])]
lines = fu.left_out(rows, [], {"i1"}, [], None)
check("the strongest refused listing comes first with its reason", len(lines) == 3 and "+30.0" in lines[1] and "12 attribute points short" in lines[1])
check("an offered listing is not repeated", not any("+5.0" in line for line in lines))
check("nothing refused, no section", fu.left_out([], [], set(), [], None) == [])

# pricing an item
class Stats:
    def filters(self, item):
        return [("special", None), ("evasion", 100.0), ("crit", 20.0), ("life", 50.0)], []


unique = {"rarity": "Unique", "name": "V", "base": "Mask", "class": "Helmets", "corrupted": False, "mods": []}
asked, _ = price_item.queries(Stats(), unique)
state = lambda q: q["filters"]["misc_filters"]["filters"]["corrupted"]["option"]
check("corrupted copies are searched apart", [state(q) for _, q in asked] == ["false", "false", "true"])
check("a modifier without a number is always asked for", all(q["stats"][0]["filters"][0] == {"id": "special", "value": {}} for _, q in asked))
asked, _ = price_item.queries(Stats(), dict(unique, rarity="Rare", corrupted=True))
check("a corrupted rare is compared with corrupted rares", [state(q) for _, q in asked] == ["true", "true"] and all("name" not in q for _, q in asked))
check("one far cheaper listing does not set the price", price_item.suggestion([1, 100, 105, 110]) == 105 and price_item.suggestion([90, 100]) == 100)
check("no listing, no price", price_item.suggestion([]) is None)

print("%d failure(s)" % len(failures))
sys.exit(1 if failures else 0)
