// SPDX-License-Identifier: AGPL-3.0-only
//! What fight conditions and affinities are worth to the build.
use crate::{
    config::Settings,
    measure::{legend, tables},
    pob_engine::Runner,
};
use regex::Regex;
use std::sync::LazyLock;

static PREFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new("^(condition|buff)").unwrap());

fn camel_words(name: &str) -> String {
    let stripped = PREFIX.replace(name, "");
    let mut out = String::new();
    let chars: Vec<char> = stripped.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if i > 0 && chars[i - 1].is_ascii_lowercase() && (c.is_ascii_uppercase() || c.is_ascii_digit()) {
            out.push(' ');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

pub type RankedLine = (Vec<String>, f64, f64, f64);

/// `[(line without its 4 passiveNumbers, mean damage %, EHP %, score)]`, best first.
pub fn rank(engine: &mut dyn Runner, xml: &[u8], script: &str, conditions: &str, settings: &Settings) -> Result<Vec<RankedLine>, String> {
    let found = &tables(engine, xml, script, &settings.skills, &settings.disabled_skills, conditions, "", &[])?[0];
    let start = if script == "conditions.lua" { 2 } else { 5 };
    let mut rows = vec![];
    for (n, line) in found[0].iter().enumerate().skip(1) {
        if line.len() < start + 4 {
            continue;
        }
        let mut damage = vec![];
        for lines in found {
            let base_dps: f64 = lines[0][1].parse().unwrap_or(0.0);
            let now_dps: f64 = lines[n][start].parse().unwrap_or(0.0);
            damage.push(if base_dps != 0.0 { (now_dps / base_dps - 1.0) * 100.0 } else { 0.0 });
        }
        let base_ehp: f64 = found[0][0][2].parse().unwrap_or(1.0);
        let now_ehp: f64 = found[0][n][start + 1].parse().unwrap_or(0.0);
        let ehp = if base_ehp != 0.0 { (now_ehp / base_ehp - 1.0) * 100.0 } else { 0.0 };
        let mean = if damage.is_empty() { 0.0 } else { damage.iter().sum::<f64>() / damage.len() as f64 };
        let mut kept = line[..start].to_vec();
        kept.extend_from_slice(&line[start + 4..]);
        rows.push((kept, mean, ehp, mean + settings.ehp_weight * ehp));
    }
    rows.sort_by(|a, b| b.3.total_cmp(&a.3));
    Ok(rows)
}

pub fn conditions_value(engine: &mut dyn Runner, xml: &[u8], conditions: &str, settings: &Settings) -> Result<String, String> {
    let mut lines = vec!["What each condition adds while it holds (PoB name in brackets, for the other tools' conditions= and sometimes=):".to_owned()];
    for (row, damage, ehp, score) in rank(engine, xml, "conditions.lua", conditions, settings)? {
        if score.abs() >= 0.5 && row.len() >= 2 {
            lines.push(format!("  {score:+5.1} | damage {damage:+.1}%, EHP {ehp:+.1}% | {} ({})", camel_words(&row[1]), row[1]));
        }
    }
    lines.push("Only a gain if the build can cause it: PoB does not say whether it does, nor how often. Shock counts at PoB's default strength.".into());
    lines.push(legend(conditions, "", 0.0, &settings.disabled_skills, settings.ehp_weight));
    Ok(lines.join("\n"))
}

pub fn affinities_value(engine: &mut dyn Runner, xml: &[u8], conditions: &str, settings: &Settings) -> Result<String, String> {
    let mut lines = vec!["Affinities with what is worn now (bonuses reached / all of them):".to_owned()];
    for (row, damage, ehp, score) in rank(engine, xml, "affinities.lua", conditions, settings)? {
        if score < 1.0 || row.len() < 6 {
            continue;
        }
        let name = title_case(&row[1]);
        let tag = row[2].replace('_', " ");
        let items: usize = row[3].parse().unwrap_or(0);
        let count: usize = row[4].parse().unwrap_or(0);
        let bonuses: Vec<&str> = row[5].split('\x1f').collect();
        let next = if items < count { bonuses.get(items).map_or(String::new(), |b| format!(" | next: {b}")) } else { String::new() };
        lines.push(format!(
            "  {score:+5.1} | damage {damage:+.1}%, EHP {ehp:+.1}% | {name} | {} of {count}, {items} worn items count (tag {tag}){next}",
            items.min(count)
        ));
    }
    if lines.len() == 1 {
        lines.push("  none adds anything".into());
    }
    lines.push("The unique jewel Pale Sovereign's Demand grants them, one roll per strength (lesser, moderate, greater); find_upgrades jewel looks for the best.".into());
    lines.push("Changing an item changes the count: check_set counts it.".into());
    lines.push(legend(conditions, "", 0.0, &settings.disabled_skills, settings.ehp_weight));
    Ok(lines.join("\n"))
}

fn title_case(s: &str) -> String {
    s.split_whitespace()
        .map(|w| {
            let mut ch = w.chars();
            match ch.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), ch.as_str().to_lowercase()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
