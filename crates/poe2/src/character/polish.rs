// SPDX-License-Identifier: AGPL-3.0-only
//! What can be raised on the things already worn: gem levels, quality, runeforged bases and catalysts.
use crate::{
    config::Settings,
    measure::{FIELDS, cautions, combined, gains, legend, problems, tables},
    pob_engine::Runner,
    trade::{Error, Market},
};
use regex::Regex;
use serde_json::json;
use std::{collections::HashMap, sync::LazyLock};

const SITE: &str = "https://poe2db.tw/us/Verisium";

static TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").unwrap());
static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());
static FORGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"Runeforging: ([^,:]{3,40}), Verisium (\d+)").unwrap());

/// `{name of the new base: Verisium}`
pub fn forge_costs(page: &str) -> HashMap<String, u32> {
    let stripped = TAGS.replace_all(page, " ");
    let text = SPACES.replace_all(&stripped, " ");
    let mut out = HashMap::new();
    for cap in FORGE.captures_iter(&text) {
        let name = format!("Runeforged {}", cap[1].trim());
        if text.contains(&name)
            && let Ok(cost) = cap[2].parse::<u32>()
        {
            out.insert(name, cost);
        }
    }
    out
}

pub fn verisium(market: &mut Market) -> HashMap<String, u32> {
    let val = market.cached("runeforging costs", 24.0 * 7.0, 0.0, |_| {
        let resp = ureq::get(SITE).header("User-Agent", "poe2-price-helper").call().map_err(|e| Error::Site(format!("no Verisium costs from poe2db.tw: {e}")))?;
        let text = resp.into_body().read_to_string().map_err(|e| Error::Site(e.to_string()))?;
        let costs = forge_costs(&text);
        if costs.is_empty() {
            return Err(Error::Site("the Verisium page of poe2db.tw has changed".into()));
        }
        Ok(json!(costs))
    });
    val.ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
}

#[derive(Debug, Clone)]
pub struct PolishRow {
    pub kind: String,
    pub name: String,
    pub place: String,
    pub score: f64,
    pub damage: f64,
    pub ehp: f64,
    pub price: Option<f64>,
    pub how: String,
    pub step: (String, String, String),
    pub broken: Vec<String>,
    pub cautions: Vec<String>,
    pub cost: String,
}

fn price_line(line: &[String], known: &HashMap<String, f64>, costs: &HashMap<String, u32>) -> (Option<f64>, String) {
    match line[0].as_str() {
        "gem" => {
            let mut ch = line[4].chars();
            let cap = ch.next().map_or(String::new(), |c| format!("{}{}", c.to_uppercase(), ch.as_str()));
            let name = format!("Uncut {cap} Gem (Level {})", line[5]);
            (known.get(&name.to_lowercase()).copied(), format!("{name}, from level {}", line[3]))
        }
        "quality" => {
            let orb = if line[1].starts_with("Weapon") { "Blacksmith's Whetstone" } else { "Armourer's Scrap" };
            let count = (20 - line[3].parse::<i32>().unwrap_or(0)).max(0);
            let p = known.get(&orb.to_lowercase()).map(|v| v * f64::from(count));
            (p, format!("up to {count} x {orb}, from {}% quality", line[3]))
        }
        "catalyst" => {
            let orb = format!("{} Catalyst", line[4]);
            let count = (20 - line[3].parse::<i32>().unwrap_or(0)).max(0);
            let p = known.get(&orb.to_lowercase()).map(|v| v * f64::from(count));
            (p, format!("up to {count} x {orb}; replaces another catalyst's quality"))
        }
        _ => {
            let c = costs.get(&line[3]).map_or_else(|| "Verisium (see the anvil)".into(), |v| format!("{v} Verisium"));
            (Some(0.0), format!("runeforging for {c}: keeps modifiers and sockets"))
        }
    }
}

