//! Every kind of item the upgrade search knows.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kind {
    pub name: &'static str,
    /// As on an item.
    pub class: &'static str,
    /// The name of the kind in Path of Building.
    pub item: &'static str,
    pub slots: &'static [&'static str],
    /// Its column in Path of Building's table of modifiers.
    pub mods: &'static str,
    /// The trade site's own name for it.
    pub category: &'static str,
}

const HAND: &[&str] = &["Weapon 1"];
const OFF: &[&str] = &["Weapon 2"];
const BOTH: &[&str] = &["Weapon 1", "Weapon 2"];

const fn kind(name: &'static str, class: &'static str, item: &'static str, slots: &'static [&'static str], mods: &'static str, category: &'static str) -> Kind {
    Kind { name, class, item, slots, mods, category }
}

#[rustfmt::skip]
pub const KINDS: [Kind; 35] = [
    kind("helmet", "Helmets", "Helmet", &["Helmet"], "Helmet", "armour.helmet"),
    kind("body", "Body Armours", "Body Armour", &["Body Armour"], "Chest", "armour.chest"),
    kind("gloves", "Gloves", "Gloves", &["Gloves"], "Gloves", "armour.gloves"),
    kind("boots", "Boots", "Boots", &["Boots"], "Boots", "armour.boots"),
    kind("amulet", "Amulets", "Amulet", &["Amulet"], "Amulet", "accessory.amulet"),
    kind("ring", "Rings", "Ring", &["Ring 1", "Ring 2"], "Ring", "accessory.ring"),
    kind("belt", "Belts", "Belt", &["Belt"], "Belt", "accessory.belt"),
    kind("jewel", "Jewels", "Jewel", &["jewel"], "BaseJewel", "jewel"),
    kind("quiver", "Quivers", "Quiver", OFF, "Quiver", "armour.quiver"),
    kind("focus", "Foci", "Focus", OFF, "Focus", "armour.focus"),
    kind("tower shield", "Shields", "Tower Shield", OFF, "TowerShield", "armour.towershield"),
    kind("crest shield", "Shields", "Crest Shield", OFF, "CrestShield", "armour.crestshield"),
    kind("targe", "Shields", "Targe", OFF, "Targe", "armour.targe"),
    kind("buckler", "Bucklers", "Buckler", OFF, "Buckler", "armour.buckler"),
    kind("bow", "Bows", "Bow", HAND, "Bow", "weapon.bow"),
    kind("crossbow", "Crossbows", "Crossbow", HAND, "Crossbow", "weapon.crossbow"),
    kind("quarterstaff", "Quarterstaves", "Quarterstaff", HAND, "Quarterstaff", "weapon.warstaff"),
    kind("staff", "Staves", "Staff", HAND, "Staff", "weapon.staff"),
    kind("wand", "Wands", "Wand", HAND, "Wand", "weapon.wand"),
    kind("sceptre", "Sceptres", "Sceptre", BOTH, "Sceptre", "weapon.sceptre"),
    kind("spear", "Spears", "Spear", BOTH, "Spear", "weapon.spear"),
    kind("one hand mace", "One Hand Maces", "One Hand Mace", BOTH, "1HMace", "weapon.onemace"),
    kind("two hand mace", "Two Hand Maces", "Two Hand Mace", HAND, "2HMace", "weapon.twomace"),
    kind("one hand sword", "One Hand Swords", "One Hand Sword", BOTH, "1HSword", "weapon.onesword"),
    kind("two hand sword", "Two Hand Swords", "Two Hand Sword", HAND, "2HSword", "weapon.twosword"),
    kind("one hand axe", "One Hand Axes", "One Hand Axe", BOTH, "1HAxe", "weapon.oneaxe"),
    kind("two hand axe", "Two Hand Axes", "Two Hand Axe", HAND, "2HAxe", "weapon.twoaxe"),
    kind("dagger", "Daggers", "Dagger", BOTH, "Dagger", "weapon.dagger"),
    kind("claw", "Claws", "Claw", BOTH, "Claw", "weapon.claw"),
    kind("flail", "Flails", "Flail", BOTH, "Flail", "weapon.flail"),
    kind("talisman", "Talismans", "Talisman", HAND, "Talisman", "weapon.talisman"),
    kind("trap", "Traps", "Trap", HAND, "Trap", "weapon.trap"),
    kind("life flask", "Life Flasks", "Flask", &["Flask 1"], "LifeFlask", "flask.life"),
    kind("mana flask", "Mana Flasks", "Flask", &["Flask 2"], "ManaFlask", "flask.mana"),
    kind("charm", "Charms", "Charm", &["Charm 1"], "Charm", "flask.charm"),
];
