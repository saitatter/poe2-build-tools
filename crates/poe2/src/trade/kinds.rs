// SPDX-License-Identifier: AGPL-3.0-only
//! Every kind of item the upgrade search knows, and which kind a base type belongs to.
use crate::{measure::boss, pob_engine::Runner};
use std::collections::HashMap;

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

impl Kind {
    pub fn slots_csv(&self) -> String {
        self.slots.join(",")
    }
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

pub const FLASKS: &[&str] = &["life flask", "mana flask", "charm"];
pub const CASTER: &[&str] = &["staff", "wand", "sceptre"];
pub const SHIELDS: &[&str] = &["tower shield", "crest shield", "targe", "buckler"];
pub const ARMOUR: &[&str] = &["helmet", "body", "gloves", "boots", "focus", "tower shield", "crest shield", "targe", "buckler"];

pub fn by_name(name: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.name == name)
}

pub fn is_attack(name: &str) -> bool {
    by_name(name).is_some_and(|k| k.category.starts_with("weapon") && !CASTER.contains(&k.name))
}

pub fn is_armour(name: &str) -> bool {
    ARMOUR.contains(&name)
}

pub fn is_flask(name: &str) -> bool {
    FLASKS.contains(&name)
}

/// What `bases.lua` says, as `{kind of line: [fields]}`.
pub fn facts(
    engine: &mut dyn Runner,
    xml: &[u8],
    skill: &str,
    disabled: &str,
    name: Option<&str>,
    item: Option<&str>,
) -> Result<HashMap<String, Vec<Vec<String>>>, String> {
    let mut extra = vec![];
    if let Some(n) = name {
        extra.push(("name", n));
    }
    if let Some(t) = item {
        extra.push(("type", t));
    }
    let out = engine.run("bases.lua", xml, &boss(skill, disabled, &extra))?;
    let mut found: HashMap<String, Vec<Vec<String>>> = HashMap::new();
    for line in out.lines() {
        let mut parts = line.split('\t');
        if let Some(head) = parts.next() {
            found.entry(head.to_owned()).or_default().push(parts.map(str::to_owned).collect());
        }
    }
    Ok(found)
}

/// `(kind, base as the game writes it)` from the `"named"` lines of `facts()`.
pub fn of_base(rows: &[Vec<String>], name: &str) -> Result<(String, String), String> {
    for row in rows {
        if row.len() < 3 {
            continue;
        }
        let (base, item, subtype) = (&row[0], &row[1], &row[2]);
        for kind in &KINDS {
            if kind.item == item && (item != "Flask" || kind.name.starts_with(&subtype.to_lowercase())) {
                return Ok((kind.name.to_owned(), base.clone()));
            }
        }
    }
    let all: Vec<&str> = KINDS.iter().map(|k| k.name).collect();
    Err(format!("{name} is not a base type this search knows. Kinds: {}. Keys, tablets and other things: search_item", all.join(", ")))
}

/// `(kind, base or None)` for the name of a kind or of a base type.
pub fn resolve(engine: &mut dyn Runner, xml: &[u8], skill: &str, disabled: &str, wanted: &str) -> Result<(String, Option<String>), String> {
    let norm = wanted.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    if by_name(&norm).is_some() {
        return Ok((norm, None));
    }
    if norm == "shield" {
        return Err(format!("which shield: {}, or the name of a base", SHIELDS.join(", ")));
    }
    let f = facts(engine, xml, skill, disabled, Some(&norm), None)?;
    let rows = f.get("named").map(Vec::as_slice).unwrap_or(&[]);
    let (kind, base) = of_base(rows, wanted)?;
    Ok((kind, Some(base)))
}