pub fn rank(
    engine: &mut dyn Runner,
    xml: &[u8],
    known: &HashMap<String, f64>,
    conditions: &str,
    costs: &HashMap<String, u32>,
    settings: &Settings,
) -> Result<Vec<PolishRow>, String> {
    let found = &tables(engine, xml, "polish.lua", &settings.skills, &settings.disabled_skills, conditions, "", &[])?[0];
    let size = FIELDS.len();
    let old = combined(&found.iter().map(|l| l[0].clone()).collect::<Vec<_>>(), found[0][0].len().saturating_sub(size));
    let mut rows = vec![];
    for (at, line) in found[0].iter().enumerate().skip(1) {
        if line.len() < size + 4 {
            continue;
        }
        let same: Vec<Vec<String>> = found.iter().filter_map(|l| l.get(at).cloned()).collect();
        let new = combined(&same, line.len().saturating_sub(size));
        let (dps, ehp, score) = gains(&new, &old, settings.ehp_weight);
        let kind = line[0].as_str();
        let (name, step) = match kind {
            "gem" => (format!("{} to level {}", line[2], line[5]), ("level".into(), line[2].clone(), line[5].clone())),
            "quality" => (format!("{} to 20% quality", line[2]), ("gear quality".into(), line[1].clone(), String::new())),
            "runeforge" => (line[3].clone(), ("runeforge".into(), line[1].clone(), line[4].clone())),
            _ => (format!("{} Catalysts on {}", line[4], line[2]), ("catalyst".into(), line[1].clone(), line[4].clone())),
        };
        let (price, how_raw) = price_line(line, known, costs);
        let place = format!("{kind} {}", if kind == "gem" { &line[2] } else { &line[1] });
        let how = if kind == "gem" { how_raw } else { format!("{}: {how_raw}", line[1]) };
        let cost = if kind == "runeforge" { costs.get(&line[3]).map_or(String::new(), |v| format!("{v} Verisium")) } else { String::new() };
        rows.push(PolishRow {
            kind: kind.into(),
            name,
            place,
            score,
            damage: if dps.is_empty() { 0.0 } else { dps.iter().sum::<f64>() / dps.len() as f64 },
            ehp,
            price,
            how,
            step,
            broken: problems(&new, &old),
            cautions: cautions(&new, &old),
            cost,
        });
    }
    Ok(rows)
}

pub fn best(rows: &[PolishRow]) -> Vec<PolishRow> {
    let mut chosen: HashMap<String, PolishRow> = HashMap::new();
    for row in rows {
        if let Some(p) = row.price
            && row.broken.is_empty()
            && row.score > 0.3
        {
            let net = row.score - p / 60.0;
            let better = chosen.get(&row.place).is_none_or(|prev| net > prev.score - prev.price.unwrap_or(0.0) / 60.0);
            if better {
                chosen.insert(row.place.clone(), row.clone());
            }
        }
    }
    let mut out: Vec<PolishRow> = chosen.into_values().collect();
    out.sort_by(|a, b| b.score.total_cmp(&a.score));
    out
}

pub fn report(rows: &[PolishRow], conditions: &str, settings: &Settings) -> String {
    let price_str = |r: &PolishRow| {
        if !r.cost.is_empty() { r.cost.clone() } else { r.price.map_or_else(|| "price unknown".into(), |p| format!("~{p:.0} ex")) }
    };
    let mut lines = vec!["What can be raised on the worn things, each measured alone:".to_owned()];
    for row in best(rows) {
        lines.push(format!("  {:+5.1} | damage {:+.1}%, EHP {:+.1}% | {} | {} | {}", row.score, row.damage, row.ehp, price_str(&row), row.name, row.how));
        for c in &row.cautions {
            lines.push(format!("         CAREFUL: {c}"));
        }
    }
    if lines.len() == 1 {
        lines.push("  nothing".into());
    }
    for r in rows.iter().filter(|r| r.price.is_none() && r.broken.is_empty() && r.score >= 1.0) {
        lines.push(format!("No price known: {:+.1} {}", r.score, r.name));
    }
    let mut quiet: HashMap<&str, &PolishRow> = HashMap::new();
    for r in rows {
        if r.kind == "gem" && r.damage.abs() + r.ehp.abs() < 0.05 {
            quiet.entry(r.step.1.as_str()).or_insert(r);
        }
    }
    if !quiet.is_empty() {
        lines.push("No gain for the skills in config.json, but a level still helps the gem itself:".into());
        for r in quiet.values() {
            lines.push(format!("  {} | {} | {}", r.name, price_str(r), r.how));
        }
    }
    if rows.iter().any(|r| r.kind == "runeforge") {
        lines.push("Runeforging trades some defence for Runic Ward; Verisium costs are from poe2db.tw; the anvil shows the real one.".into());
    }
    lines.push(legend(conditions, "", 0.0, &settings.disabled_skills, settings.ehp_weight));
    lines.join("\n")
}

pub fn value(engine: &mut dyn Runner, xml: &[u8], market: &mut Market, conditions: &str, settings: &Settings) -> Result<String, String> {
    let (known, note): (HashMap<String, f64>, String) = match market.ninja() {
        Ok(m) => (m.iter().map(|(k, &v)| (k.clone(), v)).collect(), String::new()),
        Err(e) => (HashMap::new(), format!("\nNo prices: {e}")),
    };
    let costs = verisium(market);
    let rows = rank(engine, xml, &known, conditions, &costs, settings)?;
    Ok(format!("{}{note}", report(&rows, conditions, settings)))
}
