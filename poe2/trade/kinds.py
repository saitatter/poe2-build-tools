"""Every kind of item the upgrade search knows, and which kind a base type belongs to."""
import collections

from poe2.core.measure import boss

# item: the name of the kind in PoB; mods: its column in PoB's table of modifiers; category: the trade site's own name for it
Kind = collections.namedtuple("Kind", "name item_class item slots mods category")
HAND, OFF, ANY_HAND = "Weapon 1", "Weapon 2", "Weapon 1,Weapon 2"

KINDS = {k.name: k for k in (Kind(*row) for row in (
    ("helmet", "Helmets", "Helmet", "Helmet", "Helmet", "armour.helmet"),
    ("body", "Body Armours", "Body Armour", "Body Armour", "Chest", "armour.chest"),
    ("gloves", "Gloves", "Gloves", "Gloves", "Gloves", "armour.gloves"),
    ("boots", "Boots", "Boots", "Boots", "Boots", "armour.boots"),
    ("amulet", "Amulets", "Amulet", "Amulet", "Amulet", "accessory.amulet"),
    ("ring", "Rings", "Ring", "Ring 1,Ring 2", "Ring", "accessory.ring"),
    ("belt", "Belts", "Belt", "Belt", "Belt", "accessory.belt"),
    ("jewel", "Jewels", "Jewel", "jewel", "BaseJewel", "jewel"),
    ("quiver", "Quivers", "Quiver", OFF, "Quiver", "armour.quiver"),
    ("focus", "Foci", "Focus", OFF, "Focus", "armour.focus"),
    ("tower shield", "Shields", "Tower Shield", OFF, "TowerShield", "armour.towershield"),
    ("crest shield", "Shields", "Crest Shield", OFF, "CrestShield", "armour.crestshield"),
    ("targe", "Shields", "Targe", OFF, "Targe", "armour.targe"),
    ("buckler", "Bucklers", "Buckler", OFF, "Buckler", "armour.buckler"),
    ("bow", "Bows", "Bow", HAND, "Bow", "weapon.bow"),
    ("crossbow", "Crossbows", "Crossbow", HAND, "Crossbow", "weapon.crossbow"),
    ("quarterstaff", "Quarterstaves", "Quarterstaff", HAND, "Quarterstaff", "weapon.warstaff"),
    ("staff", "Staves", "Staff", HAND, "Staff", "weapon.staff"),
    ("wand", "Wands", "Wand", HAND, "Wand", "weapon.wand"),
    ("sceptre", "Sceptres", "Sceptre", ANY_HAND, "Sceptre", "weapon.sceptre"),
    ("spear", "Spears", "Spear", ANY_HAND, "Spear", "weapon.spear"),
    ("one hand mace", "One Hand Maces", "One Hand Mace", ANY_HAND, "1HMace", "weapon.onemace"),
    ("two hand mace", "Two Hand Maces", "Two Hand Mace", HAND, "2HMace", "weapon.twomace"),
    ("one hand sword", "One Hand Swords", "One Hand Sword", ANY_HAND, "1HSword", "weapon.onesword"),
    ("two hand sword", "Two Hand Swords", "Two Hand Sword", HAND, "2HSword", "weapon.twosword"),
    ("one hand axe", "One Hand Axes", "One Hand Axe", ANY_HAND, "1HAxe", "weapon.oneaxe"),
    ("two hand axe", "Two Hand Axes", "Two Hand Axe", HAND, "2HAxe", "weapon.twoaxe"),
    ("dagger", "Daggers", "Dagger", ANY_HAND, "Dagger", "weapon.dagger"),
    ("claw", "Claws", "Claw", ANY_HAND, "Claw", "weapon.claw"),
    ("flail", "Flails", "Flail", ANY_HAND, "Flail", "weapon.flail"),
    ("talisman", "Talismans", "Talisman", HAND, "Talisman", "weapon.talisman"),
    ("trap", "Traps", "Trap", HAND, "Trap", "weapon.trap"),
    ("life flask", "Life Flasks", "Flask", "Flask 1", "LifeFlask", "flask.life"),
    ("mana flask", "Mana Flasks", "Flask", "Flask 2", "ManaFlask", "flask.mana"),
    ("charm", "Charms", "Charm", "Charm 1", "Charm", "flask.charm"),
))}
FLASKS = ("life flask", "mana flask", "charm")
CASTER = ("staff", "wand", "sceptre")  # what counts is on the modifiers, not in the weapon's own damage
ATTACKS = tuple(k.name for k in KINDS.values() if k.category.startswith("weapon") and k.name not in CASTER)
SHIELDS = ("tower shield", "crest shield", "targe", "buckler")
ARMOUR = ("helmet", "body", "gloves", "boots", "focus") + SHIELDS  # has energy shield, evasion or armour of its own


def facts(engine, xml, skill, name=None, item=None):
    """What bases.lua says, as {kind of line: [fields]}."""
    found = collections.defaultdict(list)
    for line in engine.run("bases.lua", xml, boss(skill, name=name, type=item)).splitlines():
        head, *fields = line.split("\t")
        found[head].append(fields)
    return found


def of_base(rows, name):
    """(kind, base as the game writes it) from the "named" lines of facts()."""
    for base, item, subtype, _ in rows:
        for kind in KINDS.values():
            if kind.item == item and (item != "Flask" or kind.name.startswith(subtype.lower())):
                return kind.name, base
    raise ValueError("%s is not a base type this search knows. Kinds: %s. Keys, tablets and other things: search_item" % (name, ", ".join(KINDS)))


def resolve(engine, xml, skill, wanted):
    """(kind, base or None) for the name of a kind or of a base type."""
    name = " ".join(wanted.lower().split())
    if name in KINDS:
        return name, None
    if name == "shield":
        raise ValueError("which shield: %s, or the name of a base" % ", ".join(SHIELDS))
    return of_base(facts(engine, xml, skill, name=name)["named"], wanted)
