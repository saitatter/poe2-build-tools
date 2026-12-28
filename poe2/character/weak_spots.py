"""Why does this character die, and which of its numbers are wasted? Read from PoB, worst first, each with what fixes it.

Usage: python -m poe2.character.weak_spots [--conditions FLAG,FLAG] [--build NAME]
"""
import argparse

from poe2.core import builds, cli, config
from poe2.core.measure import boss
from poe2.core.pob_engine import Engine

ELEMENTS = ("Fire", "Cold", "Lightning")
# what each does without protection, and the usual cure; the numbers of bleeding are from the game's own keyword text
AILMENTS = {
    "Bleed": (9, "bleeding", "Staunching Charm, or bleeding immunity on body armour"),
    "CorruptedBlood": (5, "Corrupted Blood", "a jewel or charm with immunity to it"),
    "Freeze": (7, "being frozen", "Thawing Charm"),
    "Poison": (5, "poison", "Antidote Charm"),
}
SAID = {"Bleed": "bleeding", "CorruptedBlood": "corrupted blood", "Freeze": "freeze", "Poison": "poison"}


def read(text):
    """{"value": {name: number}, "immune": [..], "charm": [(name, text)], "flask": [..], "ward": [..], "resist": [..], "afoot": [..]}"""
    found = {"value": {}, "immune": [], "charm": [], "flask": [], "ward": [], "resist": [], "afoot": []}
    for line in text.splitlines():
        kind, *parts = line.split("\t")
        if kind == "value":
            found["value"][parts[0]] = float(parts[1])
        elif kind in ("immune", "afoot"):
            found[kind].append(parts[0])
        elif kind == "charm":
            found[kind].append((parts[0], parts[1]))
        else:
            found[kind].append((parts[0], *map(float, parts[1:])))
    return found


