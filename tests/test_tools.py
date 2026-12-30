"""Offline tests of the comparisons, builds and reports; PoB and the network are not needed. Usage: python test_tools.py"""
import collections, os, subprocess, sys, tempfile, types
import xml.etree.ElementTree as ET

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from poe2.character import (augments, effects, gems, instills, passives, pob_sync, polish, requirements, simulate, skills, sockets, supports, timeless, weak_spots, wear,
                            weapon_sets, what_next)
from poe2.core import builds, config, measure, pob_engine, store
from poe2.crafting import corruption, craft_plan, crafting, sell_plan, worn as worn_items
from poe2.items import items, triage
from poe2.trade import combos, finish, listings, market, price_item, report, rolls as pricing, sales, worth
from poe2.trade.market import CATEGORIES

kept_data = tempfile.TemporaryDirectory()  # the sales and prices of the user are not touched
sales.FILE, combos.PRICES, worth.LISTINGS, worth.MODEL = (os.path.join(kept_data.name, name) for name in ("sales", "combos", "listings", "weights"))

failures = []


def check(label, condition):
    print(("PASS " if condition else "FAIL ") + label)
    if not condition:
        failures.append(label)


# two states: without and with a condition that holds part of the time
check("one state without a sometimes condition", measure.states("a", "") == ["a"])
check("the second state adds to the first", measure.states("a", "b") == ["a", "a,b"])
check("a bonus that needs a condition wins above an uptime", measure.breakeven([0, 16.7], [4.5, 4.5]) == "above 27% uptime")
check("a steady one wins below it", measure.breakeven([4.5, 4.5], [0, 16.7]) == "below 27% uptime")
check("better in both states is always better", measure.breakeven([5, 6], [4, 6]) == "always")
check("equal is never better", measure.breakeven([4, 4], [4, 4]) == "never")
check("one state gives always or never", (measure.breakeven([2], [1]), measure.breakeven([1], [2])) == ("always", "never"))
check("the average follows the uptime", measure.average([0, 10], 0.3) == 3 and measure.average([4]) == 4)
check("damage is averaged over the skills", measure.change([[110, 300]], [[100, 200]]) == [30.0] or abs(measure.change([[110, 300]], [[100, 200]])[0] - 30) < 1e-9)

# builds
BUILD = """<PathOfBuilding2><Items activeItemSet="2"><Item id="1">Old Hat</Item><Item id="2">Guide Jewel</Item><Item id="3">New Hat</Item>
<ItemSet id="1" title="A"><Slot name="Helmet" itemId="1"/><Slot name="Belt" itemId="1"/><Slot name="Jewel 5" itemId="2"/></ItemSet>
<ItemSet id="2" title="B"><Slot name="Helmet" itemId="3"/><Slot name="Jewel 5" itemId="1"/></ItemSet></Items>
<Config><Input name="%s"/></Config></PathOfBuilding2>"""
check("the active item set is read", builds.worn(ET.fromstring(BUILD % "x")) == {"Helmet": "New Hat", "Jewel 5": "Old Hat"})
dressed = ET.fromstring(builds.dress(BUILD % "guide", BUILD % "mine", "A"))
texts = {i.get("id"): i.text.strip() for i in dressed.iter("Item")}
worn = {s.get("name"): texts.get(s.get("itemId")) for s in dressed.find("Items").find("ItemSet").findall("Slot")}
check("own gear goes into the guide's set, an empty slot stays empty, jewels stay", worn == {
    "Helmet": "New Hat", "Belt": None, "Jewel 5": "Guide Jewel"})
check("own settings are used", [i.get("name") for i in dressed.iter("Input")] == ["mine"])
try:
    builds.dress(BUILD % "x", BUILD % "y", "C")
    named = False
except ValueError as error:
    named = "A, B" in str(error)
check("an unknown loadout is reported", named)


# passives
def node(name, damage, ids, neighbours=(), ehp=0.0, spirit=0):
    return {"name": name, "damage": [damage], "ehp": ehp, "ids": frozenset(ids), "neighbours": frozenset(neighbours), "effect": "",
            "short": 0, "spirit": spirit}


class FakeTree(passives.Tree):
    """Every point added is worth its node's own value."""
    short, spirit, uptime = 0, 0, 0.3
    values = {"1": 4, "2": 4, "3": 9, "4": 1}

    def __init__(self, have, near):
        self.have, self.near = have, near

    def together(self, changes):
        return [{"damage": [sum(self.values.get(i, 0) for i in add)], "ehp": 0.0, "short": 0,
                 "spirit": -5 if "9" in add else 0} for add, _ in changes]


tree = FakeTree([node("weak", -1, "a"), node("root", -1, "bc"), node("strong", -50, "d")],
                [node("good", 8, "12", "b"), node("cheap", 4, "4", "x")])
found = {(new["name"], tuple(sorted(r["name"] for r in removed))) for new, removed, _ in passives.pairs(tree)}
check("a swap refunds enough points", ("good", ("weak",)) not in found and ("cheap", ("weak",)) in found)
check("a path keeps the passive it starts from", not any(new == "good" and "root" in removed for new, removed in found))
check("a strong branch is never refunded", not any("strong" in removed for _, removed in found))
tree = FakeTree([node("costs spirit %d" % n, 0, "s%d" % n, spirit=-25) for n in range(5)] + [node("fits", -1, "f")], [node("new", 8, "4", "x")])
check("refunds that cost spirit do not crowd out the one that fits", "fits" in [r["name"] for _, removed, _ in passives.pairs(tree) for r in removed])
tree = FakeTree([], [node("a", 8, "12"), node("b", 9, "123"), node("c", 9, "39")])
check("the plan reuses points on a shared path", [(n["name"], cost) for n, cost, _ in passives.plan(tree, 3)] in (
    [("a", 2), ("b", 1)], [("b", 3)]))
lost = "25% increased Damage with Hits against Enemies affected by Elemental Ailments"
check("a refund that is free only while its condition is off is marked", "conditionEnemyShocked" in passives.not_counted(lost, "")
      and not passives.not_counted(lost, "conditionEnemyShocked") and not passives.not_counted("+5 to Dexterity", ""))
check("a plan does not overspend the spirit", "c" not in [n["name"] for n, _, _ in passives.plan(tree, 2)])

# prices and reports
known = {"liquid envy": 2.0, "diluted liquid ire": 1.0}
check("the emotions of a recipe are added up", instills.cost(["Envy", "Envy", "Ire"], known) == 5.0)
check("a missing price is not zero", instills.cost(["Envy", "Fear"], known) is None)
rows = [{"name": "Now", "damage": [0, 16.7], "ehp": 0, "short": 0, "recipe": ["Fear"], "effect": "x"},
        {"name": "Steady", "damage": [4.5, 4.5], "ehp": 0, "short": 0, "recipe": ["Envy"], "effect": "y"}]
text = instills.report("Now", rows, known, "", "conditionEnemyElectrocuted")
check("the report compares with the worn notable", "below 27% uptime" in text and "price unknown" in text)
check("an instill over the budget is left out", "Steady" not in instills.report("Now", rows, known, "", "s", max_price=1))
rows = [{"socket": 1, "name": n, "effect": "e", "unread": u, "dps": [0.0], "ehp": s, "score": s, "broken": b} for n, s, u, b in (
    ("Good", 5.0, "", []), ("Broken", 9.0, "", ["fire res 75 -> 60"]), ("Silent", 0.0, "e", []))]
text = augments.report("body", ["None"], rows, {"good": 3, "broken": 3, "silent": 3})
check("augments that break something are marked", "BREAKS: fire res" in text and "In the empty socket" in text)
check("the best augment for its price is named", "BEST FOR ITS PRICE: +5.0" in text)
two = [dict(rows[0], name="Dear", score=0.7), dict(rows[0], name="Cheap", score=0.2)]
check("a cheap augment beats a dear one that gives little more", augments.best_value(two, lambda r: {"Dear": 667, "Cheap": 6}[r["name"]])["name"] == "Cheap"
      and augments.best_value(two[:1], lambda r: 667) is None)
mine = augments.report("body", ["Old"], two, {"dear": 667, "cheap": 40}, owned=["Dear", "Wand Rune"])
check("an owned augment is free, one that does not fit is named", "owned | Dear" in mine.split("BEST FOR ITS PRICE")[1].split("\n")[0]
      and "Do not fit this item or are worn already: wand rune" in mine)
