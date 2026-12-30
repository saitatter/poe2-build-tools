"""Tests of the calculations on a small build made here, so they do not depend on what the character wears. Path of Building must be
installed; the network and saved builds are not needed. Usage: python tests/test_engine.py
"""
import os, re, sys

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
sys.path.insert(0, ROOT)
from poe2.core import config
config.SKILLS, config.DISABLED, config.EHP_WEIGHT = ["Lightning Arrow", "Bow Shot"], "", 0.5
from poe2.character import effects, skills, supports, weak_spots
from poe2.core.measure import boss, gains, measure
from poe2.core.pob_engine import Engine, PobError
from poe2.core.pob_worker import Worker
from poe2.trade import finish

failures = []


def check(label, condition):
    print(("PASS " if condition else "FAIL ") + label)
    if not condition:
        failures.append(label)


GEAR = {
    "Weapon 1": "Rarity: RARE\nTest Bow\nWarmonger Bow\nItem Level: 82\nQuality: 20\nSockets: S S\nRune: Countess Seske's Rune of Archery\nRune: None\n"
                "Implicits: 0\nAdds 60 to 100 Fire Damage\n120% increased Physical Damage",
    "Helmet": "Rarity: RARE\nTest Hat\nTrapper Hood\nItem Level: 82\nQuality: 0\nSockets: S\nRune: None\nImplicits: 0\n+100 to maximum Life\n+30% to Fire Resistance",
    "Body Armour": "Rarity: RARE\nTest Coat\nSlipstrike Vest\nItem Level: 82\nQuality: 20\nImplicits: 0\n+150 to maximum Life\n15% of Damage is taken from Mana before Life",
    "Gloves": "Rarity: RARE\nTest Grip\nRuneforged Engraved Bracers\nItem Level: 82\nQuality: 20\nRunic Ward: 100\nImplicits: 0\n+90 to maximum Life",
    "Amulet": "Rarity: RARE\nTest Charm\nAzure Amulet\nItem Level: 82\nImplicits: 0\n+40% to Cold Resistance\n+100 to Dexterity",
    "Flask 2": "Rarity: MAGIC\nAged Ultimate Mana Flask\nImplicits: 0\n65% increased Mana Recovered\nRemoves 15% of Mana Recovered from Life when used",
    "Charm 1": "Rarity: MAGIC\nThawing Charm\nImplicits: 0",
}
MIRAGE = [("Mirage Deadeye", 20), ("Electrocuting Arrow", 17), ("Elemental Armament II", 1)]
SKILLS = [[("Lightning Arrow", 19), ("Elemental Armament II", 1), ("Multishot II", 1)], [("Bow Shot", 20), ("Spectral Volley", 1), ("Close Combat II", 1)],
          [("Rhoa Mount", 15)], [("Voltaic Barrier", 20), ("Prolonged Duration II", 1)], MIRAGE]


# a skill of the ascendancy and the attack every bow has are not gems, so PoB needs to be told which ones they are
KNOWN = {"Bow Shot": ' gemId="Metadata/Items/Gem/SkillGemPlayerDefaultBow" skillId="MeleeBowPlayer" variantId="PlayerDefaultBow"',
         "Mirage Deadeye": ' skillId="MetaMirageDeadeyePlayer"'}
SOURCE = {"Bow Shot": ' slot="Weapon 1" source="Default Attack"'}


def build(gear=GEAR, groups=SKILLS):
    items = "".join('<Item id="%d">\n%s\n</Item>' % (n, text) for n, text in enumerate(gear.values(), 1))
    slots = "".join('<Slot name="%s" itemId="%d"/>' % (slot, n) for n, slot in enumerate(gear, 1))
    gems = "".join('<Skill enabled="true" mainActiveSkill="1"%s>%s</Skill>' % (SOURCE.get(group[0][0], ""), "".join(
        '<Gem nameSpec="%s" level="%d" quality="0" enabled="true" count="1" enableGlobal1="true" enableGlobal2="true"%s/>' % (
            name, level, KNOWN.get(name, "")) for name, level in group)) for group in groups)
    return ('<?xml version="1.0" encoding="UTF-8"?><PathOfBuilding2><Build level="92" className="Ranger" ascendClassName="Deadeye" mainSocketGroup="1" '
            'targetVersion="0_1"/><Skills activeSkillSet="1"><SkillSet id="1">%s</SkillSet></Skills><Items activeItemSet="1">%s<ItemSet id="1">%s</ItemSet>'
            '</Items><Tree activeSpec="1"><Spec classId="2" ascendClassId="1" nodes=""/></Tree><Config/></PathOfBuilding2>' % (gems, items, slots)).encode("utf-8")


engine, plain = Engine(), build()

