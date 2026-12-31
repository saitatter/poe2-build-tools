// SPDX-License-Identifier: AGPL-3.0-only
//! Every skill of the build side by side: damage to a boss and to a normal enemy, what it costs, and what it reaches.
use crate::util::general;
use std::collections::HashMap;

#[derive(Debug, Clone, Default)]
pub struct SkillRow {
    pub holder: String,
    pub name: String,
    pub part: String,
    pub dps: f64,
    pub speed: f64,
    pub mana_second: f64,
    pub mana: f64,
    pub ward: f64,
    pub projectiles: f64,
    pub chains: f64,
    pub forks: f64,
    pub pierces: f64,
    pub radius: f64,
    pub hidden: Vec<String>,
}

pub type SkillKey = (String, String, String, String);

pub fn read(text: &str) -> HashMap<SkillKey, SkillRow> {
    let mut rows = HashMap::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 16 {
            continue;
        }
        let f = |i: usize| parts[i].parse::<f64>().unwrap_or(0.0);
        let key = (parts[1].to_owned(), parts[2].to_owned(), parts[3].to_owned(), parts[4].to_owned());
        let hidden: Vec<String> = parts[15].split(", ").filter(|s| !s.is_empty()).map(str::to_owned).collect();
        rows.insert(
            key,
            SkillRow {
                holder: parts[2].to_owned(),
                name: parts[3].to_owned(),
                part: parts[4].to_owned(),
                dps: f(5),
                speed: f(6),
                mana_second: f(7),
                mana: f(8),
                ward: f(9),
                projectiles: f(10),
                chains: f(11),
                forks: f(12),
                pierces: f(13),
                radius: f(14),
                hidden,
            },
        );
    }
    rows
}

pub fn reach(row: &SkillRow) -> String {
    let mut parts = vec![];
    if row.projectiles > 1.0 {
        parts.push(format!("{} projectiles", general(row.projectiles, 6)));
    }
    if row.chains > 0.0 {
        parts.push(format!("{} chains", general(row.chains, 6)));
    }
    if row.forks > 0.0 {
        parts.push(format!("{} forks", general(row.forks, 6)));
    }
    if row.pierces > 0.0 {
        parts.push(format!("pierces {}", general(row.pierces, 6)));
    }
    if row.radius > 0.0 {
        parts.push(format!("{:.1} m area", row.radius));
    }
    if parts.is_empty() { "one target".into() } else { parts.join(", ") }
}

pub fn report(boss: &HashMap<SkillKey, SkillRow>, normal: &HashMap<SkillKey, SkillRow>, mana: f64, regeneration: f64, conditions: &str) -> String {
    let mut rows: Vec<(&SkillKey, &SkillRow)> = boss.iter().collect();
    rows.sort_by(|a, b| b.1.dps.total_cmp(&a.1.dps));
    if rows.is_empty() {
        return "PoB has no damage for any skill of this build.".into();
    }
    let best = rows[0].1.dps;
    let mut lines = vec!["Damage to ONE target, best first (boss / normal enemy, share of the best):".to_owned()];
    for &(key, row) in &rows {
        if row.dps < 0.01 * best {
            continue;
        }
        let mut name = row.name.clone();
        if !row.part.is_empty() {
            name.push_str(&format!(" ({})", row.part));
        }
        if !row.holder.is_empty() {
            name.push_str(&format!(" in {}", row.holder));
        }
        let drain = row.mana_second - regeneration;
        let cost = if row.mana == 0.0 {
            "no mana".into()
        } else {
            let empty = if mana > 0.0 && drain > 0.0 && row.holder.is_empty() { format!(", empty after {:.0} s of use", mana / drain) } else { String::new() };
            format!("{:.0} mana a use{empty}", row.mana)
        };
        let ward = if row.ward > 0.0 { format!(", {:.0} Runic Ward", row.ward) } else { String::new() };
        let hid = if row.hidden.is_empty() { String::new() } else { format!(" | not all calculated: {}", row.hidden.join(", ")) };
        let norm_dps = normal.get(key).map_or(row.dps, |r| r.dps);
        lines.push(format!("  {:7.0} / {:7.0}  {:3.0}% | {name} | {cost}{ward} | {}{hid}", row.dps, norm_dps, 100.0 * row.dps / best, reach(row)));
    }
    let own: Vec<&SkillRow> = rows.iter().map(|&(_, r)| r).filter(|r| r.holder.is_empty() && r.speed > 0.0).collect();
    if own.len() > 1 && own[0].name != own[1].name && own[0].dps > 1.5 * own[1].dps {
        lines.push(format!("For a single strong enemy use {}: {:.1} times the damage of {}.", own[0].name, own[0].dps / own[1].dps, own[1].name));
    }
    lines.push("One projectile and one part of a skill are counted: extra projectiles, chains, forks and parts such as a beam hit other enemies, so they matter in packs and not in this order.".into());
    lines.push(format!(
        "A skill inside another one works only while that one is active. Always on: {}.",
        if conditions.is_empty() { "no extra condition" } else { conditions }
    ));
    lines.join("\n")
}

pub fn value(engine: &mut dyn crate::pob_engine::Runner, xml: &[u8], conditions: &str, loadout: Option<&str>, disabled: &str) -> Result<String, String> {
    let mut base = std::collections::BTreeMap::from([("off".to_owned(), disabled.to_owned()), ("conditions".to_owned(), conditions.to_owned())]);
    if let Some(lo) = loadout.filter(|s| !s.is_empty()) {
        base.insert("loadout".into(), lo.to_owned());
    }
    let mut boss_args = base.clone();
    boss_args.insert("boss".into(), "Pinnacle".into());
    let mut norm_args = base;
    norm_args.insert("boss".into(), "None".into());
    let boss_rows = read(&engine.run("skills.lua", xml, &boss_args)?);
    let normal_rows = read(&engine.run("skills.lua", xml, &norm_args)?);
    let weak = engine.run("weak.lua", xml, &boss_args)?;
    let mut mana = 0.0;
    let mut regen = 0.0;
    for line in weak.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.first() == Some(&"value") && parts.len() >= 3 {
            if parts[1] == "Mana" {
                mana = parts[2].parse().unwrap_or(0.0);
            } else if parts[1] == "ManaRegenRecovery" {
                regen = parts[2].parse().unwrap_or(0.0);
            }
        }
    }
    Ok(report(&boss_rows, &normal_rows, mana, regen, conditions))
}