check("gains of two sockets are not to be added", "do not add up" in text)
check("augments PoB cannot count are listed apart", "judge the text" in text and "Silent" in text.split("judge the text")[1])

row = dict.fromkeys(measure.FIELDS, 75)
check("worse mana is pointed out, better mana is not", "mana +0/s -> -25/s" in "".join(measure.cautions(dict(row, manacost=100), row))
      and measure.cautions(dict(row, manacost=50), row) == [])
check("a smaller largest hit is pointed out", "physical hit survived 75 -> 60" in "".join(measure.cautions(dict(row, physhit=60), row)))


saved_rows = {"jewel": {"time": 1000, "build": "b", "rows": [{"broken": [], "ex": 5, "old": old + ", Diamond", "name": "New", "base": "Diamond",
              "dps": [5], "ehp": 0, "slot": "Jewel 1", "runes": "", "link": ""} for old in ("Sold", "Kept")]}}
real_load, store.load = store.load, lambda path: saved_rows
check("an upgrade over an item that was replaced is not offered",
      [r["how"] for r in what_next.listed("b", 10, 1000, b"worn: Kept")] == ["Jewel 1, in place of Kept, Diamond | "])
check("an item that is worn by now is not offered again", what_next.listed("b", 10, 1000, b"worn: Kept, New") == [])
store.load = real_load


jewel_rows = {("mod", "Emerald", kind, group, text): {"score": 1.0 + gain, "broken": broken} for kind, group, text, gain, broken in (
    ("Prefix", "a", "Best", 3, []), ("Prefix", "a", "Same group", 2.9, []), ("Prefix", "b", "Second", 2, []), ("Prefix", "c", "Third prefix", 1.5, []),
    ("Suffix", "d", "Breaks", 5, ["fire res 75 -> 60"]), ("Suffix", "e", "Suffix", 1, []), ("Suffix", "f", "Nothing", 0, []))}
check("a jewel gets the best modifiers it can really have", sockets.jewels(jewel_rows, 1.0) == [("Emerald", ["Best", "Second", "Suffix"])])
offered = sockets.offer({"socket": "7", "points": 1, "base": "Emerald", "mods": ["A", "B"], "score": 5.0, "damage": 5.0, "ehp": 0.0, "calm": 0.0})
craft = dict(kind="craft", slot="Boots", way="reforge", takes="2 x Undying Hide", price=None, better=0.2, worse=0.0, mean=0.4, marked=["Rarity"], blind=["Rarity"])
risky = dict(craft, slot="Helmet", way="desecrate", takes="Preserved Rib", price=6, better=0.12, worse=0.51, mean=0.1, marked=[], blind=[])
check("a craft that harms more often than it helps is not advised", [worn_items.worthwhile(c) for c in (craft, risky, dict(craft, mean=-0.1))] == [True, False, False])
told = what_next.report([], [], [], {"conditions": "", "sometimes": "", "uptime": 0.3}, 100, crafts=[craft, risky, {"kind": "craft note", "text": "Belt: has a fractured modifier"}])
check("what_next names bones and reforging without being asked", "Boots, reforge | better 20%" in told and "Not worth it: Helmet desecrate" in told
      and "Belt: has a fractured modifier" in told and "PoB counts nothing for Rarity" in told)
shown = what_next.report([offered], [], [], {"conditions": "", "sometimes": "", "uptime": 0.3}, 100)
check("a jewel socket nearby is listed with its cost and left out of the total", "1 new passive point and a jewel | Emerald in a new jewel socket #7" in shown
      and "not in the total" in shown and what_next.choose([offered], 100) == [])


with tempfile.TemporaryDirectory() as folder:
    path = os.path.join(folder, "scan.txt")
    counts = []
    for size in ("", " 1x1"):
        with open(path, "w", encoding="utf-8") as f:
            f.writelines("===== tab %d,4%s =====\nRarity: Normal\nRuby Charm\n" % (row, size) for row in (10, 11))
        counts.append(len(items.read_items(path)))
check("equal items side by side are two when their size is known", counts == [1, 2])


read = crafting.identify([("", "+5 to A"), ("", "+5 to B"), ("", "+180 to Accuracy Rating")], [
    ("Prefix", "a", 1, "+(1-9) to A"), ("Prefix", "b", 1, "+(1-9) to B"), ("Prefix", "low", 1, "+(80-100) to Accuracy Rating"),
    ("Prefix", "high", 1, "+(80-100) to Accuracy Rating"), ("Suffix", "end", 1, "+(80-100) to Accuracy Rating")], 3)
check("an item is never read with more prefixes than it can have", sorted(a[0] for a, _, _ in read) == ["Prefix"] * 3 + ["Suffix"])


class Hit:
    """A passive with 100% more EHP while not hit recently and 30% less after a hit; another one always gives 10%."""
    def run(self, script, xml, args):
        hurt = measure.HIT in (args.get("conditions") or "")
        ehp = {"calm": 70 if hurt else 200, "always": 110}
        if script == "combos.lua":
            return "0\t100\t100\t0\t0\n1\t100\t%d\t0\t0" % ehp["calm"]
        return "\n".join(["base\t100\t100\t0\t0\t5\t90"] + ["near\t%s\t100\t%d\t0\t0\t1\t2\t" % one for one in ehp.items()])


tree = passives.Tree(Hit(), "", 5)
check("defence that a hit takes away does not count", {n["name"]: round(n["ehp"]) for n in tree.near} == {"calm": -30, "always": 10}
      and round(tree.together([(["1"], [])])[0]["ehp"]) == -30)
check("what holds only while not hit is still named", "+100.0% while not hit" in measure.unless_hit(tree.near[0]) and not measure.unless_hit(tree.near[1]))


class Worn:
    def run(self, script, xml, args):
        line = lambda dps, **more: "\t".join(str(dict(row, dps=dps, ehp=100, short=0, **more)[f]) for f in measure.FIELDS)
        return "\n".join(["base\t" + line(100), "gem\t1\tArrow\t18\tskill\t19\t" + line(105), "gem\t1\tArrow\t18\tskill\t20\t" + line(106),
                          "gem\t2\tQuiet\t1\tspirit\t2\t" + line(100), "runeforge\tBoots\tOld\tNew\tid\t" + line(104, fire=60),
                          "catalyst\tRing 1\tR\t5\tReaver\t" + line(102), "quality\tBoots\tB\t8\t" + line(103)])


GAIN = {"a": 5, "b": 4, "c": 3}
clash = lambda some: [([sum(GAIN[s] for s in some[:n]) - (6 if {"a", "c"} <= set(some[:n]) else 0)], 0.0, []) for n in range(1, len(some) + 1)]
check("a step that works against the others is left out", what_next.settle(["a", "b", "c"], clash) == (["a", "b"], clash(["a", "b"])))
count = len(config.SKILLS)
numbers = lambda light, pool_: [0.0] * count + [pool_, 0.0, 0.0, 0.0, 75.0, 75.0, light, 0.0, 0.0]
shield = crafting.Shield([[(75, (1.0,))], [(75, (1.0,))], [(45, (1.0,)), (60, (1.1,)), (75, (1.2,))]])
capped = crafting.Judge(numbers(75.0, 1.2), shield.without(numbers(45.0, 1.0)), 0, shield)
gem = lambda: crafting.Mod("Suffix", "L", 1, 1, ("+30% to Lightning Resistance",), tuple(a - b for a, b in zip(shield.without(numbers(75.0, 1.2)), shield.without(numbers(45.0, 1.0)))), False)
check("resistance over the cap adds no EHP", abs(capped.score(capped.total([gem()]))) < 1e-9 and abs(capped.score(capped.total([gem(), gem()]))) < 1e-9)
check("Verisium costs are read per base", polish.forge_costs("<a>Runeforged Adorned Coat</a> Ward: 344 Runeforging: <a>Adorned Coat</a>, <b>Verisium</b> 400 "
      "Runeforging: <a>Lost Thing</a>, Verisium 9") == {"Runeforged Adorned Coat": 400})
