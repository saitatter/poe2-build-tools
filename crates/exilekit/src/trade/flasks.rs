// SPDX-License-Identifier: AGPL-3.0-only
//! Flasks and charms for find_upgrades. PoB's DPS does not include them, so nothing is ranked: they are compared by what PoB reads
//! from them (amount recovered, duration, charges and charges per use).
use super::{
    Market,
    kinds::by_name,
    listings::{item_link, mods, quality, search, summary},
    searches::{SearchOptions, SearchQuery, restrict},
};
use crate::{measure::TempTextFile, pob_engine::Runner, store};
use serde_json::{Map, Value, json};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

pub const AMOUNT: &str = "explicit.stat_700317374";
pub const PER_SECOND: &str = "explicit.stat_1873752457";
pub const COSTS_LIFE: &str = "explicit.stat_959641748";
pub const INSTANT_PART: &str = "explicit.stat_2503377690";
pub const INSTANT: &str = "explicit.stat_1526933524";
pub const ON_KILL: &str = "explicit.stat_828533480";

type FlaskSpec = (&'static str, &'static str, Option<&'static str>, &'static [(&'static str, Option<f64>)], &'static [(&'static str, Option<f64>)]);

fn specs(kind: &str) -> &'static [FlaskSpec] {
    match kind {
        "life flask" => &[
            ("amount + charges/s", "Ultimate Life Flask", None, &[(AMOUNT, Some(50.0)), (PER_SECOND, Some(0.1))], &[]),
            ("instant", "Ultimate Life Flask", None, &[(AMOUNT, Some(40.0))], &[(INSTANT, None), (INSTANT_PART, Some(20.0))]),
        ],
        "mana flask" => &[
            ("amount + charges/s", "Ultimate Mana Flask", None, &[(AMOUNT, Some(60.0)), (PER_SECOND, Some(0.1))], &[]),
            ("instant + charges/s", "Ultimate Mana Flask", None, &[(PER_SECOND, Some(0.1))], &[(INSTANT, None), (INSTANT_PART, Some(20.0))]),
        ],
        "charm" => &[
            ("bleed", "Staunching Charm", None, &[], &[(PER_SECOND, Some(0.1)), (ON_KILL, Some(20.0))]),
            ("stun", "Stone Charm", None, &[], &[(PER_SECOND, Some(0.1)), (ON_KILL, Some(20.0))]),
            ("Sanguis Heroum", "Staunching Charm", Some("Sanguis Heroum"), &[], &[]),
            ("Rite of Passage", "Golden Charm", Some("Rite of Passage"), &[], &[]),
        ],
        _ => &[],
    }
}

/// `[(label, query, sort)]`, cheapest first.
pub fn queries(kind: &str, level: u32, budget: i64, base: Option<&str>) -> Vec<SearchQuery> {
    let mut found = vec![];
    let mut seen = HashSet::new();
    let stat = |id: &str, least: Option<f64>| match least {
        Some(v) => json!({"id": id, "value": {"min": v}}),
        None => json!({"id": id}),
    };
    let category = by_name(kind).map_or("", |k| k.category);
    for &(label, usual, unique, need, any_of) in specs(kind) {
        let shape = format!("{need:?}|{any_of:?}");
        if let Some(b) = base
            && ((unique.is_some() && usual != b) || seen.contains(&shape))
        {
            continue;
        }
        seen.insert(shape);
        let mut stats = vec![json!({"type": "and", "filters": need.iter().map(|&(i, v)| stat(i, v)).collect::<Vec<_>>()})];
        if kind == "mana flask" {
            stats.push(json!({"type": "not", "filters": [{"id": COSTS_LIFE}]}));
        }
        if !any_of.is_empty() {
            stats.push(json!({"type": "count", "value": {"min": 1}, "filters": any_of.iter().map(|&(i, v)| stat(i, v)).collect::<Vec<_>>()}));
        }
        let mut query = json!({
            "status": {"option": "securable"},
            "type": base.unwrap_or(usual),
            "stats": stats,
            "filters": {
                "type_filters": {"filters": {"category": {"option": category}}},
                "req_filters": {"filters": {"lvl": {"max": level}}},
                "trade_filters": {"filters": {"price": {"max": budget}}},
            }
        });
        if let Some(u) = unique {
            query["name"] = json!(u);
        }
        let title = match (base, unique) {
            (Some(b), None) if kind != "charm" => format!("{b}: {label}"),
            (Some(b), None) => b.to_owned(),
            _ => label.to_owned(),
        };
        found.push((title, query, json!({"price": "asc"})));
    }
    found
}

pub fn flask_text(item: &Value) -> String {
    let mut lines = vec![format!("Rarity: {}", item["rarity"].as_str().unwrap_or("Normal"))];
    if let Some(name) = item["name"].as_str().filter(|s| !s.is_empty()) {
        lines.push(name.to_owned());
        lines.push(item["baseType"].as_str().or_else(|| item["typeLine"].as_str()).unwrap_or("").to_owned());
    } else {
        lines.push(item["typeLine"].as_str().unwrap_or("").to_owned());
    }
    let implicits = mods(item, "implicitMods");
    lines.push(format!("Quality: {}", quality(item)));
    lines.push(format!("Implicits: {}", implicits.len()));
    lines.extend(implicits);
    lines.extend(mods(item, "explicitMods"));
    lines.join("\n")
}

pub fn describe(values: &[f64], mana: bool) -> String {
    if values.len() < 7 {
        return String::new();
    }
    let (life, mana_total, duration, instant, used, most, gain) = (values[0], values[1], values[2], values[3], values[4], values[5], values[6]);
    format!(
        "{:.0} {} over {:.1}s, {:.0}% instant, {:.0}/{:.0} charges per use, x{:.2} charge gain",
        if mana { mana_total } else { life },
        if mana { "mana" } else { "life" },
        duration,
        instant,
        used,
        most,
        gain
    )
}

#[allow(clippy::too_many_arguments)]
pub fn report(
    engine: &mut dyn Runner,
    xml: &[u8],
    market: &mut Market,
    kind: &str,
    budgets: &[i64],
    level: u32,
    options: &SearchOptions,
    raw: &Path,
    replay: bool,
) -> Result<String, String> {
    let mut lines = vec![];
    let groups: Vec<(String, Vec<Value>)> = if replay {
        let saved = store::load(raw).map_err(|e| e.to_string())?;
        let Some(arr) = saved["groups"].as_array() else {
            return Err(format!("no saved listings for {kind}"));
        };
        arr.iter().filter_map(|g| Some((g[0].as_str()?.to_owned(), g[1].as_array()?.clone()))).collect()
    } else {
        let only = SearchOptions { require: options.require.clone(), ..SearchOptions::default() };
        let item_class = by_name(kind).map_or("", |k| k.class);
        let asked = restrict(
            &queries(kind, level, *budgets.last().unwrap_or(&0), options.base.as_deref()),
            &only,
            |cls, ms| market.filters(cls, ms).map_err(|e| e.to_string()),
            item_class,
            false,
        )?;
        let mut found_groups = vec![];
        let mut entries = Map::new();
        for one in asked {
            let mut failed = vec![];
            let got = search(
                market,
                std::slice::from_ref(&one),
                |s| {
                    if !s.trim().is_empty() {
                        lines.push(s.trim().to_owned());
                    }
                },
                Some(&mut failed),
                10,
                None,
            );
            let list: Vec<Value> = got.values().cloned().collect();
            for (k, v) in got {
                entries.insert(k, v);
            }
            found_groups.push((one.0, list));
            if !failed.is_empty() {
                break;
            }
        }
        if entries.is_empty() {
            lines.push("no listings".into());
            return Err(lines.join("\n"));
        }
        let groups_json: Vec<Value> = found_groups.iter().map(|(l, v)| json!([l, v])).collect();
        store::save(raw, &json!({"groups": groups_json, "listings": entries})).map_err(|e| e.to_string())?;
        found_groups
    };
    let mana = kind == "mana flask";
    let mut values: HashMap<String, Vec<f64>> = HashMap::new();
    if kind != "charm" {
        let texts: Vec<String> = groups.iter().flat_map(|(_, f)| f.iter().map(|e| flask_text(&e["item"]))).collect();
        let temp = TempTextFile::write(&texts).map_err(|e| e.to_string())?;
        let mut args = std::collections::BTreeMap::new();
        args.insert("items".into(), temp.slash());
        let out = engine.run("flasks.lua", xml, &args)?;
        for line in out.lines() {
            let mut parts = line.split_whitespace();
            if let Some(key) = parts.next() {
                let nums: Vec<f64> = parts.filter_map(|p| p.parse().ok()).collect();
                values.insert(key.to_owned(), nums);
            }
        }
        let worn = values.get(if mana { "now_mana" } else { "now_life" });
        lines.push(format!("Worn: {}", worn.map_or_else(|| "nothing".into(), |w| describe(w, mana))));
    }
    let mut number = 0usize;
    for (label, found) in &groups {
        lines.push(format!("\n== {label}"));
        for (place, entry) in found.iter().enumerate() {
            number += 1;
            if place >= 6 || entry["listing"]["price"].is_null() {
                continue;
            }
            lines.push(summary(entry));
            if let Some(v) = values.get(&number.to_string()) {
                lines.push(format!("      {}", describe(v, mana)));
            }
            lines.push(format!("      {}", item_link(market, entry)));
        }
    }
    lines.push("\nPoB's damage does not include flasks and charms, so this is not a ranking. A resistance charm is wasted when that resistance is capped.".into());
    Ok(lines.join("\n"))
}