# what stats warns about
text = engine.run("stats.lua", plain, {})
afoot = next((line for line in text.splitlines() if "work while mounted" in line), "")
check("skills that fail while mounted are named, bow skills are not", "Voltaic Barrier" in afoot and "Lightning Arrow" not in afoot and "Mirage" not in afoot)
check("a skill that costs more Runic Ward than there is cannot be used", re.search(r"Voltaic Barrier costs \d+ of your \d+ Runic Ward.*CANNOT be used", text) is not None)
check("a flask that costs life is named", "Flask 2 costs life" in text)
on_foot = engine.run("stats.lua", build(groups=[g for g in SKILLS if g[0][0] != "Rhoa Mount"]), {})
check("without a mount nothing is said about one", "while mounted" not in on_foot)

# every skill side by side
rows = skills.read(engine.run("skills.lua", plain, boss("Lightning Arrow")))
parts = {(r["name"], r["part"]) for r in rows.values()}
check("both parts of Lightning Arrow are measured", {("Lightning Arrow", "Projectile"), ("Lightning Arrow", "Beam")} <= parts)
shot = next(r for r in rows.values() if r["name"] == "Bow Shot")
check("a support PoB does not calculate is named", "Spectral Volley" in shot["hidden"] and shot["mana"] == 0)
check("a skill inside another one says so", any(r["name"] == "Electrocuting Arrow" and r["holder"] == "Mirage Deadeye" for r in rows.values()))
number = lambda skill: float(engine.run("numbers.lua", plain, boss(skill)).split("\t")[0])
check("the comparison has the damage of the other tools", abs(shot["dps"] - number("Bow Shot")) < 0.02)

# supports
text = supports.value(engine, plain, {"skill": "Bow Shot", "boss": "Pinnacle", "sockets": 5})
check("the sockets of a skill that takes no jeweller's orb are planned up to 5", "BEST 5 sockets" in text and "Jeweller's Orbs do not work" in text and "does not show empty ones" in text)
check("0% of a support PoB does not calculate is explained", "NOT CALCULATED by PoB, at least in part: Spectral Volley :: Supports" in text)
text = supports.value(engine, plain, {"skill": "Electrocuting Arrow"})
check("a skill inside another one is found through its holder", text.startswith("Mirage Deadeye holds") and "Electrocuting Arrow (skill)" in text)
check("its effect on the skill used by hand is measured", re.search(r"Your own Lightning Arrow: \d+ DPS, of which \d+ because of Electrocuting Arrow", text) is not None)
check("supports for a free socket are ranked", "Deliberation" in text.split("For a free socket:")[1] and "Elemental Armament II [R]: +2" in text)

# why it dies
found = weak_spots.read(engine.run("weak.lua", plain, boss("Lightning Arrow")))
check("the numbers behind the weak spots are read", found["flask"][0][3] == 15 and found["value"]["DryEHP"] < found["value"]["TotalEHP"] and found["afoot"] == ["Voltaic Barrier"])
check("a charm that stops an ailment is read", "Immune to Freeze" in found["charm"][0][1])

# what an import changed
changed = build(dict(GEAR, Helmet=GEAR["Helmet"].replace("+100 to maximum Life", "+10 to maximum Life")),
                SKILLS[:4] + [[("Mirage Deadeye", 20), ("Lightning Arrow", 17), ("Elemental Armament II", 1)]])
text = effects.report(engine, plain, changed)
print(text)
check("a change that lowers the damage is blamed", "WARNING" in text and "Mirage Deadeye: Electrocuting Arrow 17 -> Lightning Arrow 17" in text.split("WARNING")[1])
check("a weaker helmet shows as less EHP", re.search(r"EHP -\d[\d.]*% \| Helmet", text) is not None)
check("the same build has no changes", effects.report(engine, plain, plain) == "")

# items in their final form
prices = {"armourer's scrap": 0.1, "greater body rune": 1.0, "greater desert rune": 1.0, "countess seske's rune of archery": 20.0, "greater iron rune": 1.0,
          "carapace catalyst": 1.0, "esh's catalyst": 1.0}
