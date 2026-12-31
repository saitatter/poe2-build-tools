// SPDX-License-Identifier: AGPL-3.0-only
//! Why does this character die, and which of its numbers are wasted? Read from PoB, worst first, each with what fixes it.
use std::collections::HashMap;

const ELEMENTS: [&str; 3] = ["Fire", "Cold", "Lightning"];
const AILMENTS: [(&str, f64, &str, &str, &str); 4] = [
    ("Bleed", 9.0, "bleeding", "bleeding", "Staunching Charm, or bleeding immunity on body armour"),
    ("CorruptedBlood", 5.0, "Corrupted Blood", "corrupted blood", "a jewel or charm with immunity to it"),
    ("Freeze", 7.0, "being frozen", "freeze", "Thawing Charm"),
    ("Poison", 5.0, "poison", "poison", "Antidote Charm"),
];

#[derive(Debug, Clone, Default)]
pub struct WeakData {
    pub value: HashMap<String, f64>,
    pub immune: Vec<String>,
    pub afoot: Vec<String>,
    pub charm: Vec<(String, String)>,
    pub flask: Vec<(String, f64, f64, f64)>,
    pub ward: Vec<(String, f64)>,
    pub resist: Vec<(String, f64, f64, f64)>,
}

pub fn read(text: &str) -> WeakData {
    let mut found = WeakData::default();
    for line in text.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 2 {
            continue;
        }
        let f = |i: usize| parts.get(i).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
        match parts[0] {
            "value" if parts.len() >= 3 => {
                found.value.insert(parts[1].to_owned(), f(2));
            }
            "immune" => found.immune.push(parts[1].to_owned()),
            "afoot" => found.afoot.push(parts[1].to_owned()),
            "charm" if parts.len() >= 3 => found.charm.push((parts[1].to_owned(), parts[2].to_owned())),
            "flask" if parts.len() >= 5 => found.flask.push((parts[1].to_owned(), f(2), f(3), f(4))),
            "ward" if parts.len() >= 3 => found.ward.push((parts[1].to_owned(), f(2))),
            "resist" if parts.len() >= 5 => found.resist.push((parts[1].to_owned(), f(2), f(3), f(4))),
            _ => {}
        }
    }
    found
}

pub fn dangers(found: &WeakData, mounted: bool) -> Vec<(f64, String, String)> {
    let v = |k: &str| found.value.get(k).copied().unwrap_or(0.0);
    let mut rows = vec![];
    for element in ["Fire", "Cold", "Lightning", "Chaos"] {
        let now = v(&format!("{element}Resist"));
        let most = v(&format!("{element}ResistMax"));
        if now < most {
            let more = 100.0 * ((100.0 - now) / (100.0 - most) - 1.0);
            let div = if element == "Chaos" { 6.0 } else { 3.0 };
            rows.push((
                more / div,
                format!("{element} resistance {} of {}: {more:.0}% more {} damage taken than at the cap", now as i64, most as i64, element.to_lowercase()),
                format!("{}% more on gear, a rune or a jewel", (most - now) as i64),
            ));
        }
    }
    let hit_list = ["Physical", "Fire", "Cold", "Lightning", "Chaos"].map(|e| (e, v(&format!("{e}MaximumHitTaken"))));
    let &(weakest, weak_val) = hit_list.iter().min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
    let mut vals: Vec<f64> = hit_list.iter().map(|&(_, val)| val).collect();
    vals.sort_by(f64::total_cmp);
    let others = vals[vals.len() / 2];
    if weak_val < 0.6 * others {
        let cure = if weakest == "Physical" {
            "more life or evasion, armour, or physical damage taken as another element".into()
        } else {
            format!("more {} resistance or life", weakest.to_lowercase())
        };
        rows.push((10.0, format!("{weakest} hits are the weak side: the largest one survived is {weak_val:.0}, against {others:.0} for the others"), cure));
    }
    for (ailment, weight, name, said, cure) in AILMENTS {
        if found.immune.iter().any(|i| i == ailment) || v(&format!("{ailment}AvoidChance")) >= 100.0 {
            continue;
        }
        let guard = found.charm.iter().find_map(|(n, text)| {
            let low = text.to_lowercase();
            (low.contains(&format!("immune to {said}")) || low.contains(&format!("immunity to {said}"))).then_some(n.as_str())
        });
        if let Some(guard) = guard {
            let mut chars = name.chars();
            let cap = chars.next().map_or(String::new(), |c| c.to_uppercase().collect::<String>() + chars.as_str());
            rows.push((1.0, format!("{cap} is stopped only while {guard} has charges"), "nothing, if it is full when you need it".into()));
        } else if ailment == "Bleed" {
            let es_note = if v("EnergyShield") > 0.0 { "; it goes past energy shield" } else { "" };
            rows.push((
                weight,
                format!(
                    "No protection from bleeding: a physical hit of 1000 that causes it takes about 300 life a second for 5 s, and twice that while you move ({:.0}% of your life a second){es_note}",
                    60000.0 / v("Life").max(1.0)
                ),
                cure.into(),
            ));
        } else {
            rows.push((weight, format!("No protection from {name}"), cure.into()));
        }
    }
    let drain = v("ManaPerSecondCost") - v("ManaRegenRecovery");
    if drain > 0.0 && v("Mana") / drain < 20.0 {
        let dry = found.value.get("DryEHP").copied().unwrap_or(0.0);
        let total_ehp = v("TotalEHP");
        let lost = if dry > 0.0 && total_ehp > 0.0 { 100.0 * (1.0 - dry / total_ehp) } else { 0.0 };
        let ehp_note = if lost >= 1.0 { format!(". Damage is taken from mana before life, so an empty pool also costs {lost:.0}% of the EHP") } else { String::new() };
        rows.push((
            if lost >= 5.0 { 8.0 } else { 4.0 },
            format!(
                "Mana is empty after {:.0} s of attacking without a break (cost {:.0}/s, regeneration {:.0}/s; leech and flasks not counted){ehp_note}",
                v("Mana") / drain,
                v("ManaPerSecondCost"),
                v("ManaRegenRecovery")
            ),
            "a cheaper skill on bosses, mana leech or regeneration, less mana cost from supports".into(),
        ));
    }
    for (name, _, mana, share) in &found.flask {
        if *share > 0.0 {
            let taken = mana * share / 100.0;
            rows.push((
                3.0 + 100.0 * taken / v("Life").max(1.0) / 2.0,
                format!("{name} takes {taken:.0} life each time it is used ({}% of the mana it gives)", *share as i64),
                "a mana flask without that modifier".into(),
            ));
        }
    }
    for (name, cost) in &found.ward {
        let ward = v("Ward");
        if ward > 0.0 && *cost > 0.3 * ward {
            let regen = v("WardRegenRecovery");
            let back = if regen > 0.0 { format!(" and {:.0} s to get it back", cost / regen) } else { String::new() };
            rows.push((
                6.0,
                format!("{name} spends {cost:.0} of {ward:.0} Runic Ward, the last protection before death{back}"),
                "Efficiency II on it, or leave the skill out".into(),
            ));
        }
    }
    if v("LifeRegenRecovery") + v("LifeLeechGainRate") < 0.02 * v("Life") {
        rows.push((
            4.0,
            format!("Only the life flask heals you in a fight: {:.0} life a second from regeneration and leech", v("LifeRegenRecovery") + v("LifeLeechGainRate")),
            "life leech, life regeneration or recovery on kill".into(),
        ));
    }
    let evade = v("EvadeChance");
    if evade > 0.0 && evade < 60.0 {
        rows.push((
            3.0,
            format!("Evasion avoids {evade:.0}% of attacks, so {:.0}% of them land", 100.0 - evade),
            "more evasion; it does nothing against ground effects".into(),
        ));
    }
    if mounted {
        rows.push((3.0, "While mounted, hits build up Heavy Stun and throw you off".into(), "avoid standing in packs; dismount for fights with many small hits".into()));
    }
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));
    rows
}

