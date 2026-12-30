"""Offline tests of the upgrade search, set check, report and waiting; nothing is sent and PoB is not needed.
Usage: python test_upgrades.py"""
import math, os, sys, tempfile

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from poe2.trade import best_set, check_set, find_upgrades as fu, flasks, kinds, listings, price_item, report, searches, uniques
from poe2.character import passives
from poe2.core import config, store
from poe2.core.measure import FIELDS, problems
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
found = searches.queries("helmet", [LIFE, CRIT, PROJ], needs, 81, [20, 150])
must = {f["id"]: f["value"]["min"] for f in found[0][1]["stats"][0]["filters"] if "value" in f}
check("a low resistance has its own minimum, less one rune", must["pseudo.pseudo_total_lightning_resistance"] == 3)
check("the total resistance is asked for too", must[searches.RES] == 22)
check("attribute limits come from the character", found[0][1]["filters"]["req_filters"]["filters"]["int"] == {"max": 67})

wide = searches.restrict(found, {"min_es": 30, "min_ev": 100}, FakeMarket(), "Helmets")
check("hybrid armour is not asked for three other modifiers", all(len(q["stats"]) == 1 for _, q, _ in wide))
check("hybrid armour is sorted by its defences", [s for _, _, s in wide] == [{"price": "asc"}, {"es": "desc"}, {"ev": "desc"}])
check("the armour filter is set", wide[0][1]["filters"]["equipment_filters"]["filters"] == {"es": {"min": 30}, "ev": {"min": 100}})
check("the widest budget is used", wide[0][1]["filters"]["trade_filters"]["filters"]["price"]["max"] == 150)
based = searches.restrict(found, {"base": "Kamasan Tiara", "require": ["3% increased Attack Speed"]}, FakeMarket(), "Helmets")
check("a base replaces the attribute limits", all(q["type"] == "Kamasan Tiara" and set(q["filters"]["req_filters"]["filters"]) == {"lvl"}
                                                  for _, q, _ in based))
check("a required modifier keeps its number", {"id": "explicit.increased Attack Speed", "value": {"min": 3.0}}
      in based[-1][1]["stats"][0]["filters"])
check("the original searches are not changed", "type" not in found[0][1] and "int" in found[0][1]["filters"]["req_filters"]["filters"])
check("no options change nothing", searches.restrict(found, {"base": None}, FakeMarket(), "Helmets") is found)
check("an unknown modifier is reported", "nonsense" in error_of(
    lambda: searches.restrict(found, {"require": ["5% nonsense"]}, FakeMarket(), "Helmets")))
check("energy shield on a ring is refused", "armour" in error_of(
    lambda: fu.rank(None, b"", "ring", options={"min_es": 5})))

res = lambda fire, cold: {"fire": fire, "cold": cold, "lightning": 75}
check("of two rings the one giving less resistance sets the minimum", fu.least_needed(
    {(0, "Ring 1"): res(75, 75), (1, "Ring 1"): res(40, 75), (0, "Ring 2"): res(75, 75), (1, "Ring 2"): res(75, 70)},
    {"Ring 1": 0, "Ring 2": 0}) == "Ring 2")

jewels = searches.queries("jewel", [SPEED, PROJ, CRIT, ("x", "explicit.weak", 0.1, 0.2)], needs, 81, [20, 150, 1000])
check("jewels need three useful modifiers of any size", jewels[0][1]["stats"][1]["value"] == {"min": 3}
      and jewels[0][1]["stats"][1]["filters"] == [{"id": i} for i in ("explicit.speed", "explicit.proj", "explicit.crit")])
check("jewels take six searches, the last one for the cheapest good ones", len(jewels) == 6 and jewels[-1][2] == {"price": "asc"})

full = [("+2 to Level of all Projectile Skills", "explicit.level", 5.2, 10.4)] + [
    ("m%d" % n, "explicit.m%d" % n, 0.1, 1.0) for n in range(60)]
query = searches.weighted_query("gloves", full, 30.0, needs, 81, 150)
check("the weighted search stays within the site's limit", 54 + 4 * sum(len(g["filters"]) for g in query["stats"]) + 14 <= 200)
check("it still asks for the resistances needed", query["stats"][1]["filters"] == searches.required("gloves", needs))
check("half of the worn item's value is the least", query["stats"][0]["value"] == {"min": 15.0})
_, cut, _ = searches.restrict([("w", query, {})], {"base": "Fine Bracers", "require": ["3% increased Attack Speed"], "min_es": 5},
                        FakeMarket(), "Gloves", wide=False)[0]