done = subprocess.run([sys.executable, "-c", """
from poe2.server import pob_mcp as s
same, old = s.CODE.fresh(), s.CODE.tools
s.CODE.seen = 0
print(same, s.CODE.fresh(), s.CODE.tools is not old, len(s.handle("tools/list", {})["tools"]) == len(old.TOOLS))
kept = s.CODE.tools
s.CODE.seen, s.importlib.import_module = 0, lambda name: 1 / 0
print(s.CODE.fresh(), s.CODE.tools is kept)
"""], capture_output=True, encoding="utf-8", cwd=config.ROOT)
check("the server loads changed files, and keeps the old ones if they do not load", done.stdout.split() == ["False", "True", "True", "True", "False", "True"])
own = lambda name, better: ({"name": name, "ids": frozenset([name]), "neighbours": frozenset("x")}, [{"name": "old"}], frozenset(["r" + name]), {"score": better})


class OneSkill:
    score = staticmethod(lambda row: row["score"])
    allowed = staticmethod(lambda row: True)

    @staticmethod
    def together(changes):
        return [{"score": 3.0 * len(add)} for add, _ in changes]


real, weapon_sets.best_swaps = weapon_sets.best_swaps, lambda tree: [own("a", 5), own("b", 4), own("c", 3)]
check("a second weapon set is for what suits one skill only", sorted(s[0] for s in weapon_sets.specialise(OneSkill, {"a": 4.8})) == ["b", "c"]
      and len(weapon_sets.specialise(OneSkill, {}, most=1)) == 1)
weapon_sets.best_swaps = real
sockets = [{"id": "7", "worn": "J", "notables": ["A", "B"], "small": 3, "keystones": "", "lost": ([-6.0], 0.0, -6.0, []), "seen": None,
            "groups": {"kalguur": [(5.0, 5.0, 0.0, "Good", "t", False), (1.0, 1.0, 0.0, "Poor", "t", True)]}}]
check("a Timeless jewel is weighed against what it takes away", "an average jewel +0.0 in all, the best one imaginable +0.0" in timeless.report(sockets))
rows = polish.rank(Worn(), b"", {"uncut skill gem (level 19)": 10, "uncut skill gem (level 20)": 1200, "armourer's scrap": 2})
check("the level worth its price is offered, and nothing without a price or that breaks something",
      [(r["name"], r["price"]) for r in polish.best(rows)] == [("Arrow to level 19", 10), ("B to 20% quality", 24)])
check("a level that PoB does not count is named apart", "Quiet to level 2" in polish.report(rows).split("No gain")[1])
check("a complete set has nothing missing", simulate.missing(dict(row, short=0, spirit=0, charms=2, charmslots=3)) == [])
check("missing resistance, attributes and spirit are named", len(simulate.missing(
    dict(row, cold=25, short=12, spirit=-152, charms=2, charmslots=3))) == 3)

report.SEARCHED = os.path.join(tempfile.mkdtemp(), "page.html")
with open(report.listings_page("a <b>", [("<i>", "1 chaos", ["<u>"], 'https://x/?"')]), encoding="utf-8") as f:
    page = f.read()
check("the search page escapes listing text", "<i>" not in page and "<u>" not in page and "&lt;b&gt;" in page)

with tempfile.TemporaryDirectory() as folder:
    path = os.path.join(folder, "b.xml")
    with open(path, "w", encoding="utf-8") as f:
        f.write("""<P><Build level="5"/><Tree activeSpec="1"><Spec nodes="1,2"/></Tree><Skills/><Items activeItemSet="1">
<Item id="1">Rarity: RARE\nCharm\nSolar Amulet\nRune: Good Rune\n{enchant}Allocates Stormkeeper</Item>
<ItemSet id="1"><Slot name="Amulet" itemId="1"/></ItemSet></Items></P>""")
    check("an import shows augments and the instilled notable", pob_sync.summary(path)[2] == {
        "Amulet": "Charm, Solar Amulet [Good Rune, Allocates Stormkeeper]"})

# crafting
check("sources that order a hybrid differently agree", crafting.template("(5-7)% increased Light Radius\x1f+(10-20) to Accuracy Rating")
      == crafting.template("+# to Accuracy Rating, #% increased Light Radius"))
check("the middle of a range", crafting.middle("Adds (1-10) to (157-197) Lightning Damage") == "Adds 6 to 177 Lightning Damage")
AFFIXES = [("Prefix", "Phys", 60, "(135-154)% increased Physical Damage"), ("Prefix", "Phys", 46, "(110-134)% increased Physical Damage"),
           ("Prefix", "Hybrid", 54, "(45-54)% increased Physical Damage\x1f+(98-123) to Accuracy Rating"),
           ("Prefix", "Accuracy", 48, "+(168-236) to Accuracy Rating"), ("Suffix", "Dex", 44, "+(21-24) to Dexterity")]
own = crafting.identify([("", "140% increased Physical Damage"), ("", "+183 to Accuracy Rating"), ("fractured", "+22 to Dexterity")], AFFIXES, 3)
check("plain modifiers are recognised", [a[1:3] for a, _, _ in own] == [("Phys", 60), ("Accuracy", 48), ("Dex", 44)] and own[2][2] == "fractured")
own = crafting.identify([("", "190% increased Physical Damage"), ("", "+110 to Accuracy Rating")], AFFIXES, 3)
check("a sum of two modifiers is taken apart", sorted(a[1] for a, _, _ in own) == ["Hybrid", "Phys"] and sum(
    int(line.split("%")[0]) for _, lines, _ in own for line in lines if "%" in line) == 190)
own = crafting.identify([("", "150% increased Physical Damage"), ("", "+110 to Accuracy Rating")], AFFIXES + [
    ("Prefix", "Phys", 33, "(85-109)% increased Physical Damage"), ("Prefix", "Accuracy", 26, "+(85-123) to Accuracy Rating")], 3, notes := [])
check("a text with two readings is reported", len(notes) == 1 and "Ctrl+Alt+C" in notes[0])
text = crafting.one_by_one("""Sockets: S
--------
{ Implicit Modifier }
+10% to Fire Resistance
--------
{ Fractured Prefix Modifier "Heavy" (Tier: 7) \u2014 Damage, Physical }
63(50-64)% increased Physical Damage
{ Prefix Modifier "Champion's" (Tier: 1) \u2014 Damage }
77(75-79)% increased Physical Damage
+183(175-200) to Accuracy Rating""")
check("an advanced copy is read", text.splitlines()[2:] == ["+10% to Fire Resistance (implicit)", "--------",
      "63% increased Physical Damage (fractured)", "77% increased Physical Damage", "+183 to Accuracy Rating"])
own = crafting.identify([("", "63% increased Physical Damage"), ("", "77% increased Physical Damage"), ("", "+183 to Accuracy Rating")], [
    ("Prefix", "Phys", 8, "(50-64)% increased Physical Damage"),
    ("Prefix", "Hybrid", 81, "(75-79)% increased Physical Damage\x1f+(175-200) to Accuracy Rating")], 3, notes := [])
check("the same line twice is two modifiers", [a[1] for a, _, _ in own] == ["Phys", "Hybrid"] and not notes)
own = crafting.identify([("", "+22 to Dexterity"), ("", "Something new 5")], AFFIXES, 3)
check("an unknown modifier is kept as unknown", [a and a[1] for a, _, _ in own] == ["Dex", None])


def rolls(side, group, level, weight, gain, fractured=False):
    return crafting.Mod(side, group, level, weight, (group,), (gain,) * len(config.SKILLS) + (0.0,) * 9, fractured)