bare = "Rarity: RARE\nNew Hat\nTrapper Hood\nItem Level: 82\nQuality: 0\n%sImplicits: 0\n+110 to maximum Life\n+30%% to Fire Resistance%s"
sockets = "Sockets: S S\nRune: None\nRune: None\n"
done = finish.finished(engine, plain, "Helmet", [bare % (sockets, ""), bare % (sockets, "\nCorrupted")], prices)
check("the worn item is finished too", 0 in done and "20% quality" in done[0]["done"])
check("both sockets of a new item are filled", len([d for d in done[1]["done"] if "Rune" in d]) == 2 and done[1]["text"].count("Rune: Greater") == 2)
check("what was done is paid for", abs(done[1]["spent"] - 4) < 0.01)
silent = finish.finished(engine, plain, "Helmet", [bare % ("Sockets: S\nRune: Greater Storm Rune\n", "")], prices)[1]["done"]
check("an old augment with a value is replaced without a warning", any("in place of" in d for d in silent) and not any("CHECK" in d for d in silent))
gloves = "Rarity: RARE\nNew Grip\nEngraved Bracers\nItem Level: 82\nQuality: 20\nSockets: S\nRune: Thane Grannell's Rune of Mastery\nImplicits: 0\n+90 to maximum Life"
silent = finish.finished(engine, plain, "Gloves", [gloves], prices)[1]["done"]
check("its text has to be checked first", any("Thane Grannell" in d and "CHECK" in d for d in silent))
check("a corrupted item stays as it is", done[2]["done"] == [] and done[2]["spent"] == 0)
results, _ = measure(engine, plain, [done[1]["text"], done[2]["text"]], "Helmet")
check("the finished text keeps what was done", gains(results[1, "Helmet"], results[2, "Helmet"])[2] > 1)
bow = "Rarity: RARE\nNew Bow\nWarmonger Bow\nItem Level: 82\nQuality: 20\nSockets: S\nRune: Greater Iron Rune\nImplicits: 0\n150% increased Physical Damage"
done = finish.finished(engine, plain, "Weapon 1", [bow], prices)
check("an extra arrow that PoB does not count stays, also on the new bow", "Countess Seske" in done[0]["text"] and "Countess Seske" in done[1]["text"])
done = finish.finished(engine, plain, "Weapon 1", [bow], prices, spend=5)
check("nothing is bought over the limit, and the missing arrow is said", done[1]["spent"] <= 5 and any("WITHOUT the extra arrow" in d for d in done[1]["done"]))
check("the build is as before", engine.run("numbers.lua", plain, boss("Bow Shot")) == engine.run("numbers.lua", build(), boss("Bow Shot")))

# The Thaumic Draw: the buffs of Archmage and Mana Tempest work on attacks, which PoB itself leaves out
DRAW = ("Rarity: UNIQUE\nThe Thaumic Draw\nVolant Quiver\nItem Level: 79\nImplicits: 2\nGrants Skill: Level 18 Archmage\n"
        "Grants Skill: Level 18 Mana Tempest\n+200 to maximum Mana%s")
LINES = "".join("\nBenefits granted by %s also apply to Attacks" % name for name in ("Archmage", "Mana Tempest"))
damage = lambda gear, skill, groups=SKILLS: float(engine.run("numbers.lua", build(gear, groups), boss(skill)).split("\t")[0])
with_draw, no_lines = dict(GEAR, **{"Weapon 2": DRAW % LINES}), dict(GEAR, **{"Weapon 2": DRAW % ""})
check("Mana Tempest of the quiver counts for an attack that costs mana", damage(with_draw, "Lightning Arrow") > 1.1 * damage(no_lines, "Lightning Arrow"))
check("but not for one that costs none", abs(damage(with_draw, "Bow Shot") - damage(no_lines, "Bow Shot")) < 0.01)
rich = dict(with_draw, Amulet=GEAR["Amulet"] + "\n+200 to Spirit")
check("Archmage counts too when there is Spirit for it", damage(rich, "Bow Shot") > 1.02 * damage(with_draw, "Bow Shot"))
cost = lambda gear: next(r["mana"] for r in skills.read(engine.run("skills.lua", build(gear), boss("Lightning Arrow"))).values() if r["name"] == "Bow Shot")
check("and then Bow Shot costs mana too, though its own cost is 0", cost(rich) > 20 and cost(with_draw) == 0)
text = engine.run("stats.lua", build(with_draw), {})
check("without Spirit it is left out, and stats says so", "Archmage of an item is left out" in text)
check("the level that the attributes allow is shown", re.search(r"Mana Tempest of The Thaumic Draw works at level \d+, not 18", text) is not None)
copies = SKILLS + [[("Archmage", 18)], [("Mana Tempest", 18)]]
old_quiver = "Rarity: RARE\nOld Quiver\nVolant Quiver\nItem Level: 80\nImplicits: 0\n+200 to maximum Mana"
tried, old = measure(engine, build(dict(GEAR, **{"Weapon 2": old_quiver})), [DRAW % LINES, DRAW % ""], "Weapon 2")
check("the skills of a quiver that is only tried on count too", tried[1, "Weapon 2"]["dps"][0] > 1.1 * tried[2, "Weapon 2"]["dps"][0]
      and abs(tried[1, "Weapon 2"]["dps"][0] / damage(with_draw, "Lightning Arrow") - 1) < 0.001)
check("the import's copy of an item's skill does not count twice", damage(with_draw, "Lightning Arrow", copies) == damage(with_draw, "Lightning Arrow"))

# the engine in a program of its own
worker, stats = Worker(), engine.run("stats.lua", plain, {})
same = worker.run("stats.lua", plain, {}) == stats
first = worker.process
worker.rest(5)
kept = worker.process is first
worker.rest(60)
check("the engine in another program answers the same and ends before a long wait", same and kept and worker.process is None and first.poll() is not None)
try:
    worker.run("numbers.lua", b"not a build", {})
    told = False
except PobError as error:
    told = bool(str(error))
check("its errors arrive, and it starts again after a rest", told and worker.run("stats.lua", plain, {}) == stats)
worker.rest()

print("\n%d failure(s)" % len(failures))
sys.stdout.flush()
os._exit(1 if failures else 0)
