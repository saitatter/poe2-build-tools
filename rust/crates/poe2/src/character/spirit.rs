// SPDX-License-Identifier: AGPL-3.0-only
//! Persistent skills that could use free spirit: what they cost and what PoB counts of them.
use crate::{
    config::Settings,
    measure::{legend, tables},
    pob_engine::Runner,
};
use std::collections::BTreeMap;

pub fn value(engine: &mut dyn Runner, xml: &[u8], spirit: Option<i32>, conditions: &str, settings: &Settings) -> Result<String, String> {
    let limit_str = spirit.map(|s| s.to_string());
    let first_skill: Vec<String> = settings.skills.iter().take(1).cloned().collect();
    let mut extra = vec![];
    if let Some(ref l) = limit_str {
        extra.push(("limit", l.as_str()));
    }
    let first = &tables(engine, xml, "spirit.lua", &first_skill, &settings.disabled_skills, conditions, "", &extra)?[0][0];
    if first.len() < 2 {
        return Err("spirit.lua returned no baseline".into());
    }
    let free = first[0].get(1).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0) as i32;
    let limit_shown = spirit.unwrap_or(free);
    let base: f64 = first[1].get(1).and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let pool: f64 = first[1].get(2).and_then(|s| s.parse().ok()).unwrap_or(1.0);
    let mut skills: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut damage: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let mut costs: Vec<i32> = vec![];
    for line in first {
        if line.first().map(String::as_str) == Some("skill") && line.len() >= 8 {
            let d: f64 = line[4].parse().unwrap_or(0.0);
            damage.insert(line[1].clone(), vec![if base != 0.0 { d / base - 1.0 } else { 0.0 }]);
            skills.insert(line[1].clone(), line.clone());
        } else if line.first().map(String::as_str) == Some("cost") && line.len() >= 3 {
            costs.push(line[2].parse().unwrap_or(0));
        }
    }
    let names: Vec<String> = skills
        .iter()
        .filter(|(name, line)| {
            let d = damage[*name][0];
            let e = line[5].parse::<f64>().unwrap_or(pool) / pool - 1.0;
            d.abs() > 0.0005 || e.abs() > 0.0005
        })
        .map(|(n, _)| n.clone())
        .collect();
    if !names.is_empty() && settings.skills.len() > 1 {
        let only = names.join("|");
        let mut more = extra.clone();
        more.push(("only", &only));
        let rest = &tables(engine, xml, "spirit.lua", &settings.skills[1..], &settings.disabled_skills, conditions, "", &more)?[0];
        for lines in rest {
            let b: f64 = lines.get(1).and_then(|l| l.get(1)).and_then(|s| s.parse().ok()).unwrap_or(1.0);
            for line in lines {
                if line.first().map(String::as_str) == Some("skill")
                    && line.len() >= 5
                    && let Some(vec) = damage.get_mut(&line[1])
                {
                    let d: f64 = line[4].parse().unwrap_or(0.0);
                    vec.push(if b != 0.0 { d / b - 1.0 } else { 0.0 });
                }
            }
        }
    }
    let rows: Vec<(f64, f64, i32, String, i32, String)> = skills
        .iter()
        .map(|(name, line)| {
            let ds = &damage[name];
            let mean = if ds.is_empty() { 0.0 } else { ds.iter().sum::<f64>() / ds.len() as f64 * 100.0 };
            let ehp = (line[5].parse::<f64>().unwrap_or(pool) / pool - 1.0) * 100.0;
            (mean, ehp, line[2].parse().unwrap_or(0), name.clone(), line[3].parse().unwrap_or(0), line[7].clone())
        })
        .collect();
    let mut lines = vec![format!("Free spirit: {free}. Shown: skills that cost up to {limit_shown}.")];
    let mut counted: Vec<_> = rows.iter().filter(|r| r.0.abs() > 0.05 || r.1.abs() > 0.05).collect();
    counted.sort_by(|a, b| (b.0 + settings.ehp_weight * b.1).total_cmp(&(a.0 + settings.ehp_weight * a.1)));
    lines.push("With an effect in PoB:".into());
    if counted.is_empty() {
        lines.push("  none".into());
    } else {
        for r in &counted {
            lines.push(format!("  damage {:+.1}%, EHP {:+.1}% | {} spirit | {} (level {}) | {}", r.0, r.1, r.2, r.3, r.4, r.5));
        }
    }
    let mut silent: Vec<_> = rows.iter().filter(|r| r.0.abs() <= 0.05 && r.1.abs() <= 0.05).collect();
    silent.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| a.3.cmp(&b.3)));
    if !silent.is_empty() {
        lines.push("No effect in PoB. That does not mean useless: triggers, explosions and conditional buffs are not in the DPS.".into());
        for r in silent {
            lines.push(format!("  {} spirit | {} (level {}) | {}", r.2, r.3, r.4, r.5));
        }
    }
    if rows.is_empty()
        && let Some(cheapest) = costs.into_iter().min()
    {
        lines.push(format!("Nothing fits. Cheapest: {cheapest} spirit. Pass spirit=N to see what more would buy."));
    }
    lines.push("Levels are the highest your level and attributes allow. Weapon requirements are not checked.".into());
    lines.push(legend(conditions, "", 0.0, &settings.disabled_skills, settings.ehp_weight));
    Ok(lines.join("\n"))
}