check("options make room among the weights", cut["stats"][1]["filters"][-1]["value"] == {"min": 3.0}
      and sum(len(g["filters"]) for g in cut["stats"]) + 2 <= searches.WEIGHTED_MODS)
missed = searches.overlooked("gloves", full, [SPEED], needs, 81, 150)
check("a strong modifier missing from the common list gets its own search", missed[0][2] == {"stat.explicit.level": "desc"})
check("a weak one does not", searches.overlooked("gloves", full[1:], [SPEED], needs, 81, 150) == [])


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
mine = ("Rune A",), ("{enchant}{rune}15% of Damage is taken from Mana before Life",)
moved = [text for runes, text in fu.variants(item, "body", mine) if "worn runes" in runes]
check("armour is also measured with the runes of the worn one", len(moved) == 1 and moved[0].count("{rune}") == 1 and mine[1][0] in moved[0])
check("runes do not move into a corrupted item or too few sockets", fu.with_worn(dict(item, corrupted=True), mine) is None
      and fu.with_worn(dict(item, sockets=[]), mine) is None and fu.with_worn(item, ((), ())) is None)
check("no rune options for a ring", len(list(fu.variants(item, "ring"))) == 1 and len(list(fu.variants(item, "helmet"))) == 4)

folder = tempfile.mkdtemp()
entry = {"id": "a", "item": item, "listing": {"price": {"amount": 1, "currency": "chaos"}, "account": {"name": "x#1"}}}
store.save(os.path.join(folder, "upgrades_helmet"), {"listings": {"a": entry}})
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

    def get(self, url, body=None, policy=None):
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

asked = searches.rare_only(searches.weapon_queries("bow", [], (0, 0), 80, [100]))
check("copies of one unique bow cannot fill the search", asked and all(
    q["filters"]["type_filters"]["filters"]["rarity"] == {"option": "nonunique"} for _, q, _ in asked))

# every kind of item and base
check("every kind has its own name on the trade site", len({k.category for k in kinds.KINDS.values()}) == len(kinds.KINDS))
check("a base is found with its kind", kinds.of_base([["Breach Ring", "Ring", "", "40"]], "breach ring") == ("ring", "Breach Ring"))
check("life and mana flasks are told apart", kinds.of_base([["Ultimate Mana Flask", "Flask", "Mana", "60"]], "x") == ("mana flask", "Ultimate Mana Flask"))
check("an unknown base is reported", "search_item" in error_of(lambda: kinds.of_base([], "Djinn Barya")))
check("a search for one base has its own file", [os.path.basename(fu.saved_file("life flask", {"base": b})) for b in (None, "Ultimate Life Flask")]
      == ["upgrades_life_flask", "upgrades_life_flask_ultimate_life_flask"])
plain = searches.plain_queries("crossbow", 80, [50, 500])
check("what the build cannot use is listed: weapons by damage, the rest by price", [s for _, _, s in plain] == [{"dps": "desc"}] * 2
      and [s for _, _, s in searches.plain_queries("focus", 80, [50, 500])] == [{"price": "asc"}])
sold = {"item": {"name": "N", "typeLine": "B", "explicitMods": ["+1 [X|to Y]"], "extended": {"dps": 99.6}}, "listing": {"price": {"amount": 2, "currency": "chaos"}}}
check("a listing fits in one line", listings.summary(sold) == "  2 chaos | N B | quality 0 | DPS 100 | +1 to Y")


class NoBow:
    def run(self, script, xml, args):
        return ""


fu.collect, kept_collect = (lambda *a: (_ for _ in ()).throw(fu.Unusable("no skill for it"))), fu.collect
fu.search, kept_search = (lambda market, asked, log, failed, most, left=None: {"a": sold}), fu.search


kept_store, fu.store = fu.store, type("Nowhere", (), {"load": staticmethod(lambda path: {}), "save": staticmethod(lambda path, data: None)})
kept_link, fu.item_link = fu.item_link, lambda market, e: "link"
text, best = fu.rank(NoBow(), b"", "crossbow", [50], 80, market=FakeMarket())
check("an unusable kind is listed and says that it is not ranked", text.startswith("NOT RANKED: no skill for it") and "2 chaos" in text and best == [])
fu.collect, fu.search, fu.item_link, fu.store = kept_collect, kept_search, kept_link, kept_store


# a search that has to stop goes on in the next call
kept = {name: getattr(fu, name) for name in ("measuring_base", "full_weights", "weights", "queries", "overlooked", "search", "query_link", "store", "uniques", "restrict", "worth")}
drawer, asked_for = {}, []