def dangers(found, mounted=False):
    """[(weight, what is wrong, what fixes it)], worst first"""
    v, rows = found["value"], []
    for element in ELEMENTS + ("Chaos",):
        now, most = v[element + "Resist"], v[element + "ResistMax"]
        if now < most:
            more = 100 * ((100 - now) / (100 - most) - 1)
            rows.append((more / (6 if element == "Chaos" else 3), "%s resistance %d of %d: %.0f%% more %s damage taken than at the cap" % (
                element, now, most, more, element.lower()), "%d%% more on gear, a rune or a jewel" % (most - now)))
    hits = {e: v[e + "MaximumHitTaken"] for e in ("Physical",) + ELEMENTS + ("Chaos",)}
    weakest = min(hits, key=hits.get)
    others = sorted(hits.values())[len(hits) // 2]
    if hits[weakest] < 0.6 * others:
        rows.append((10, "%s hits are the weak side: the largest one survived is %.0f, against %.0f for the others" % (weakest, hits[weakest], others),
                     "more life or evasion, armour, or physical damage taken as another element" if weakest == "Physical" else "more %s resistance or life" % weakest.lower()))
    for ailment, (weight, name, cure) in AILMENTS.items():
        if ailment in found["immune"] or v.get(ailment + "AvoidChance", 0) >= 100:
            continue
        guard = next((n for n, text in found["charm"] if "immune to " + SAID[ailment] in text.lower() or "immunity to " + SAID[ailment] in text.lower()), None)
        if guard:
            rows.append((1, "%s is stopped only while %s has charges" % (name.capitalize(), guard), "nothing, if it is full when you need it"))
        elif ailment == "Bleed":
            rows.append((weight, "No protection from bleeding: a physical hit of 1000 that causes it takes about 300 life a second for 5 s, and twice that "
                         "while you move (%.0f%% of your life a second)%s" % (60000 / max(1, v["Life"]), "; it goes past energy shield" if v["EnergyShield"] else ""), cure))
        else:
            rows.append((weight, "No protection from %s" % name, cure))
    drain = v["ManaPerSecondCost"] - v["ManaRegenRecovery"]
    if drain > 0 and v["Mana"] / drain < 20:
        dry = v.get("DryEHP")
        lost = 100 * (1 - dry / v["TotalEHP"]) if dry and v["TotalEHP"] else 0
        rows.append((8 if lost >= 5 else 4, "Mana is empty after %.0f s of attacking without a break (cost %.0f/s, regeneration %.0f/s; leech and flasks not counted)%s" % (
            v["Mana"] / drain, v["ManaPerSecondCost"], v["ManaRegenRecovery"],
            ". Damage is taken from mana before life, so an empty pool also costs %.0f%% of the EHP" % lost if lost >= 1 else ""),
            "a cheaper skill on bosses, mana leech or regeneration, less mana cost from supports"))
    for name, life, mana, share in found["flask"]:
        if share:
            taken = mana * share / 100
            rows.append((3 + 100 * taken / max(1, v["Life"]) / 2, "%s takes %.0f life each time it is used (%d%% of the mana it gives)" % (name, taken, share),
                         "a mana flask without that modifier"))
    for name, cost in found["ward"]:
        if v["Ward"] and cost > 0.3 * v["Ward"]:
            back = " and %.0f s to get it back" % (cost / v["WardRegenRecovery"]) if v["WardRegenRecovery"] else ""
            rows.append((6, "%s spends %.0f of %.0f Runic Ward, the last protection before death%s" % (name, cost, v["Ward"], back),
                         "Efficiency II on it, or leave the skill out"))
    if v["LifeRegenRecovery"] + v["LifeLeechGainRate"] < 0.02 * v["Life"]:
        rows.append((4, "Only the life flask heals you in a fight: %.0f life a second from regeneration and leech" % (v["LifeRegenRecovery"] + v["LifeLeechGainRate"]),
                     "life leech, life regeneration or recovery on kill"))
    if 0 < v["EvadeChance"] < 60:
        rows.append((3, "Evasion avoids %.0f%% of attacks, so %.0f%% of them land" % (v["EvadeChance"], 100 - v["EvadeChance"]), "more evasion; it does nothing against ground effects"))
    if mounted:
        rows.append((3, "While mounted, hits build up Heavy Stun and throw you off", "avoid standing in packs; dismount for fights with many small hits"))
    return sorted(rows, key=lambda r: -r[0])


def wasted(found):
    """[text] about numbers that do more than they need, or nothing."""
    v, lines = found["value"], []
    for element in ELEMENTS:
        over = v[element + "ResistTotal"] - v[element + "ResistMax"]
        if over >= 10:
            lines.append("%s resistance is %d over the cap: that much can go when an item is replaced (some of it helps against curses and map modifiers)" % (element, over))
    for element, resist, pen, share in found["resist"]:
        if share >= 20 and pen >= resist:
            lines.append("%s penetration %d against %d resistance of the boss: more penetration or %s Exposure adds nothing (%.0f%% of the hit is %s)" % (
                element, pen, resist, element, share, element.lower()))
    if v["AccuracyHitChance"] >= 100:
        lines.append("Hit chance is 100%: accuracy on new items adds nothing, unless something here scales with it")
    if v["CritChance"] and v["CritChance"] < 15:
        lines.append("Critical hit chance is %.1f%%: every critical damage bonus on jewels, gear and tree counts for that share of the hits only" % v["CritChance"])
    if v["SpiritUnreserved"] >= 10:
        lines.append("%d Spirit is free (see spirit_options)" % v["SpiritUnreserved"])
    lines += ["%s cannot be used while mounted" % name for name in found["afoot"]]
    return lines


def report(found, mounted=False, conditions=""):
    lines = ["Why this character dies, worst first (the order is a judgement, the numbers are PoB's):"]
    for _, what, cure in dangers(found, mounted):
        lines += ["  " + what, "      fix: " + cure]
    waste = wasted(found)
    lines += ["Wasted:"] + ["  " + text for text in waste] if waste else ["Nothing is clearly wasted."]
    return "\n".join(lines + ["Not seen by PoB: ground effects, map and Expedition modifiers, and what hit you. A picture of the debuffs at that moment tells more. "
                              "Always on: %s." % (conditions or "no extra condition")])


def value(engine, xml, conditions=""):
    return report(read(engine.run("weak.lua", xml, boss(config.SKILLS[0], conditions=conditions))), b'"Rhoa Mount"' in xml, conditions)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--build", default=config.BUILD)
    parser.add_argument("--conditions", default="", help="PoB config flags, comma separated")
    args = parser.parse_args()
    cli.run(lambda: value(Engine(), builds.load(args.build), args.conditions))


if __name__ == "__main__":
    main()