pool = [rolls("Prefix", "A", 1, 100, 0.0), rolls("Prefix", "A", 60, 100, 0.2), rolls("Prefix", "B", 20, 100, 0.0), rolls("Suffix", "C", 1, 100, 0.1)]
bench = crafting.Bench(pool, 1)
kept = rolls("Prefix", "K", 1, 0, 0.0, True)
check("a full side gets nothing more", bench.add([kept]) == [kept, pool[3]])
check("Chaos never removes a fractured modifier", all(kept in bench.chaos([kept, pool[3]]) for _ in range(50)) and bench.chaos([kept]) == [kept])
check("the least level leaves the highest tier of a low group", bench.choices([], 50)[0] == pool[1:])
check("free places are filled", {m.side for m in bench.fill([])} == {"Prefix", "Suffix"})
found = [(1, []), (3, []), (None, []), (None, [])]
check("odds count successes and the orbs spent", crafting.odds(found, 3) == (0.5, 2.5) and crafting.odds(found, 2) == (0.25, 1.75))
worn = [0.0] * (len(config.SKILLS) + 1) + [0, 4, 0, 90, 75, 60, 130, 5]
judge = crafting.Judge(worn, worn)
check("equal items score zero", judge.score(judge.total([])) == 0 and not judge.missing(worn))
check("lost speed and resistance under the cap are named", judge.missing(worn[:-5] + [80, 70, 60, 120, 0]) == ["5 cold res", "10 movement speed"])
check("spare attributes are allowed for", crafting.Judge(worn, worn, 20).missing(worn[:-7] + [-15] + worn[-6:]) == [])
essence = rolls("Suffix", "E", 72, 0, 0.3)
essence = essence._replace(made="crafted")
hidden = rolls("Suffix", "H", 65, 1, 0.4)._replace(made="desecrated")
item = {"mods": [kept, pool[3]], "limit": 1, "class": "Bow", "level": 80, "essences": [("Perfect E", essence)], "desecrated": [("amanamu", hidden)]}
prices = {"perfect e": 5, "omen of dextral crystallisation": 5, "chaos orb": 1, "preserved jawbone": 1, "omen of the liege": 1, "crimson iron": 1}
craft = craft_plan.Steps(item, judge, bench, prices)
check("an essence on a full side needs the omen", craft.essence(essence, None)([pool[0], pool[3]]) is None
      and craft.essence(essence, "Suffix")([kept, pool[3]]) == [kept, essence])
check("only one essence modifier fits on an item", craft.essence(essence, "Suffix")([kept, essence]) is None)
check("a bone on a full item replaces a modifier that is not fractured", craft.desecrate(0, None, "amanamu")([kept, pool[3]]) == [kept, hidden])
check("only one desecrated modifier fits on an item", craft.desecrate(0)([kept, hidden]) is None)
check("a lord without a modifier for that side is no step", craft.desecrate(0, "Prefix", "amanamu")([pool[3]]) is None)
check("fractured items cannot be reforged", craft.reforge(0, 1)([kept]) is None and craft.reforge(0, 1)([pool[3]])[0].fractured)
twice = craft.exalt_twice(0)([])
check("Greater Exaltation adds two modifiers, or is no step with one free place", len(twice) == 2 and craft.exalt_twice(0)([pool[0]]) is None)
check("with a side omen both have to fit on that side", craft.exalt_twice(0, "Suffix")([]) is None)
omens = dict(prices, **{"exalted orb": 1, "omen of greater exaltation": 5, "omen of dextral exaltation": 11})
check("the price of every omen counts", {s.name: s.cost for s in craft_plan.Steps(item, judge, bench, omens).every(100)}.get(
    "Exalted Orb + Omen of Greater Exaltation + Omen of Dextral Exaltation") == 17)
blood = rolls("Suffix", "V", 65, 1, 0.5, True)._replace(made="bloodforged")
vial = craft_plan.Steps(dict(item, bloodforged=[blood]), judge, bench, dict(prices, bloodvial=50))
check("a Bloodvial replaces a suffix once", vial.bloodvial([kept, pool[3]]) == [kept, blood] and vial.bloodvial([kept, blood]) is None
      and vial.bloodvial([kept]) is None)
check("a Bloodvial needs a price", "Bloodvial" in [s.name for s in vial.every(100)] and "Bloodvial" not in [s.name for s in craft.every(100)])
four = [pool[0], pool[2], pool[3], rolls("Suffix", "D", 1, 1, 0.0)]
broken = craft.fracture(four)
check("a Fracturing Orb locks one of at least four modifiers, once", sum(m.fractured for m in broken) == 1 and len(broken) == 4
      and craft.fracture(broken) is None and craft.fracture(four[:3]) is None and craft.fracture(four[:3] + [hidden]) is None)
check("Chaos after fracturing stops at the goal", (lambda c: setattr(c, "good", lambda mods: True) or sorted(m.group for m in c.fracture_then(0, 5)(four)))(
    craft_plan.Steps(item, judge, bench, prices)) == ["A", "B", "C", "D"])
tagged = crafting.Bench([rolls("Prefix", "F", 1, 100, 0.1)._replace(tags=("fire",)), rolls("Prefix", "G", 1, 100, 0.0)], 1, seed=3)
warm = craft_plan.Steps(dict(item, **{"class": "Ring"}), judge, tagged, prices)
share = sum(warm.catalysed("fire", 0)([])[0].group == "F" for _ in range(2000)) / 2000
check("a catalyst makes its modifiers five times as likely", abs(share - 5 / 6) < 0.04 and warm.favoured() == ["Xoph's"] and craft.favoured() == [])
plain = dict(item, mods=[], rarity="NORMAL", upgrades=[("Greater E", essence)])
white = craft_plan.Steps(plain, judge, crafting.Bench(pool, 3), dict(prices, **{"orb of transmutation": 1, "orb of augmentation": 1, "regal orb": 2, "greater e": 3}))
opens = {s.name: s for s in white.every(100)}
made = opens["Orb of Transmutation, Orb of Augmentation, Regal Orb"]
check("a Normal item becomes Rare first", made.cost == 4 and len(made.act(plain["mods"])) == 3 and opens["Chaos Orb"].act(plain["mods"]) is None
      and essence in (opens["Orb of Transmutation, Orb of Augmentation, Greater E"].act(plain["mods"]) or [essence]))
check("only the untouched item is made Rare", made.act([kept]) is None)
names = [s.name for s in craft.every(100)]
check("steps need a known price", "Chaos Orb" in names and "Greater Chaos Orb" not in names and "Chaos Orb" not in [s.name for s in craft.every(0.5)])
check("Crimson Iron is left out over item level 64", not any("Crimson" in n for n in names))
Try = craft_plan.Try
tries = [Try([(0, -5, 1), (1, 3, 50)], True, False, []), Try([(0, -5, 1), (1, -9, 50)], False, False, [])] * 10
check("a gate stops the tries that do not pay", craft_plan.gates(tries, 2, 100)[1] == 3)
check("a step that never pays is never taken", craft_plan.gates(tries, 2, 10)[1] == float("inf"))
plans = craft_plan.search(craft, 40, 100)
check("a plan is found and stays within the price", plans and plans[0].chance > 0 and "ex per success" in "".join(craft_plan.report(plans, item["mods"], 40, 100, [(1, 1)] * 3)))
SITE = {"mgroups": {"seq": [{"id_mgroup": "1", "name_mgroup": "Base"}, {"id_mgroup": "9", "name_mgroup": "Essence"}]},
        "modifiers": {"seq": [{"id_modifier": i, "id_mgroup": g, "affix": "suffix", "name_modifier": "+# to Dexterity"} for i, g in (("5", "1"), ("6", "9"))]},
        "basemods": {"20": ["5", "6"]}, "tiers": {i: {"20": [{"ilvl": "44", "weighting": w}]} for i, w in (("5", "1000"), ("6", "1"))},
        "bitems": {"seq": [{"name_bitem": "Gemini Bow", "id_base": "20"}]}}
check("only orb weights are read from the site", crafting.condense(SITE) == {
    "bases": {"Gemini Bow": "20"}, "weights": {"20": {"suffix|# to dexterity|44": 1000.0}}})

# the working copy
check("an augment names its socket", wear.augment("Greater Adept Rune @ Body Armour 2") == "Body Armour\t2\tGreater Adept Rune")
check("without a number it is the first socket", wear.augment("X @ Helmet") == "Helmet\t1\tX" and wear.augment("X @ Weapon 1") == "Weapon 1\t1\tX")
check("a weapon socket has its own number", wear.augment("X @ Weapon 1 2") == "Weapon 1\t2\tX")
listing = {"rarity": "Rare", "name": "N", "typeLine": "Bow", "sockets": [{}, {}], "socketedItems": [{"socket": 1, "typeLine": "Iron Rune"}]}
check("a listing keeps its rune names only when asked", "Sockets: S S\nRune: None\nRune: Iron Rune" in listings.pob_text(listing, named=True)
      and "Rune:" not in listings.pob_text(listing))