def some(market, asked, log, failed, most, left=None):
    """Two searches a call."""
    asked_for.append([q[0] for q in asked])
    left += [q[0] for q in asked[2:]]
    failed += [q[0] for q in asked[2:]]
    return {q[0]: {"id": q[0]} for q in asked[:2]}


fu.measuring_base, fu.full_weights, fu.weights = (lambda *a: ("base", (0, 0))), (lambda *a: ([], {})), (lambda *a: ([], None))
fu.queries, fu.overlooked, fu.query_link = (lambda *a: [(n, {}, {}) for n in "abc"]), (lambda *a: []), (lambda *a: "")
fu.uniques = type("None", (), {"shortlist": staticmethod(lambda *a: []), "worth_it": staticmethod(lambda r: r), "report": staticmethod(lambda r: []), "queries": staticmethod(lambda *a: [])})
fu.worth = type("None", (), {"note": staticmethod(lambda *a: None)})
fu.restrict, fu.search = (lambda asked, *a, **k: asked), some
fu.store = type("Drawer", (), {"load": staticmethod(lambda path: drawer.get(path, {})), "save": staticmethod(drawer.__setitem__)})
asking = type("Asking", (FakeMarket,), {"login": None})()
lines = []
first, _ = fu.collect(None, b"", "ring", [50], 80, False, True, asking, lines)
check("an unfinished search says what is left", sorted(first) == ["a", "b"] and any("NOT FINISHED: 1 searches are left (c)" in line for line in lines))
second, _ = fu.collect(None, b"", "ring", [50], 80, False, False, asking, [])
check("the next call only sends the rest and has all of it", asked_for == [["a", "b", "c"], ["c"]] and sorted(second) == ["a", "b", "c"])
lines = []
third, _ = fu.collect(None, b"", "ring", [50], 80, False, False, asking, lines)
check("then it is complete and used again", len(asked_for) == 2 and sorted(third) == ["a", "b", "c"] and "no new search" in lines[0])
fu.collect(None, b"", "ring", [70], 80, False, False, asking, [])
check("another question starts from the beginning", asked_for[-1] == ["a", "b", "c"])
for name, value in kept.items():
    setattr(fu, name, value)


check("a quiver or jewel is not asked to repair a resistance", [fu.resists(k) for k in ("quiver", "jewel", "ring", "boots")] == [False, False, True, True])


check("a drawback PoB ignores is named", listings.drawbacks({"implicitMods": [{"description": "50% reduced Projectile Range"}], "explicitMods": ["+5 to Dexterity"]})
      == ["50% reduced Projectile Range, which PoB ignores"])


check("the limit of a jewel reaches PoB", "Limited to: 1" in listings.pob_text({"typeLine": "Diamond", "name": "Heart", "rarity": "Unique",
      "properties": [{"name": "Limited to", "values": [["1", 0]]}]}))
check("two jewels limited to one are a problem", "more of a jewel" in "".join(problems(dict(dict.fromkeys(FIELDS, 75), over=1),
      dict(dict.fromkeys(FIELDS, 75), over=0))))


class Calm:
    """A unique with 30% more EHP that is gone after a hit."""
    def run(self, script, xml, args):
        ehp = 100 if "conditionBeenHitRecently" in (args.get("conditions") or "") else 130
        line = lambda value: "\t".join(str({"dps": 100, "ehp": value}.get(f, 0)) for f in FIELDS)
        return "base\t%s\nunique\tBelt\tCalm\tLinen Belt\t\t\t0\t%s" % (line(100), line(ehp))


check("a unique is not credited with EHP that a hit takes away", abs(uniques.shortlist(Calm(), "", "belt", 90)[0]["ehp"]) < 1e-9)


def offer(number, price, score, fire=0):
    zero = [0.0] * len(best_set.SUMS)
    zero[0] = fire
    return {"price": price, "entry": {"id": str(number)}, "runes": "", "text": number, "score": score, "short": 0,
            "change": [math.log(1 + score / 100)] * len(config.SKILLS) + [0.0] + zero}


shop_slots = {"Ring 1": [offer(1, 10, 10, -20), offer(2, 10, 4)], "Belt": [offer(3, 10, 1, 25), offer(4, 60, 9)], "Ring 2": [offer(1, 10, 10, -20)]}
worn_now = {"fire": 75, "cold": 75, "lightning": 75, "spirit": 0}
sets = best_set.assemble(shop_slots, worn_now, 50)
top = max(sets, key=lambda s: s[0] - 0.7 * s[1])
check("an item that brings a resistance pays for one that loses it", {s: c["text"] for s, c in top[3].items()} in (
    {"Ring 1": 1, "Belt": 3}, {"Ring 2": 1, "Belt": 3}, {"Ring 1": 2, "Ring 2": 1, "Belt": 3}) and top[1] == 0)