pub fn wasted(found: &WeakData) -> Vec<String> {
    let v = |k: &str| found.value.get(k).copied().unwrap_or(0.0);
    let mut lines = vec![];
    for element in ELEMENTS {
        let over = v(&format!("{element}ResistTotal")) - v(&format!("{element}ResistMax"));
        if over >= 10.0 {
            lines.push(format!(
                "{element} resistance is {} over the cap: that much can go when an item is replaced (some of it helps against curses and map modifiers)",
                over as i64
            ));
        }
    }
    for (element, resist, pen, share) in &found.resist {
        if *share >= 20.0 && pen >= resist {
            lines.push(format!(
                "{element} penetration {} against {} resistance of the boss: more penetration or {element} Exposure adds nothing ({share:.0}% of the hit is {})",
                *pen as i64,
                *resist as i64,
                element.to_lowercase()
            ));
        }
    }
    if v("AccuracyHitChance") >= 100.0 {
        lines.push("Hit chance is 100%: accuracy on new items adds nothing, unless something here scales with it".into());
    }
    let crit = v("CritChance");
    if crit > 0.0 && crit < 15.0 {
        lines.push(format!("Critical hit chance is {crit:.1}%: every critical damage bonus on jewels, gear and tree counts for that share of the hits only"));
    }
    if v("SpiritUnreserved") >= 10.0 {
        lines.push(format!("{} Spirit is free (see spirit_options)", v("SpiritUnreserved") as i64));
    }
    for name in &found.afoot {
        lines.push(format!("{name} cannot be used while mounted"));
    }
    lines
}

pub fn report(found: &WeakData, mounted: bool, conditions: &str) -> String {
    let mut lines = vec!["Why this character dies, worst first (the order is a judgement, the numbers are PoB's):".to_owned()];
    for (_, what, cure) in dangers(found, mounted) {
        lines.push(format!("  {what}"));
        lines.push(format!("      fix: {cure}"));
    }
    let waste = wasted(found);
    if waste.is_empty() {
        lines.push("Nothing is clearly wasted.".into());
    } else {
        lines.push("Wasted:".into());
        for text in waste {
            lines.push(format!("  {text}"));
        }
    }
    lines.push(format!(
        "Not seen by PoB: ground effects, map and Expedition modifiers, and what hit you. A picture of the debuffs at that moment tells more. Always on: {}.",
        if conditions.is_empty() { "no extra condition" } else { conditions }
    ));
    lines.join("\n")
}

pub fn value(engine: &mut dyn crate::pob_engine::Runner, xml: &[u8], conditions: &str, settings: &crate::config::Settings) -> Result<String, String> {
    let first = settings.skills.first().map(String::as_str).unwrap_or("");
    let out = engine.run("weak.lua", xml, &crate::measure::boss(first, &settings.disabled_skills, &[("conditions", conditions)]))?;
    let mounted = String::from_utf8_lossy(xml).contains("\"Rhoa Mount\"");
    Ok(report(&read(&out), mounted, conditions))
}