SAVED = """<P><Build level="5"/><Items activeItemSet="1"><Item id="1">Rarity: RARE\nA\nB</Item><ItemSet id="1"><Slot name="Belt" itemId="1"/></ItemSet>
</Items><Skills/><Tree activeSpec="1"><Spec nodes="%s"/></Tree></P>"""
with tempfile.TemporaryDirectory() as folder:
    for name, nodes in (("a", "1,2"), ("b", "1,2"), ("c", "1,2,3")):
        with open(os.path.join(folder, name), "w") as f:
            f.write(SAVED % nodes)
    differ = lambda x, y: "NOTHING CHANGED" in pob_sync.diff(os.path.join(folder, x), os.path.join(folder, y))
    check("an unchanged import is pointed out", differ("a", "b") and not differ("a", "c"))
builds.WORKING = os.path.join(tempfile.gettempdir(), "no such working copy.xml")
try:
    builds.build_path("working")
    told = False
except ValueError as error:
    told = "wear_items" in str(error)
check("a missing working copy is explained", told)

# requirements
rune = lambda slot, score, old="None", broken=(): {"slot": slot, "socket": 1, "old": old, "new": "Greater Adept Rune", "dps": [0.0], "ehp": 0.0,
                                                   "score": score, "broken": list(broken)}
facts = {"slot": None, "have": {"Str": (45, 45, 0), "Dex": (143, 163, 163), "Int": (37, 25, 0)}, "empty": {"Dex": (112, 100)},
         "nodes": [("1", "Int", "A"), ("2", "Int", "B"), ("3", "Int", "C"), ("4", "Str", "D")],
         "switch": {}, "runes": [rune("Boots", 0, broken=["fire res 75 -> 65"]), rune("Gloves", -1), rune("Helmet", -5)]}
ways = requirements.solve(facts, "Dex")
check("only spare passives are switched", [(c, g) for c, _, g in ways] == [(1, [("Int", 2)]), (2, [])])
check("runes go where the loss is smallest", [r["slot"] for r in ways[1][1]] == ["Gloves", "Helmet"])
check("a valuable rune is replaced last", requirements.choices(dict(facts, runes=[rune("Gloves", 0, "Dear"), rune("Helmet", -1)]), "Dex",
                                                              {"dear": 100})[0]["slot"] == "Helmet")
check("nothing missing needs nothing", requirements.solve(facts, "Int") == [])
check("the item's own attributes are not counted while equipping", requirements.at_equip(facts, "Dex", 20) == (31, 43)
      and requirements.at_equip(facts, "Str", 0) == (0, 0))

# gem quality
gem = {"skill": "A", "gem": "A", "level": "18", "quality": 0, "damage": 6.0, "ehp": 0.0, "effect": "x"}
check("a prism gives 5% quality", [gems.prisms(dict(gem, quality=q)) for q in (0, 5, 18, 20)] == [4, 3, 1, 0])
text = gems.report([gem, dict(gem, gem="Rod", damage=0.0, effect="more bursts")], 4)
check("an effect PoB does not count is not called worthless", "~16 ex" in text and "more bursts" in text.split("No effect in PoB")[1])

# corruption
row = lambda text, score: (text, [score], 0.0, score, 0)
outcomes = {"enchant": [row("a", 6), row("b", 0)], "socket": [row("rune", 2)], "without": [row("x", -20), row("y", -10)]}
check("the four outcomes are averaged", corruption.expected(outcomes) == (0.0, 3.0, 2.0, -30.0))
text = corruption.report({"name": "N", "slot": "S"}, outcomes)
check("the odds are named as unofficial", "about -6.2" in text and "GGG publishes no numbers" in text)

# everything in one list
def step(kind, name, damage, price, *place, ehp=0.0):
    return {"kind": kind, "name": name, "score": damage + ehp / 2, "damage": damage, "ehp": ehp, "price": price, "how": "", "step": (kind,) + (place or ("", ""))}


offers = [step("instill", "Cheap", 1.6, 20), step("instill", "Chakra", 4, 90), step("passives", "Chakra #7", 2.4, 0), step("passives", "Other #8", 2, 0),
          step("augment", "Rune", 5, 30, "Helmet", "1 Rune"), step("augment", "Rune", 4, 30, "Boots", "1 Rune"), step("quality", "Gem", 2, 500)]
names = [(r["kind"], r["name"]) for r in what_next.choose(offers, 1000)]
check("the better gain after its price is taken, not the cheapest", ("instill", "Chakra") in names and ("instill", "Cheap") not in names)
check("a notable is not taken twice", ("passives", "Other #8") in names and ("passives", "Chakra #7") not in names)
check("a unique rune is used once and a poor deal is left", names.count(("augment", "Rune")) == 1 and ("quality", "Gem") not in names)
check("the budget holds", sum(r["price"] for r in what_next.choose(offers, 100)) <= 100)
tank = [step("passives", "Tank #1", 0, 0, ehp=20), step("passives", "Hit #2", 5, 0)]
check("damage first ignores a purely defensive step", [what_next.choose(tank, 0, first)[0]["name"] for first in (False, True)] == ["Tank #1", "Hit #2"])

# combinations buyers look for
class FakeMarket:
    league = "L"

    def divine(self):
        return 300.0

    def filters(self, item):
        return [("explicit.x", 1.0)], []


BOW = """Item Class: Bows
Rarity: Rare
Name
Bow
--------
Quality: +10% (augmented)
Physical Damage: 154-264 (augmented)
Attacks per Second: 1.32
--------
Item Level: 80
--------
20% increased Physical Damage (rune)
--------
80% increased Physical Damage
Adds 5 to 15 Physical Damage
10% increased Attack Speed"""
base = combos.base_values(BOW)
check("the damage of the base is found under quality, runes and modifiers", abs(base["phys"] - 85) < 0.01 and abs(base["speed"] - 1.2) < 1e-6)
have = combos.features(["80% increased Physical Damage", "Adds 5 to 15 Physical Damage", "10% increased Attack Speed"], base, ["20% increased Physical Damage (rune)"])
check("weapon damage is given at 20% quality, as the trade site does", abs(have["pdps"] - 95 * 2 * 1.2 * 1.32) < 0.01)
have = combos.features(["+30% to Fire Resistance", "+10% to all Elemental Resistances", "+20% to Chaos Resistance"], {}, ["+15% to Cold Resistance (implicit)"])
check("implicits count for the total resistance, chaos does not", have["resistance"] == 75)
have = combos.features(["89% increased Evasion and Energy Shield", "+20 to maximum Energy Shield", "45% increased Energy Shield Recharge Rate"], {"es": 30, "quality": 1.2})
check("hybrid defences count and the recharge rate does not", abs(have["es"] - 50 * 1.89 * 1.2) < 0.01)
combo = combos.Combo("Belts", "c", (("+# to maximum Life", 100), ("resistance", 70)))
check("a combination needs every part", combos.fits(combo, {"# to maximum life": 100, "resistance": 70})
      and not combos.fits(combo, {"# to maximum life": 200, "resistance": 69}))
book = combos.Book(FakeMarket())
rows = [c for kind in book.combos.values() for c in kind]
check("every listed combination has a known class and its modifiers can be read back", all(c.kind in CATEGORIES and all(
    k in combos.TOTALS or k in combos.SHOWN or combos.features([k.replace("#", "5")], {}).get(combos.key_of(k.replace("#", "5"))) == 5
    for k, _ in c.needs) for c in rows))
check("no combination is listed twice", len({(c.kind, c.needs) for c in rows}) == len(rows))
belts = {c.name: c for c in book.combos["Belts"]}
now = combos.time.time()
prices = book.league["prices"]
prices[book.id(belts["life and three resistances"])] = {"time": now, "price": 300.0}
prices[book.id(belts["life and two resistances"])] = {"time": now - 8 * 24 * 3600, "price": 30.0}
check("a price of last week is not used", book.price(belts["life and three resistances"]) == 300 and book.price(belts["life and two resistances"]) is None)
BELT = "Item Class: Belts\nRarity: Rare\nName\nPlate Belt\n--------\nItem Level: 80\n--------\n+120 to maximum Life\n+40%% to Fire Resistance\n+%d%% to Cold Resistance"
check("the triage points at an item one modifier short", "one modifier short" in combos.chance(book, items.parse(BELT % 30))[0])
check("but not when one modifier cannot be enough", combos.chance(book, items.parse(BELT % 5)) is None)
check("and at one that has the combination", combos.chance(book, items.parse(BELT % 60))[1])
check("a corrupted item is left alone", combos.chance(book, items.parse(BELT % 30 + "\n--------\nCorrupted")) is None)
cheap = [{"a": 1, "b": 1}] * 5 + [{"c": 1}] * 15
dear = [{"b": n, "c": 5, "a": 1} for n in range(8)] + [{"a": 1}] * 12
learned = dict(combos.pairs(cheap, dear))
check("learned pairs are common on expensive items and rare on cheap ones", (("b", 2), ("c", 5)) in learned and not any({"a", "b"} == {k for k, _ in p} for p in learned))