check("a set keeps to the budget and wears a listing once", all(s[2] <= 50 for s in sets) and all(
    len({c["entry"]["id"] for c in s[3].values()}) == len(s[3]) for s in sets))
climb = best_set.improve(lambda some: some, shop_slots, 100, lambda new, items: sum(c["score"] for c in items.values()))
check("a set is improved one item at a time", {s: c["text"] for s, c in climb({"Belt": shop_slots["Belt"][0]}, 1)[0].items()} in (
    {"Belt": 4, "Ring 1": 1}, {"Belt": 4, "Ring 1": 2, "Ring 2": 1}))
check("cheap and strong items both stay in the list", {r["text"] for r in best_set.shortlist([offer(5, 1, 3), offer(6, 50, 9), offer(7, 60, 2)])} == {5, 6})


class Choices:
    def filters(self, item):
        self.asked = item["mods"]
        return [("explicit.a|7", None) if "Grants" in m else ("explicit.b", 9.0) for m in item["mods"]], []


class Known:
    """Answers uniques.lua: the worn item, then the same unique in two variants and slots, one of which breaks a resistance."""
    def run(self, script, xml, args):
        row = lambda dps, fire: "\t".join(map(str, [dps, 100, fire, 75, 75] + [0] * (len(uniques.FIELDS) - 5)))
        return "\n".join(["base\t" + row(100, 75), "unique\tRing 1\tU\tB\tStrong\tGrants X\t0\t" + row(130, 60),
                          "unique\tRing 2\tU\tB\tSafe\tGain (9-15)% Y\t1\t" + row(110, 75), "unique\tRing 1\tW\tB\t\t\t0\t" + row(90, 75)])


rows = uniques.shortlist(Known(), b"", "ring", 80)
check("a unique is judged by its best variant that breaks nothing", [(r["title"], r["variant"], round(r["score"])) for r in rows] == [
    ("U", "Safe", 10), ("W", "", -10)] and [r["title"] for r in uniques.worth_it(rows)] == ["U"])
class Variants(Known):
    def run(self, script, xml, args):
        row = lambda dps: "\t".join(map(str, [dps, 100, 75, 75, 75] + [0] * (len(uniques.FIELDS) - 5)))
        return "\n".join(["base\t" + row(100)] + ["unique\tRing 1\tU\tB\t%s\tGain %s\t0\t%s" % (n, n, row(d)) for n, d in (("A", 110), ("C", 103), ("B", 109))])


check("only variants about as good as the best one are searched", uniques.shortlist(Variants(), b"", "ring", 80)[0]["choices"] == ["Gain A", "Gain B"])
shop = Choices()
(label, query, _), = uniques.queries(shop, uniques.worth_it(rows), 80, 500)
check("the variant's roll is searched by its lowest value", shop.asked == ["Gain 9% Y"] and query["stats"][0]["filters"] == [{"id": "explicit.b"}] and "Safe" in label)
option = uniques.queries(shop, [dict(rows[0], own=["Grants X"])], 80, 500)[0][1]
check("a modifier with choices is sent with its whole id", option["stats"][0]["filters"] == [{"id": "explicit.a|7"}])
group = uniques.queries(shop, [dict(rows[0], choices=["Grants X", "Gain Z"])], 80, 500)[0][1]["stats"][0]
check("any good variant is found, not only the best one", group["type"] == "count" and group["value"] == {"min": 1} and len(group["filters"]) == 2)


class Passives:
    """Answers notables.lua: Good loses its EHP after a hit, Rare has no id on the site."""
    def run(self, script, xml, args):
        rows = [("1", "Mark", 110, 100), ("2", "Good", 100, 100 if "BeenHit" in str(args) else 130), ("3", "Weak", 101, 100), ("4", "Power", 107, 100), ("5", "Rare", 150, 100)]
        return "\n".join(["base\t100\t100\t0\t0"] + ["node\t%s\t%s\t%s\t%s\t0\t0" % r for r in rows])


class Known5:
    has_stat = staticmethod(lambda stat: stat != uniques.ALLOCATES + "5")


