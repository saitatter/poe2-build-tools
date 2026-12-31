// SPDX-License-Identifier: AGPL-3.0-only
//! What 20% quality is worth on every skill gem, with its price in Gemcutter's Prisms.
use crate::{
    config::Settings,
    measure::{legend, tables},
    pob_engine::Runner,
    trade::Market,
};

pub const PRISM: i32 = 5;

#[derive(Debug, Clone)]
pub struct GemRow {
    pub skill: String,
    pub gem: String,
    pub level: String,
    pub quality: i32,
    pub damage: f64,
    pub ehp: f64,
    pub effect: String,
}

pub fn rank(engine: &mut dyn Runner, xml: &[u8], conditions: &str, settings: &Settings) -> Result<Vec<GemRow>, String> {
    let found = &tables(engine, xml, "gems.lua", &settings.skills, &settings.disabled_skills, conditions, "", &[])?[0];
    let mut rows = vec![];
    for (n, line) in found[0].iter().enumerate().skip(1) {
        if line.len() < 10 {
            continue;
        }
        let mut dmg = vec![];
        for lines in found {
            let base: f64 = lines[0][1].parse().unwrap_or(0.0);
            let now: f64 = lines[n][5].parse().unwrap_or(0.0);
            dmg.push(if base != 0.0 { (now / base - 1.0) * 100.0 } else { 0.0 });
        }
        let base_ehp: f64 = found[0][0][2].parse().unwrap_or(1.0);
        let now_ehp: f64 = line[6].parse().unwrap_or(0.0);
        rows.push(GemRow {
            skill: line[1].clone(),
            gem: line[2].clone(),
            level: line[3].clone(),
            quality: line[4].parse().unwrap_or(0),
            damage: if dmg.is_empty() { 0.0 } else { dmg.iter().sum::<f64>() / dmg.len() as f64 },
            ehp: if base_ehp != 0.0 { (now_ehp / base_ehp - 1.0) * 100.0 } else { 0.0 },
            effect: line[9].clone(),
        });
    }
    Ok(rows)
}

pub fn prisms(row: &GemRow) -> i32 {
    (20 - row.quality + PRISM - 1).max(0) / PRISM
}

pub fn report(rows: &[GemRow], prism: Option<f64>, conditions: &str, settings: &Settings) -> String {
    let show = |r: &GemRow| {
        let in_sk = if r.skill != r.gem { format!(" (in {})", r.skill) } else { String::new() };
        let p = prisms(r);
        let cost = prism.map_or(String::new(), |v| format!(", ~{:.0} ex", f64::from(p) * v));
        format!("  {}{in_sk} | {}% -> 20% | {p} Gemcutter's Prisms{cost} | {}", r.gem, r.quality, r.effect)
    };
    let mut counted: Vec<&GemRow> = rows.iter().filter(|r| r.damage.abs() + r.ehp.abs() > 0.05).collect();
    counted.sort_by(|a, b| (b.damage + settings.ehp_weight * b.ehp).total_cmp(&(a.damage + settings.ehp_weight * a.ehp)));
    let silent: Vec<&GemRow> = rows.iter().filter(|r| r.damage.abs() + r.ehp.abs() <= 0.05).collect();
    let mut lines = vec!["Quality PoB can measure:".to_owned()];
    if counted.is_empty() {
        lines.push("  none".into());
    } else {
        for r in counted {
            lines.push(format!("{}\n      damage {:+.1}%, EHP {:+.1}%", show(r), r.damage, r.ehp));
        }
    }
    if !silent.is_empty() {
        lines.push("No effect in PoB; judge the text (it may still be worth it):".into());
        lines.extend(silent.into_iter().map(show));
    }
    lines.push("Gems with no quality effect in PoB's data are not listed.".into());
    lines.push(legend(conditions, "", 0.0, &settings.disabled_skills, settings.ehp_weight));
    lines.join("\n")
}

pub fn value(engine: &mut dyn Runner, xml: &[u8], market: &mut Market, conditions: &str, settings: &Settings) -> Result<String, String> {
    let rows = rank(engine, xml, conditions, settings)?;
    let prism = market.ninja().ok().and_then(|m| m.get("gemcutter's prism").copied());
    Ok(report(&rows, prism, conditions, settings))
}