# sell or improve first
life = crafting.Mod("Prefix", "Life", 1, 0, ("+120 to maximum Life",), (), False)
fire = crafting.Mod("Suffix", "Fire", 1, 0, ("+40% to Fire Resistance",), (), False)
cold = crafting.Mod("Suffix", "Cold", 1, 50, ("+40% to Cold Resistance",), (), False)
junk = crafting.Mod("Suffix", "Junk", 1, 50, ("+5 to Strength",), (), False)
belt = {"kind": "Belts", "title": "B", "rarity": "Rare", "class": "Belt", "level": 80, "limit": 3, "mods": [life, fire], "pool": [cold, junk], "essences": [],
        "desecrated": [], "values": {}, "fixed": [], "notes": []}
offers = [(combo, 100.0)]
buyers = sell_plan.Buyers(belt, offers, 10)
check("an item is worth its best combination", buyers.price([life, fire, cold]) == 100 and buyers.price([life, fire, junk]) == 10)
check("without its own modifiers the price of the item is gone", buyers.price([fire, junk]) == 0)
bench = crafting.Bench(belt["pool"], 3)
exalt = craft_plan.Step("Exalted Orb", 1.0, lambda mods: (lambda more: more if len(more) > len(mods) else None)(bench.add(mods)))
plan = sell_plan.judge([exalt], buyers, belt["mods"], 8000)
check("the net profit is the income minus the cost", abs(plan.net - (0.5 * 90 * buyers.sells_at - 1)) < 2.5 and plan.worse == 0)
twice = sell_plan.judge([exalt, exalt], buyers, belt["mods"], 8000)
check("a second orb is used only when the first one missed", 1.4 < twice.cost < 1.6 and twice.net > plan.net)
ruin = craft_plan.Step("Ruin", 0.0, lambda mods: [junk])
check("a finished item is not spoiled", sell_plan.judge([exalt, ruin], buyers, belt["mods"], 4000).worse < 0.6
      and sell_plan.stops([[([life, fire], 0), ([life, fire, cold], 1), ([junk], 0)]] * 4, buyers.price, 2)[1] == 100)
best, lean, _ = sell_plan.search([exalt, ruin], buyers, belt["mods"], 100)
check("the search finds the plan", best and [s.name for s in best.steps][:2] == ["Exalted Orb"] * 2)
check("a plan that does not pay is not offered", sell_plan.search([ruin], buyers, belt["mods"], 100)[:2] == (None, None))
text = sell_plan.report(belt, FakeMarket(), 10, "x", (best, lean, best.net), offers, 0, 100, None)
check("the report gives the profit, the risk and when to stop", "net about" in text and "ends below" in text and "only while it would list" in text)
text = sell_plan.report(belt, FakeMarket(), 0, "fewer than three similar listings", (best, lean, best.net), offers, 0, 100, None)
check("without a price nothing is recommended", "DO NOT CRAFT YET" in text)
magic = dict(belt, rarity="Magic")
known = {"regal orb": 1.0, "exalted orb": 1.0, "chaos orb": 1.0}
steps = {s.name: s for s in sell_plan.available(magic, sell_plan.Buyers(magic, offers, 1), known, 100)}
check("a Magic item becomes Rare before anything else", steps["Exalted Orb"].act(magic["mods"]) is None and len(steps["Regal Orb"].act(magic["mods"])) == 3
      and len(steps["Regal Orb, then Exalted Orb"].act(magic["mods"])) == 4 and steps["Regal Orb"].act(magic["mods"] + [junk]) is None)

# blank items: Transmutation and Augmentation, then Regal
blank = dict(belt, rarity="Normal", mods=[], pool=[life, fire, cold, junk], rising=[("Essence of Ice", cold)])
blank["pool"] = [m._replace(weight=50) for m in blank["pool"]]
known.update({"orb of transmutation": 0.25, "orb of augmentation": 0.25, "orb of alchemy": 1.0, "essence of ice": 2.0})
buyers = sell_plan.Buyers(blank, offers, 30)
check("a blank item loses its price once it has modifiers", buyers.price([]) == 30 and buyers.price([junk]) == 0 and buyers.price([life, fire, cold]) == 100)
steps = {s.name: s for s in sell_plan.available(blank, buyers, known, 100)}
two = steps["Orb of Transmutation, then Orb of Augmentation"].act([])
check("a blank item becomes Magic with one prefix and one suffix", sorted(m.side for m in two) == ["Prefix", "Suffix"])
check("and Rare only after that", steps["Exalted Orb"].act(two) is None and steps["Regal Orb"].act([]) is None and len(steps["Regal Orb"].act(two)) == 3
      and steps["Regal Orb"].act(steps["Regal Orb"].act(two)) is None and len(steps["Exalted Orb"].act(steps["Regal Orb"].act(two))) == 4)
check("an essence makes a Magic item Rare", steps["Essence of Ice"].act([life, fire])[-1] is cold and steps["Essence of Ice"].act([life, cold]) is None)
check("a Magic item with one modifier gets the second first", len({s.name: s for s in sell_plan.available(
    dict(blank, rarity="Magic", mods=[life]), buyers, known, 100)}["Orb of Augmentation"].act([life])) == 2)
check("nothing is simulated when no combination pays enough", sell_plan.search([ruin], sell_plan.Buyers(belt, offers, 99), belt["mods"], 100) == (None, None, None))

# bases sold to craft on
SHOES = "Item Class: Boots\nRarity: Normal\nExceptional Quickslip Shoes\n--------\nQuality: +25% (augmented)\n--------\nSockets: S \n--------\nItem Level: 82"
shoes = items.parse(SHOES)
exact, loose = [q for _, q in price_item.blank_queries(shoes)]
kinds = lambda q: q["filters"]["type_filters"]["filters"]
check("an Exceptional base is compared with equal blank ones", shoes["base"] == exact["type"] == "Quickslip Shoes" and kinds(exact)["rarity"] == {"option": "normal"}
      and (kinds(exact)["ilvl"], kinds(exact)["quality"], kinds(loose)["quality"]) == ({"min": 82}, {"min": 25}, {"min": 21}) and "equipment_filters" not in exact["filters"])
check("sockets above the usual count", "equipment_filters" in price_item.blank_queries(items.parse(SHOES.replace("S ", "S S ")))[0][1]["filters"])
LOCKED = ("Item Class: Bows\nRarity: Rare\nHorror Mark\nGemini Bow\n--------\nItem Level: 81\n--------\n{ Fractured Prefix Modifier \"Vapourising\" (Tier: 1) }\n"
          "Adds 8(1-12) to 207(202-234) Lightning Damage\n{ Suffix Modifier \"of the Panther\" (Tier: 4) }\n+22(21-24) to Dexterity\n--------\nNote: ~price 2 chaos")
locked = items.parse(LOCKED)
check("the fractured modifier and the price note are read", locked["fractured"] == ["Adds 8 to 207 Lightning Damage"] and len(locked["mods"]) == 2 and locked["note"] == "~price 2 chaos")


class BaseMarket(FakeMarket):
    prices, asked = {}, 0

    def filters(self, item):
        return [("explicit.x", 100.0) for _ in item["mods"]], []

    def has_stat(self, stat):
        return stat == "fractured.x"

    def gear(self, item):
        return {"matches": 9, "how": "3 of 4 mods", "low": 4.0, "typical": 5.0}

    def remembers(self, name):
        return name in self.prices

    def remember(self, name, load):
        self.asked += 1
        return self.prices.get(name) or load()

    def ninja(self):
        return known

    def rate(self, currency):
        return {"exalted": 1.0, "chaos": 16.0, "divine": 300.0}.get(currency)


check("an item is also searched by its fractured modifier", [q["stats"][0]["filters"] for _, q in price_item.fractured_queries(BaseMarket(), locked)]
      == [[{"id": "fractured.x", "value": {"min": 90.0}}]] * 2 and price_item.fractured_queries(BaseMarket(), dict(locked, corrupted=True)) == [])