mega = uniques.with_megalomaniac([dict(rows[0], title="Megalomaniac", score=5.0)], Passives(), b"", Known5())[0]
check("Megalomaniac is searched by the passives that are worth most", mega["stats"] == [uniques.ALLOCATES + n for n in "14"] and round(mega["score"]) == 10)
group = uniques.queries(shop, [mega], 80, 500)[0][1]["stats"][0]
check("any of them will do", group["type"] == "count" and group["value"] == {"min": 1} and [f["id"] for f in group["filters"]] == mega["stats"])
check("a worn Megalomaniac is not looked for", uniques.with_megalomaniac([rows[0]], None, b"", None) == [rows[0]])
check("no rare is searched by a modifier of uniques", searches.overlooked("belt", [("Legacy", "explicit.a|7", 1.0, 9.0)], [("life", "explicit.b", 1.0, 5.0)], {"res": 0}, 80, 50) == [])
check("a unique that breaks something is named but not searched", uniques.queries(shop, [dict(rows[0], broken=["x"])], 80, 500) == []
      and "BREAKS: x" in "".join(uniques.report([dict(rows[0], broken=["x"])])))
LEVELS, LOCAL = ("+3 to Level of all Projectile Skills", "explicit.stat_1", 4.0, 12.0), ("120% increased Physical Damage", "explicit.stat_2", 0.2, 24.0)
check("a high budget leaves no wide price gap unsearched", searches.price_steps([20, 150, 1000], 95000) == [20, 150, 1000, 3122, 9747, 30429, 95000])
check("a usual budget stays as it was", searches.price_steps([20, 150, 1000], 1200) == [20, 150, 1000, 1200] and searches.price_steps([20, 150], 10) == [10])
asked = searches.weapon_queries("crossbow", [LOCAL, LEVELS], (400.0, 300.0), 80, [50, 500], lambda stat: not stat.startswith("fractured"))
least = [q["filters"].get("equipment_filters", {"filters": {}})["filters"] for _, q, _ in asked]
check("weapons are searched from the damage of the worn one", least[:2] == [{"dps": {"min": 400}}, {"dps": {"min": 500}}] and {"pdps": {"min": 320}} in least)
ids = [[f["id"] for f in q["stats"][1]["filters"]] for _, q, _ in asked if len(q["stats"]) > 1]
check("only modifiers outside the weapon's damage are asked for, by ids the site has", ids == [["explicit.stat_1", "desecrated.stat_1"]])
check("weapon searches stay in their category", all(q["filters"]["type_filters"]["filters"]["category"] == {"option": "weapon.crossbow"} for _, q, _ in asked))
check("mana flasks that take life are left out", all({"type": "not", "filters": [{"id": flasks.COSTS_LIFE}]} in q["stats"]
      for _, q, _ in flasks.queries("mana flask", 80, 100)))
charms = flasks.queries("charm", 80, 100, "Ruby Charm")
check("a base of charm is searched once and without the uniques of others", len(charms) == 1 and charms[0][1]["type"] == "Ruby Charm" and "name" not in charms[0][1])
check("without a base the usual charms are searched", len(flasks.queries("charm", 80, 100)) == 4)
fu.gains, kept_gains = (lambda new, old: ([new["d"]], 0.0, new["d"])), fu.gains
fu.problems, kept_problems = (lambda new, old: ["fire"] if new["fire"] < 75 else []), fu.problems
fu.combined, kept_combined = (lambda lines, at: {"d": float(lines[0][2]), "fire": float(lines[0][3])}), fu.combined


class PairEngine:
    def run(self, script, xml, args):
        return "\n".join("%s\t%s\t%s" % (*p.split("-"), {"1-2": "30\t75", "1-3": "50\t60"}.get("-".join(sorted(p.split("-"))), "5\t75"))
                         for p in args["pairs"].split(","))


res = lambda fire, d: {"fire": fire, "cold": 75, "lightning": 75, "d": d}
results = {(0, "Ring 1"): res(75, 0), (1, "Ring 1"): res(50, 20), (2, "Ring 2"): res(75, 5), (3, "Ring 1"): res(75, 4)}
owners = [({"id": str(n)}, 10.0 * n, "") for n in (1, 2, 3)]
found = fu.best_pairs(PairEngine(), b"", "ring", results, owners, ["a", "b", "c"], [20, 100])
check("two rings can fix each other, and a pair that breaks something is left out", [(r[0], r[1], r[4]) for r in found] == [(30.0, 30.0, (1, 2))])
fu.gains, fu.problems, fu.combined = kept_gains, kept_problems, kept_combined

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
check("a corrupted rare is compared with corrupted rares", {state(q) for _, q in asked} == {"true"} and len(asked) == 3 and all("name" not in q for _, q in asked))
check("one far cheaper listing does not set the price", price_item.suggestion([1, 100, 105, 110]) == 105 and price_item.suggestion([90, 100]) == 100)
check("no listing, no price", price_item.suggestion([]) is None)

print("%d failure(s)" % len(failures))
sys.exit(1 if failures else 0)