seller = BaseMarket()
found_as_base = {"matches": 40, "how": "blank or fractured base", "low": 300.0, "typical": 330.0}
seller.prices = {price_item.base_key(locked): found_as_base, price_item.base_key(shoes): dict(found_as_base, typical=33.0)}
verdict, why, worth = triage.judge(seller, locked, None, 2.0, True)
check("the triage sells a fractured item as a base", (verdict, worth) == ("SELL", 330.0) and "1.1 div" in why)
check("and a blank Exceptional one", triage.judge(seller, shoes, None, 2.0, True)[::2] == ("SELL", 33.0))
flask = items.parse("Item Class: Life Flasks\nRarity: Unique\nBlood of the Warrior\nGargantuan Life Flask\n--------\nItem Level: 40\n--------\n90% less Life Recovered")
check("a unique flask is priced, though flasks have no search category", triage.judge(seller, flask, None, 2.0, True)[::2] == ("SELL", 5.0))
check("the ones that are bought as bases are asked about first", sorted([items.parse(BELT % 30), locked], key=triage.urgency)[0] is locked)
text = "\n".join(triage.table(seller, [("SELL", "A | B", 33.0, "no", "x"), ("CHECK", "C", None, "-", "y")]))
try:
    sell_plan.quick(None, None, seller, types.SimpleNamespace(combos={}, price=None), BELT % 30, 1.0, 100, 0.8)
    unknown = ""
except ValueError as error:
    unknown = str(error)
check("without combination prices crafting is not judged", "has a price yet" in unknown)
check("the table keeps its columns", all(line.count("|") == 6 for line in text.splitlines()) and "~33 ex" in text)

# what was really earned
ledger = sales.Ledger(seller)
check("price notes are read", sales.in_exalted(seller, "~price 2 chaos") == 32 and sales.in_exalted(seller, "~b/o 1/2 divine") == 150 and sales.in_exalted(seller, "1.5 div") == 450
      and sales.in_exalted(seller, "nice bow") is None)
listed = dict(locked, worth=40.0)
check("a listed item is recorded once", ledger.record([listed, shoes], now=1) == 1 and ledger.record([dict(listed, note="~price 30 exalted")], now=2) == 1
      and [(r["asked"], r["guess"]) for r in ledger.open()] == [(30, 40)])
check("a few sales do not replace the usual share", ledger.close("horror", "sold", "20 ex")["got"] == 20 and ledger.share()[0] == sales.USUAL)
ledger.rows += [dict(ledger.rows[0], ended=n) for n in range(4)]
check("five sales do", ledger.share()[0] == 0.5 and not ledger.open())
try:
    ledger.close("horror", "sold")
    check("an item that is not listed cannot be sold", False)
except ValueError as error:
    check("an item that is not listed cannot be sold", "no open listings" in str(error))

# speed: fewer runs for weak plans, answers kept
Plan = collections.namedtuple("Plan", "steps value")
runs_used = []
raced = craft_plan.race([[craft_plan.Step("s%d" % n, 1, None)] for n in range(80)],
                        lambda steps, runs: runs_used.append(runs) or Plan(steps, int(steps[0].name[1:])), (lambda p: p.value,), 800, 8)
check("the best plans win the race and the weak ones cost little", sorted(p.value for p in raced) == list(range(72, 80)) and sum(runs_used) < 80 * 800 / 2)
rolls = crafting.Bench([crafting.Mod(side, side + str(n), 1, 10, ("x",), (), False) for side in ("Prefix", "Suffix") for n in range(4)], 3)
three = [m for m in rolls.pool if m.side == "Prefix"][:3]
check("a full side and a taken group cannot roll", {m.side for m in rolls.choices(three)[0]} == {"Suffix"}
      and rolls.choices(three[:1], 0, "Prefix")[0] == rolls.pool[1:4] and not rolls.choices(three, 0, "Prefix")[0])
with tempfile.TemporaryDirectory() as folder:
    file = os.path.join(folder, "items.txt")
    with open(file, "w") as f:
        f.write("one")
    name = lambda **args: pob_engine.answer_file("stats.lua", b"<xml/>", dict(args, items=file), folder, folder)
    first_name = name(skill="A")
    check("the same calculation has the same name", name(skill="A") == first_name and name(skill="B") != first_name)
    with open(file, "w") as f:
        f.write("two")
    check("other items in the same file are another calculation", name(skill="A") != first_name)
    old = os.path.join(folder, "old.txt")
    open(old, "w").close()
    os.utime(old, (0, 0))
    pob_engine.forget(folder)
    check("old answers are deleted, new ones stay", sorted(os.listdir(folder)) == ["items.txt"])
# nothing that writes, logs in or reads the network may be answered from the saved ones
for script in sorted(pob_engine.PURE):
    with open(os.path.join(pob_engine.LUA, script), encoding="utf-8") as f:
        code = f.read()
    if "io.open" in code or "REAL_REQUIRE" in code or "SaveDB" in code or "Download" in code:
        check("only scripts that just calculate are kept: " + script, False)


# why the character dies, and what is wasted
state = {"Life": 2000, "Mana": 600, "EnergyShield": 0, "Ward": 160, "WardRegenRecovery": 8, "TotalEHP": 14000, "DryEHP": 11000, "ManaPerSecondCost": 180,
         "ManaRegenRecovery": 60, "EvadeChance": 80, "LifeRegenRecovery": 100, "LifeLeechGainRate": 0, "AccuracyHitChance": 100, "CritChance": 40, "SpiritUnreserved": 0,
         "PhysicalMaximumHitTaken": 3000}
for element in ("Fire", "Cold", "Lightning", "Chaos"):
    state.update({element + "Resist": 75, element + "ResistMax": 75, element + "ResistTotal": 75, element + "MaximumHitTaken": 9000})
found = weak_spots.read("\n".join("value\t%s\t%g" % pair for pair in dict(state, FireResist=65, ColdResistTotal=120).items()) +
                        "\ncharm\tMy Charm\tImmune to Freeze\nflask\tMana Flask\t0\t500\t15\nward\tBarrier\t150\nresist\tLightning\t50\t54\t80\nresist\tFire\t50\t54\t5\nimmune\tPoison")
said = " | ".join(what for _, what, _ in weak_spots.dangers(found))
check("a missing resistance is given as damage taken", "Fire resistance 65 of 75: 40% more fire damage" in said and "Cold resistance" not in said)
check("the weak side is named", "Physical hits are the weak side" in said)
check("bleeding is named, an immunity and a charm are respected", "No protection from bleeding" in said and "poison" not in said.lower() and "Being frozen is stopped only while My Charm" in said)
check("mana that runs out costs defence too", "empty after 5 s" in said and "21% of the EHP" in said)
check("a flask that costs life and a costly Ward skill are named", "Mana Flask takes 75 life" in said and "Barrier spends 150 of 160" in said)
waste = " | ".join(weak_spots.wasted(found))
check("too much penetration and resistance is wasted, a small share is not judged", "Lightning penetration 54" in waste and "Fire penetration" not in waste and "Cold resistance is 45 over" in waste)

# skills side by side
line = "skill\t%d\t%s\t%s\t%s\t%s\t2\t%s\t%s\t0\t%s\t0\t0\t0\t0\t%s"
rows = skills.read("\n".join([line % (1, "", "Shot", "", "3000", "0", "0", "1", "Volley"), line % (2, "", "Arrow", "Beam", "1000", "100", "50", "5", ""),
                              line % (3, "Mirage", "Arrow", "", "900", "0", "0", "1", "")]))
text = skills.report(rows, rows, 300, 40)
check("the best skill for one target is said", "use Shot: 3.0 times the damage of Arrow" in text and "not all calculated: Volley" in text)
check("mana that runs out is shown for skills used by hand", "empty after 5 s of use" in text and "Arrow in Mirage | no mana" in text)

# items in their final form
owners = [({"item": {}}, price, "") for price in (6000, 60, 60)] + [({"item": {}}, 60, "a rune")]
plain = {"dps": [100.0], "ehp": 100.0, "fire": 75, "cold": 75, "lightning": 75, "short": 0}
results = {(0, "Helmet"): plain, (1, "Helmet"): dict(plain, dps=[120.0]), (2, "Helmet"): dict(plain, dps=[110.0]), (3, "Helmet"): dict(plain, dps=[90.0]),
           (4, "Helmet"): dict(plain, dps=[130.0])}
check("the strongest and the best for its price are finished, not a version with runes", finish.promising(results, owners, "Helmet", 2) == [1, 2])
row = lambda score, total, broken=(): {"score": score, "total": total, "broken": list(broken)}
rows = [row(5, 50), row(4, 60), row(3, 70), row(2, 80), row(20, 900), row(30, 2000), row(40, 10, ["x"])]
check("the budget holds for the finished item", [r["score"] for r in finish.pick(rows, 1000)] == [5, 4, 3, 20])
check("nothing is offered that the finished worn item beats", finish.pick([row(0.4, 5)], 1000) == [])
check("a much better item that needs a repair is named", [r["score"] for r in finish.nearly(rows, 1000)] == [40])
check("a repair is not suggested for a small gain, nor over the budget", finish.nearly([row(5, 50), row(6, 10, ["x"]), row(40, 2000, ["x"])], 1000) == [])
entry = {"item": {"name": "Dire Song", "typeLine": "Bow"}, "listing": {"account": {"name": "a#1"}}}
real, finish.item_link = finish.item_link, lambda market, entry: "link"
text = "\n".join(finish.repairs(None, [dict(row(20, 900, ["9 attribute points short"]), entry=entry, done=[])]))
finish.item_link = real
check("the repair says what is missing", "Dire Song" in text and "9 attribute points short" in text and "fix_requirements" in text)

# supports in a skill that holds others
measured = lambda kind, name, damage, own, **more: dict({"kind": kind, "name": name, "colour": "2", "lineage": False, "hidden": False, "damage": damage, "own": own,
                                                       "active": 5, "cooldown": 10, "text": "text"}, **more)
text = supports.meta_report("Mirage", "Arrow", {"inner": "Shock Shot", "gems": [["Shock Shot", "skill", ""]], "room": {"2": (5, 6), "3": (5, 5)}, "alone": 80, "rows": [
    measured("now", "", 100, 100), measured("add", "Good", 120, 100), measured("add", "Blue", 130, 100, colour="3"), measured("add", "Silent", 100, 100, hidden=True)]})
check("a support without room comes last and says so", text.index("Good [G]") < text.index("Blue [B]") and "NO ROOM" in text.split("Blue [B]")[1].split("\n")[0])
check("what is not calculated is not called useless", "Not calculated by PoB; read their text before calling them useless: Silent" in text)
check("the debuff for the other skill is counted", "of which 20 because of Shock Shot" in text)
check("two equal builds have no changes to blame", effects.variants(BUILD.replace("</Items>", "</Items><Skills><SkillSet id='1'/></Skills><Tree><Spec nodes='1'/></Tree>") % "x",
                                                                    BUILD.replace("</Items>", "</Items><Skills><SkillSet id='1'/></Skills><Tree><Spec nodes='1'/></Tree>") % "x") == [])


# what makes the price of a Rare
class Ids(FakeMarket):
    def filters(self, item):
        return [(pricing.template(mod), pricing.highest(mod)) for mod in item["mods"]], []


GLOVES = ["Adds 10 to 16 Physical Damage to Attacks", "Adds 2 to 42 Lightning damage to Attacks", "+25 to maximum Mana", "+2 to Level of all Melee Skills",
          "+8% to Lightning Resistance", "+30% of Armour also applies to Elemental Damage"]
best = {pricing.template(text): pricing.highest(text) for text in ("Adds (12-19) to (22-32) Physical Damage to Attacks", "Adds (1-4) to (60-71) Lightning damage to Attacks",
        "+(110-124) to maximum Mana", "+2 to Level of all Melee Skills", "+(41-45)% to Lightning Resistance", "+(38-43)% of Armour also applies to Elemental Damage")}
gloves = {"class": "Gloves", "mods": GLOVES}
check("the best roll is read from a range", best["adds # to # physical damage to attacks"] == 25.5 and best["# to maximum mana"] == 124)
check("low rolls do not make the price", pricing.weak(gloves, best) == ["+25 to maximum Mana", "+8% to Lightning Resistance"])
check("without data every modifier counts", pricing.weak(gloves, {}) == [])
steps, _ = pricing.similar(Ids(), gloves, best=best)
melee = {"id": "# to level of all melee skills", "value": {"min": 2.0}}
check("a similar item always has the skill levels", len(steps) == 4 and all(melee in stats[0]["filters"] for _, stats in steps[1:]))
check("weak rolls are dropped before good ones", len(steps[1][1][0]["filters"]) == 4 and not any("mana" in f["id"] for g in steps[1][1] for f in g["filters"]))
check("then one good modifier, then two", [stats[1]["value"]["min"] for _, stats in steps[2:]] == [2, 1])
check("tags decide where a modifier rolls", pricing.rolls_on({"gloves", "armour"}, ["gloves", "str_armour", "default"], [0, 1, 0]) is False
      and pricing.rolls_on({"boots", "armour"}, ["gloves", "str_armour", "default"], [0, 1, 0]) is True)

# the site has some modifiers twice
crit = "explicit.stat_2375316951"
names = market.by_text([{"text": "# to Spirit", "id": "usual"}, {"text": "# to Spirit", "id": "rare"},
                        {"text": "#% increased Critical Hit Chance", "id": "global"}, {"text": "#% increased Critical Hit Chance", "id": crit}])
check("the modifier that rolls on items is searched, not its rare namesake", names["# to spirit"] == "usual")
check("critical hit chance of a weapon is its own modifier", names["#% increased critical hit chance"] == "global"
      and names["#% increased critical hit chance (local)"] == crit)

# any changes together
from poe2.character import changes as trying
row = trying.read("item: Rarity: Normal\nRuby Ring\n--------\nItem Level: 80 @ Ring 2")
check("the text of an item can name its slot", row["step"][1] == "Ring 2" and "@" not in row["step"][2])
check("changes are read", trying.read("supports: Bow Shot = Fork, Volt")["step"] == ("supports", "Bow Shot", "Fork, Volt") and trying.read("skill: Herald of Ice 12")["step"] == ("skill", "Herald of Ice", "12")
      and trying.read("rune: Iron Rune @ Helmet 2")["step"] == ("augment", "Helmet", "2 Iron Rune") and trying.read("catalyst: Esh's @ Ring 1")["step"] == ("catalyst", "Ring 1", "Esh's"))
for wrong in ("Fork", "buy: Fork", "supports: Bow Shot", "gem level: Bow Shot = high"):
    try:
        trying.read(wrong)
        check("a change that is not clear is refused: " + wrong, False)
    except ValueError as error:
        check("a change that is not clear is refused: " + wrong, ":" in str(error))
check("items first, then runes, then passives", [r["kind"] for r in trying.in_order([trying.read(t) for t in ("take: A", "off: B", "refund: C", "rune: Iron Rune @ Belt", "item: Rarity: Normal\nRuby Ring")])]
      == ["item", "rune", "refund", "take", "off"])
state = lambda dps: dict({key: 75 for key in measure.FIELDS}, dps=[dps, dps], ehp=1000, spirit=0, jewels="")
grown = (state(100), state(110), state(105))
found = ([dict(s) for s in grown], [[[s["dps"][0]] for s in grown]], [dict(s) for s in grown], {1: [("recipe", "Ire+Fear")], 2: [("points", "2"), ("says", "also loses X")]})
said = trying.report([trying.read("instill: A"), trying.read("take: B")], found, {"distilled ire": 3.0, "distilled fear": 4.0, "ire": 3.0, "fear": 4.0}, None, ("", "", None))
check("each step says what it adds, and the points and faults of all are named", "this step +10.0" in said and "CAREFUL: this one makes the rest worse" in said and "2 more passive points" in said and "also loses X" in said)
key = lambda: pob_engine.answer_file("together.lua", b"x", {})
one, kept_lua = key(), pob_engine.LUA
with tempfile.TemporaryDirectory() as folder:
    import shutil
    pob_engine.LUA = shutil.copytree(kept_lua, os.path.join(folder, "lua"))
    same = key()
    with open(os.path.join(pob_engine.LUA, "steps.lua"), "a") as f:
        f.write("\n-- changed")
    check("a change of a shared Lua file makes kept answers old", same == one and key() != one)
pob_engine.LUA = kept_lua

print("%d failure(s)" % len(failures))
sys.exit(1 if failures else 0)
