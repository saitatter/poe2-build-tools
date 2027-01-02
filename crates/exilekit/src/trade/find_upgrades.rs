// SPDX-License-Identifier: AGPL-3.0-only
//! Find upgrades for one or more equipment slots on the official trade site and rank them with Path of Building.
use super::{
    Market, finish, flasks,
    kinds::{by_name, facts, is_armour, is_attack, is_flask, resolve},
    listings::{drawbacks, item_link, mods, pob_text, query_link_sorted, search, summary},
    report,
    searches::{Needs, SearchOptions, SearchQuery, WeightedMod, overlooked, plain_queries, queries, rare_only, restrict, weapon_queries, weighted_query},
    uniques, worth,
};
use crate::{
    builds,
    config::Settings,
    measure::{CAP, MeasuredSlots, Numbers, TempTextFile, boss, cautions, combined, gains, measure_items, problems},
    pob_engine::Runner,
    store,
};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::LazyLock,
};

pub const REUSE_MINUTES: f64 = 30.0;
pub const PATIENCE: f64 = 3600.0;
pub const PAIRED: usize = 24;

pub const RUNES: &[(&str, &str)] =
    &[("Greater Desert Rune", "+18% to Fire Resistance"), ("Greater Glacial Rune", "+18% to Cold Resistance"), ("Greater Storm Rune", "+18% to Lightning Resistance")];

const COMMON: &[&str] = &[
    "+80 to maximum Life",
    "+30% to Fire Resistance",
    "+30% to Cold Resistance",
    "+30% to Lightning Resistance",
    "+15% to Chaos Resistance",
    "+20 to Dexterity",
    "+20 to Strength",
    "+20 to Intelligence",
];
const ATTACK: &[&str] = &[
    "Adds 8 to 14 Physical Damage to Attacks",
    "Adds 2 to 40 Lightning Damage to Attacks",
    "Adds 12 to 20 Cold Damage to Attacks",
    "Adds 14 to 22 Fire Damage to Attacks",
];
const CRIT: &[&str] = &["30% increased Critical Hit Chance", "30% increased Critical Damage Bonus"];
const DEFENCES: &[&str] = &["+100 to Evasion Rating", "60% increased Evasion Rating"];

static NON_ALPHA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^a-z]+").unwrap());
static BUILD_LEVEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<Build[^>]*\blevel="(\d+)""#).unwrap());

pub fn common_mods(name: &str) -> Vec<&'static str> {
    let mut out = vec![];
    match name {
        "helmet" => {
            out.extend(COMMON);
            out.extend(DEFENCES);
            out.extend(["30% increased Critical Hit Chance", "+200 to Accuracy Rating"]);
        }
        "body" => {
            out.extend(COMMON);
            out.extend(DEFENCES);
            out.push("+40 to Spirit");
        }
        "gloves" => {
            out.extend(COMMON);
            out.extend(DEFENCES);
            out.extend(ATTACK);
            out.extend(["10% increased Attack Speed", "30% increased Critical Damage Bonus", "+200 to Accuracy Rating"]);
        }
        "boots" => {
            out.extend(COMMON);
            out.extend(DEFENCES);
            out.push("30% increased Movement Speed");
        }
        "amulet" => {
            out.extend(COMMON);
            out.extend(CRIT);
            out.extend([
                "+2 to Level of all Projectile Skills",
                "+40 to Spirit",
                "+10 to all Attributes",
                "+12% to all Elemental Resistances",
                "6% increased maximum Life",
                "30% increased Evasion Rating",
            ]);
        }
        "ring" => {
            out.extend(COMMON);
            out.extend(ATTACK);
            out.extend(["+12% to all Elemental Resistances", "25% increased Lightning Damage", "+200 to Accuracy Rating"]);
        }
        "belt" => out.extend(COMMON),
        "quiver" => {
            out.extend(ATTACK);
            out.extend([
                "+2 to Level of all Projectile Skills",
                "12% increased Attack Speed",
                "30% increased Critical Hit Chance for Attacks",
                "30% increased Critical Damage Bonus for Attack Damage",
                "40% increased Damage with Bow Skills",
            ]);
        }
        "jewel" => out.extend([
            "15% increased Attack Damage",
            "12% increased Elemental Damage",
            "12% increased Lightning Damage",
            "4% increased Attack Speed",
            "4% increased Attack Speed with Bows",
            "15% increased Damage with Bows",
            "12% increased Projectile Damage",
            "12% increased Critical Hit Chance",
            "15% increased Critical Damage Bonus",
            "2% increased maximum Life",
            "15% increased Evasion Rating",
            "Companions deal 15% increased Damage",
            "15% increased Damage with Hits against Rare and Unique Enemies",
        ]),
        _ => {}
    }
    out
}

pub fn build_level(xml: &[u8]) -> u32 {
    let text = String::from_utf8_lossy(xml);
    BUILD_LEVEL.captures(&text).and_then(|c| c[1].parse().ok()).unwrap_or(100)
}

#[derive(Debug, Clone)]
pub enum CollectError {
    Unusable(String),
    Other(String),
}

impl std::fmt::Display for CollectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (CollectError::Unusable(s) | CollectError::Other(s)) = self;
        f.write_str(s)
    }
}

/// Measure blank base + one item per modifier text in PoB.
pub fn bench(engine: &mut dyn Runner, xml: &[u8], name: &str, base: &str, texts: &[String], skills: &[String], disabled: &str) -> Result<MeasuredSlots, CollectError> {
    let kind = by_name(name).ok_or_else(|| CollectError::Other(format!("unknown kind {name}")))?;
    let blank = format!("Rarity: Rare\nBlank\n{base}\nItem Level: 80\nImplicits: 0");
    let mut all = vec![blank.clone()];
    for t in texts {
        all.push(format!("{blank}\n{t}"));
    }
    let slots = kind.slots_csv();
    let (results, worn) = measure_items(engine, xml, &all, &slots, skills, disabled).map_err(CollectError::Other)?;
    let fits: Vec<&String> = worn.keys().filter(|s| results.contains_key(&(1, (*s).clone()))).collect();
    if fits.is_empty() {
        return Err(CollectError::Unusable(format!("PoB cannot equip a {base} in {slots} of this build")));
    }
    if kind.category.starts_with("weapon") && !fits.iter().any(|s| results[&(1, (*s).clone())].dps.iter().any(|&d| d != 0.0)) {
        return Err(CollectError::Unusable(format!("{} do nothing with a {name}", skills.join(" and "))));
    }
    Ok((results, worn))
}

/// `(base to measure modifiers on, (DPS, physical DPS) of the worn weapon if it is of this kind)`.
pub fn measuring_base(engine: &mut dyn Runner, xml: &[u8], name: &str, skills: &[String], disabled: &str, asked: Option<&str>) -> Result<(String, (f64, f64)), String> {
    let kind = by_name(name).ok_or_else(|| format!("unknown kind {name}"))?;
    let first_skill = skills.first().map(String::as_str).unwrap_or("");
    let known = facts(engine, xml, first_skill, disabled, None, Some(kind.item))?;
    if let Some(rows) = known.get("worn") {
        for r in rows {
            if r.len() >= 5 && kind.slots.contains(&r[0].as_str()) && r[1] == kind.item {
                return Ok((r[2].clone(), (r[3].parse().unwrap_or(0.0), r[4].parse().unwrap_or(0.0))));
            }
        }
    }
    if !kind.category.starts_with("weapon") && name != "jewel" {
        let (_, worn) = measure_items(engine, xml, &[], &kind.slots_csv(), skills, disabled)?;
        let mut keys: Vec<&String> = worn.keys().collect();
        keys.sort();
        if let Some(first) = keys.first() {
            let base = &worn[*first].1;
            if !base.is_empty() && kind.slots != ["Weapon 2"] {
                return Ok((base.clone(), (0.0, 0.0)));
            }
        }
    }
    if let Some(b) = asked.filter(|s| !s.is_empty()) {
        return Ok((b.to_owned(), (0.0, 0.0)));
    }
    let best = known.get("best").and_then(|rows| rows.first()).and_then(|r| r.first()).cloned().ok_or_else(|| format!("PoB has no base item for {name}"))?;
    Ok((best, (0.0, 0.0)))
}

/// Whether items of this kind roll elemental resistances.
pub fn resists(name: &str) -> bool {
    is_armour(name) || matches!(name, "ring" | "amulet" | "belt")
}

/// The slot whose item gives the least resistance.
pub fn least_needed(results: &HashMap<(usize, String), Numbers>, worn: &[String]) -> String {
    let mut slots: Vec<&String> = worn.iter().filter(|s| results.contains_key(&(1, (*s).clone()))).collect();
    slots.sort();
    slots
        .into_iter()
        .min_by(|a, b| {
            let given = |s: &str| {
                let (o, e) = (&results[&(0, s.to_owned())], &results[&(1, s.to_owned())]);
                (o.fire - e.fire).max(0.0) + (o.cold - e.cold).max(0.0) + (o.lightning - e.lightning).max(0.0)
            };
            given(a).total_cmp(&given(b))
        })
        .cloned()
        .unwrap_or_default()
}

pub fn weights(
    engine: &mut dyn Runner,
    xml: &[u8],
    market: &mut Market,
    name: &str,
    base: &str,
    full: &[WeightedMod],
    skills: &[String],
    disabled: &str,
    ehp_weight: f64,
) -> Result<(Vec<WeightedMod>, Needs), CollectError> {
    let common: Vec<String> = common_mods(name).into_iter().map(str::to_owned).collect();
    let (results, worn) = bench(engine, xml, name, base, &common, skills, disabled)?;
    let worn_keys: Vec<String> = worn.keys().cloned().collect();
    let slot = least_needed(&results, &worn_keys);
    let (old, empty) = (&results[&(0, slot.clone())], &results[&(1, slot.clone())]);
    let mut res = (old.fire - empty.fire).max(0.0) + (old.cold - empty.cold).max(0.0) + (old.lightning - empty.lightning).max(0.0);
    let mut low = HashMap::new();
    for (r, o, e) in [("fire", old.fire, empty.fire), ("cold", old.cold, empty.cold), ("lightning", old.lightning, empty.lightning)] {
        if o < CAP && resists(name) {
            low.insert(r.to_owned(), CAP - o + (o - e).max(0.0));
            res += CAP - o;
        }
    }
    let have: HashMap<String, i64> = [("str", old.str_stat), ("dex", old.dex), ("int", old.int_stat)].into_iter().map(|(k, v)| (k.into(), v as i64)).collect();
    let lost: Vec<(&str, &str)> =
        [("str", "Strength", old.str_stat - empty.str_stat), ("dex", "Dexterity", old.dex - empty.dex), ("int", "Intelligence", old.int_stat - empty.int_stat)]
            .into_iter()
            .filter(|&(_, _, d)| d >= 1.0)
            .map(|(k, full_name, _)| (k, full_name))
            .collect();
    let short = (empty.short - old.short) as i64;
    let item_class = by_name(name).map_or("", |k| k.class);
    let mut attribute = None;
    if short > 0 && lost.len() == 1 {
        let stat_name = lost[0].1;
        if let Ok((ids, _)) = market.filters(item_class, &[format!("+20 to {stat_name}")])
            && let Some((id, _)) = ids.into_iter().next()
        {
            attribute = Some((id, short, stat_name.to_owned()));
        }
    }
    let needs = Needs {
        res,
        spirit: (old.spirit.min(0.0) - empty.spirit).max(0.0),
        base: base.to_owned(),
        have,
        move_speed: if name == "boots" { old.move_speed - empty.move_speed } else { 0.0 },
        low,
        attribute,
    };
    let mut found = vec![];
    for (i, m) in common.iter().enumerate() {
        let index = i + 2;
        if let Some(row) = results.get(&(index, slot.clone())) {
            let mut score = gains(row, empty, ehp_weight).2;
            if m.ends_with("Movement Speed") {
                score += 15.0;
            }
            if score > 0.05
                && let Ok((ids, _)) = market.filters(item_class, std::slice::from_ref(m))
                && let Some((id, Some(val))) = ids.into_iter().next()
                && val != 0.0
            {
                found.push((m.clone(), id, score / val, score));
            }
        }
    }
    if common.is_empty() {
        found = full.iter().filter(|w| w.1.starts_with("explicit.")).take(12).cloned().collect();
    }
    found.sort_by(|a, b| b.3.total_cmp(&a.3));
    Ok((found, needs))
}

pub fn full_weights(
    engine: &mut dyn Runner,
    xml: &[u8],
    pob_install: &Path,
    name: &str,
    base: &str,
    skills: &[String],
    disabled: &str,
    ehp_weight: f64,
) -> Result<(Vec<WeightedMod>, f64), CollectError> {
    if !pob_install.join("Data").join("QueryMods.lua").is_file() {
        return Ok((vec![], 0.0));
    }
    let kind = by_name(name).ok_or_else(|| CollectError::Other(format!("unknown kind {name}")))?;
    let mut args = std::collections::BTreeMap::new();
    args.insert("category".into(), kind.mods.to_owned());
    let out = engine.run("mods.lua", xml, &args).map_err(CollectError::Other)?;
    let known: Vec<(String, f64, String)> = out
        .lines()
        .filter_map(|l| {
            let mut p = l.split('\t');
            Some((p.next()?.to_owned(), p.next()?.parse().ok()?, p.next()?.to_owned()))
        })
        .collect();
    let texts: Vec<String> = known.iter().map(|(_, _, t)| t.clone()).collect();
    let (results, worn) = bench(engine, xml, name, base, &texts, skills, disabled)?;
    let mut keys: Vec<&String> = worn.keys().collect();
    keys.sort();
    let Some(slot) = keys.into_iter().find(|s| results.contains_key(&(1, (*s).clone()))) else {
        return Ok((vec![], 0.0));
    };
    let empty = &results[&(1, slot.clone())];
    let mut found = vec![];
    for (i, (stat, val, text)) in known.into_iter().enumerate() {
        if let Some(row) = results.get(&(i + 2, slot.clone())) {
            let score = gains(row, empty, ehp_weight).2 + if text.ends_with("Movement Speed") { 15.0 } else { 0.0 };
            if score > 0.05 && val != 0.0 {
                found.push((text, stat, score / val, score));
            }
        }
    }
    found.sort_by(|a, b| b.3.total_cmp(&a.3));
    let worn_score = gains(&results[&(0, slot.clone())], empty, ehp_weight).2;
    Ok((found, worn_score))
}

/// `(number of runes, PoB text)` with every empty socket holding this rune; `(0, None)` if it has none.
pub fn with_rune(item: &Value, rune: &str) -> (usize, Option<String>) {
    let total = item["sockets"].as_array().map_or(0, Vec::len);
    let filled = item["socketedItems"].as_array().map_or(0, Vec::len);
    let empty = total.saturating_sub(filled);
    if empty == 0 || item["corrupted"].as_bool() == Some(true) {
        return (0, None);
    }
    let Some((_, effect)) = RUNES.iter().find(|&&(n, _)| n == rune) else { return (0, None) };
    let mut lines: Vec<String> = pob_text(item, false).lines().map(str::to_owned).collect();
    let Some(at) = lines.iter().position(|l| l.starts_with("Implicits:")) else { return (0, None) };
    let old_n: usize = lines[at].split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    lines[at] = format!("Implicits: {}", old_n + empty);
    let add: Vec<String> = (0..empty).map(|_| format!("{{enchant}}{{rune}}{effect}")).collect();
    lines.splice(at + 1..at + 1, add);
    (empty, Some(lines.join("\n")))
}

/// `(names of the runes in the worn armour of this kind, their lines in PoB)`.
pub fn worn_runes(xml: &[u8], name: &str) -> (Vec<String>, Vec<String>) {
    if !is_armour(name) {
        return (vec![], vec![]);
    }
    let Some(kind) = by_name(name) else { return (vec![], vec![]) };
    let slot = kind.slots_csv();
    let xml_str = String::from_utf8_lossy(xml);
    let Some(text) = builds::worn(&xml_str).remove(&slot) else { return (vec![], vec![]) };
    let names = text.lines().filter_map(|l| l.strip_prefix("Rune: ").map(str::trim)).filter(|&s| !s.is_empty() && s != "None").map(str::to_owned).collect();
    let effects = text.lines().filter(|l| l.contains("{rune}")).map(|l| l.trim().to_owned()).collect();
    (names, effects)
}

/// PoB text with the runes of the worn item instead of its own; None if they do not fit.
pub fn with_worn(item: &Value, runes: &(Vec<String>, Vec<String>)) -> Option<String> {
    let (names, effects) = runes;
    let sockets = item["sockets"].as_array().map_or(0, Vec::len);
    if names.is_empty() || item["corrupted"].as_bool() == Some(true) || sockets < names.len() {
        return None;
    }
    let raw = pob_text(item, false);
    let own_count = raw.lines().filter(|l| l.contains("{rune}")).count();
    let mut lines: Vec<String> = raw.lines().filter(|l| !l.contains("{rune}")).map(str::to_owned).collect();
    let at = lines.iter().position(|l| l.starts_with("Implicits:"))?;
    let old_n: usize = lines[at].split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    lines[at] = format!("Implicits: {}", old_n.saturating_sub(own_count) + effects.len());
    lines.splice(at + 1..at + 1, effects.iter().cloned());
    Some(lines.join("\n"))
}

/// `(runes to add or "", PoB text)` variants of an item.
pub fn variants(item: &Value, name: &str, runes: &(Vec<String>, Vec<String>)) -> Vec<(String, String)> {
    let mut out = vec![(String::new(), pob_text(item, false))];
    if let Some(text) = with_worn(item, runes) {
        out.push((format!("new copies of the worn runes ({})", runes.0.join(", ")), text));
    }
    if is_armour(name) {
        for &(rune, _) in RUNES {
            let (count, text) = with_rune(item, rune);
            if count > 0
                && let Some(t) = text
            {
                out.push((format!("{count} x {rune}"), t));
            }
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct OfferRow {
    pub price: f64,
    pub score: f64,
    pub index: usize,
    pub slot: String,
    pub dps: Vec<f64>,
    pub ehp: f64,
    pub numbers: Numbers,
    pub broken: Vec<String>,
}

/// Cheapest first, keeping only items clearly better than every cheaper one, in score or in damage alone.
pub fn steps(rows: &[OfferRow]) -> Vec<OfferRow> {
    let mut slots: Vec<String> = rows.iter().map(|r| r.slot.clone()).collect::<HashSet<_>>().into_iter().collect();
    slots.sort_by(|a, b| {
        let best = |s: &str| rows.iter().filter(|r| r.slot == s).map(|r| -r.score).fold(f64::INFINITY, f64::min);
        best(a).total_cmp(&best(b)).then_with(|| a.cmp(b))
    });
    let mut found = vec![];
    let mut taken = HashSet::new();
    for slot in &slots {
        let mut score = -1000.0;
        let mut damage = -1000.0;
        let mut kept: Vec<OfferRow> = vec![];
        let mut for_slot: Vec<&OfferRow> = rows.iter().filter(|r| &r.slot == slot && !taken.contains(&r.index)).collect();
        for_slot.sort_by(|a, b| a.price.total_cmp(&b.price).then_with(|| b.score.total_cmp(&a.score)).then_with(|| a.index.cmp(&b.index)));
        for row in for_slot {
            let mean_dps = if row.dps.is_empty() { 0.0 } else { row.dps.iter().sum::<f64>() / row.dps.len() as f64 };
            if kept.is_empty() || row.score >= score + 2.0 || (mean_dps >= damage + 2.0 && row.score >= score) {
                kept.push(row.clone());
                score = score.max(row.score);
                damage = damage.max(mean_dps);
            }
        }
        let limit = if slots.len() == 1 { 5 } else { 3 };
        if kept.len() > limit {
            kept = kept[kept.len() - limit..].to_vec();
        }
        for r in &kept {
            taken.insert(r.index);
        }
        found.extend(kept);
    }
    found
}

pub fn label(name: &str, options: &SearchOptions) -> String {
    match options.base.as_deref().filter(|s| !s.is_empty()) {
        Some(base) => format!("{name} ({base})"),
        None => name.to_owned(),
    }
}

pub fn saved_file(data: &Path, name: &str, options: &SearchOptions) -> PathBuf {
    let lowered = label(name, options).to_lowercase();
    let slug = NON_ALPHA.replace_all(&lowered, "_");
    data.join(format!("upgrades_{}", slug.trim_matches('_')))
}

pub fn go_on(asked: &[SearchQuery], saved: &Value) -> Vec<SearchQuery> {
    let left: HashSet<&str> = saved["left"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let kept: Vec<SearchQuery> = asked.iter().filter(|(l, _, _)| left.contains(l.as_str())).cloned().collect();
    if kept.is_empty() { asked.to_vec() } else { kept }
}

/// Warning when copies of one item fill the search.
pub fn one_kind(entries: &[&Value]) -> Vec<String> {
    if entries.len() < 10 {
        return vec![];
    }
    let mut counts: HashMap<String, usize> = HashMap::new();
    for e in entries {
        let item = &e["item"];
        let name =
            if item["rarity"] == "Unique" { item["name"].as_str().unwrap_or("") } else { item["baseType"].as_str().or_else(|| item["typeLine"].as_str()).unwrap_or("") };
        *counts.entry(name.to_owned()).or_insert(0) += 1;
    }
    if let Some((most, count)) = counts.into_iter().max_by_key(|(_, c)| *c)
        && count * 2 > entries.len()
    {
        return vec![format!("WARNING: {count} of {} listings are {most}. The search may hide other items: narrow it with base or require.", entries.len())];
    }
    vec![]
}

#[derive(Debug, Clone)]
pub struct RefusedRow {
    pub score: f64,
    pub price: f64,
    pub entry: Value,
    pub slot: String,
    pub reasons: Vec<String>,
}

/// The strongest listings that are not offered, and why.
pub fn left_out(refused: &[RefusedRow], flawed: &[OfferRow], shown: &HashSet<String>, owners: &[(Value, f64, String)], market: &Market) -> Vec<String> {
    let mut others: Vec<RefusedRow> = vec![];
    for r in flawed {
        let entry = &owners[r.index - 1].0;
        if let Some(id) = entry["id"].as_str()
            && !shown.contains(id)
        {
            others.push(RefusedRow { score: r.score, price: r.price, entry: entry.clone(), slot: r.slot.clone(), reasons: r.broken.clone() });
        }
    }
    for r in refused {
        if let Some(id) = r.entry["id"].as_str()
            && !shown.contains(id)
        {
            others.push(r.clone());
        }
    }
    others.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut best: Vec<RefusedRow> = vec![];
    let mut seen = HashSet::new();
    for r in others {
        let id = r.entry["id"].as_str().unwrap_or("").to_owned();
        if seen.insert(id) {
            best.push(r);
        }
    }
    if best.is_empty() {
        return vec![];
    }
    let mut lines = vec!["\nStrongest listings not offered, and why:".into()];
    for r in best.iter().take(3) {
        let item = &r.entry["item"];
        let name = item["name"].as_str().filter(|s| !s.is_empty()).unwrap_or("-");
        let base = item["typeLine"].as_str().unwrap_or("");
        let why = if r.reasons.is_empty() { "another one is better for the price".into() } else { r.reasons.join(", ") };
        lines.push(format!("  score {:+.1} | ~{:.0} ex | {name}, {base} in {} | {why} | {}", r.score, r.price, r.slot, item_link(market, &r.entry)));
    }
    lines
}

pub type PairResult = (f64, f64, Vec<f64>, f64, (usize, usize));
pub type MeasuredBatch = (Vec<(Value, f64, String)>, Vec<String>, usize);
pub type RankSummary = (f64, f64, String, String);

/// `(price, score, damage per skill, EHP %, (index, index))` pairs for two-ring combinations.
pub fn best_pairs(
    engine: &mut dyn Runner,
    xml: &[u8],
    name: &str,
    results: &HashMap<(usize, String), Numbers>,
    owners: &[(Value, f64, String)],
    texts: &[String],
    budgets: &[i64],
    skills: &[String],
    disabled: &str,
    ehp_weight: f64,
) -> Result<Vec<PairResult>, String> {
    let kind = by_name(name).ok_or_else(|| format!("unknown kind {name}"))?;
    let Some(first_slot) = kind.slots.first() else { return Ok(vec![]) };
    let Some(old) = results.get(&(0, (*first_slot).to_owned())) else { return Ok(vec![]) };
    let mut promise: HashMap<usize, f64> = HashMap::new();
    for (&(index, _), new) in results {
        if index == 0 {
            continue;
        }
        let lost = (old.fire - new.fire).max(0.0) + (old.cold - new.cold).max(0.0) + (old.lightning - new.lightning).max(0.0);
        let val = gains(new, old, ehp_weight).2 - 0.2 * lost;
        let entry = promise.entry(index).or_insert(-1e9);
        if val > *entry {
            *entry = val;
        }
    }
    let mut top: Vec<usize> = promise.keys().copied().collect();
    top.sort_by(|a, b| promise[b].total_cmp(&promise[a]).then_with(|| a.cmp(b)));
    top.truncate(PAIRED);
    let mut asked = vec![];
    for (n, &a) in top.iter().enumerate() {
        for &b in &top[n + 1..] {
            if owners[a - 1].0["id"] != owners[b - 1].0["id"] {
                asked.push(format!("{a}-{b}"));
            }
        }
    }
    if asked.is_empty() {
        return Ok(vec![]);
    }
    let temp = TempTextFile::write(texts).map_err(|e| e.to_string())?;
    let slash = temp.slash();
    let slots_csv = kind.slots_csv();
    let pairs_csv = asked.join(",");
    let mut runs: Vec<Vec<Vec<String>>> = vec![];
    for skill in skills {
        let out = engine.run("pairs.lua", xml, &boss(skill, disabled, &[("items", &slash), ("slots", &slots_csv), ("pairs", &pairs_csv)]))?;
        runs.push(out.lines().map(|l| l.split('\t').map(str::to_owned).collect()).collect());
    }
    let count = runs.first().map_or(0, Vec::len);
    let mut rows = vec![];
    for i in 0..count {
        let per_skill: Vec<Vec<String>> = runs.iter().filter_map(|r| r.get(i).cloned()).collect();
        if per_skill.is_empty() || per_skill[0].len() < 2 {
            continue;
        }
        let (Ok(a), Ok(b)) = (per_skill[0][0].parse::<usize>(), per_skill[0][1].parse::<usize>()) else { continue };
        let new = combined(&per_skill, 2);
        let (dps, ehp, score) = gains(&new, old, ehp_weight);
        let min_dps = dps.iter().copied().fold(f64::INFINITY, f64::min);
        if min_dps > -3.0 && ehp > -5.0 && problems(&new, old).is_empty() {
            rows.push((owners[a - 1].1 + owners[b - 1].1, score, dps, ehp, (a, b)));
        }
    }
    let mut found: Vec<PairResult> = vec![];
    for &budget in budgets {
        let best = rows.iter().filter(|r| r.0 <= budget as f64).max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some(b) = best
            && found.last().is_none_or(|prev| b.1 >= prev.1 + 2.0)
        {
            found.push(b.clone());
        }
    }
    Ok(found)
}

pub fn wanted_kind(
    engine: &mut dyn Runner,
    xml: &[u8],
    name: &str,
    options: &SearchOptions,
    first_skill: &str,
    disabled: &str,
) -> Result<(String, SearchOptions), String> {
    let (kind, opts) = if let Some(b) = options.base.as_deref().filter(|s| !s.is_empty()) {
        let (k, resolved_base) = resolve(engine, xml, first_skill, disabled, b)?;
        let base_str = resolved_base.unwrap_or_else(|| b.to_owned());
        if !name.is_empty() && name != k && resolve(engine, xml, first_skill, disabled, name)?.0 != k {
            return Err(format!("{base_str} is a {k}, not a {name}"));
        }
        let mut o = options.clone();
        o.base = Some(base_str);
        (k, o)
    } else {
        if name.is_empty() {
            return Err("give a slot or a base".into());
        }
        let (k, resolved_base) = if by_name(name).is_some() { (name.to_owned(), None) } else { resolve(engine, xml, first_skill, disabled, name)? };
        let mut o = options.clone();
        if let Some(rb) = resolved_base {
            o.base = Some(rb);
        }
        (k, o)
    };
    if (opts.min_es.is_some() || opts.min_ev.is_some()) && !is_armour(&kind) {
        return Err("energy shield and evasion can only be asked for on armour".into());
    }
    Ok((kind, opts))
}

pub fn to_measure(xml: &[u8], name: &str, listings: &Map<String, Value>, market: &mut Market) -> Result<MeasuredBatch, String> {
    let mut owners = vec![];
    let mut texts = vec![];
    let mut checked = 0usize;
    let mine = worn_runes(xml, name);
    for entry in listings.values() {
        let price = &entry["listing"]["price"];
        let Some(amount) = price["amount"].as_f64() else { continue };
        let curr = price["currency"].as_str().unwrap_or("");
        let Some(rate) = market.rate(curr).map_err(|e| e.to_string())?.filter(|&r| r != 0.0) else { continue };
        checked += 1;
        for (runes, text) in variants(&entry["item"], name, &mine) {
            owners.push((entry.clone(), amount * rate, runes));
            texts.push(text);
        }
    }
    Ok((owners, texts, checked))
}

/// `(good, flawed, refused)`.
pub fn judge(
    name: &str,
    results: &HashMap<(usize, String), Numbers>,
    owners: &[(Value, f64, String)],
    ehp_weight: f64,
) -> (Vec<OfferRow>, Vec<OfferRow>, Vec<RefusedRow>) {
    let mut offers: HashMap<(String, String), ((bool, f64), OfferRow)> = HashMap::new();
    let mut refused: HashMap<String, RefusedRow> = HashMap::new();
    for (&(index, ref slot), new) in results {
        if index == 0 {
            continue;
        }
        let old = &results[&(0, slot.clone())];
        let (entry, price, runes) = &owners[index - 1];
        let id = entry["id"].as_str().unwrap_or("").to_owned();
        let (dps, ehp, score) = gains(new, old, ehp_weight);
        let low: Vec<(&str, f64)> = [("fire", new.fire), ("cold", new.cold), ("lightning", new.lightning)]
            .into_iter()
            .filter(|&(r, _)| match r {
                "fire" => old.fire < CAP,
                "cold" => old.cold < CAP,
                _ => old.lightning < CAP,
            })
            .collect();
        let fixes = !low.is_empty() && low.iter().all(|&(_, v)| v >= CAP);
        let min_dps = dps.iter().copied().fold(f64::INFINITY, f64::min);
        if fixes || crate::measure::upgrade(score, min_dps, ehp) {
            let mut broken = problems(new, old);
            for (r, v) in &low {
                if *v < CAP && resists(name) {
                    broken.push(format!("{r} res still {:.0}", v));
                }
            }
            broken.extend(drawbacks(&entry["item"]));
            let order = (broken.is_empty(), score - if runes.is_empty() { 0.0 } else { 0.5 });
            let key = (id, slot.clone());
            let better = match offers.get(&key) {
                None => true,
                Some((prev, _)) => (order.0, order.1) > (prev.0, prev.1),
            };
            if better {
                offers.insert(key, (order, OfferRow { price: *price, score, index, slot: slot.clone(), dps, ehp, numbers: new.clone(), broken }));
            }
        } else {
            let mut why = vec![];
            if score < 2.0 {
                why.push(format!("score only {score:+.1}"));
            }
            if min_dps <= -3.0 {
                why.push(format!("damage {min_dps:+.1}%"));
            }
            if ehp <= -5.0 {
                why.push(format!("EHP {ehp:+.1}%"));
            }
            why.extend(problems(new, old));
            let better = refused.get(&id).is_none_or(|prev| score > prev.score);
            if better {
                refused.insert(id, RefusedRow { score, price: *price, entry: entry.clone(), slot: slot.clone(), reasons: why });
            }
        }
    }
    let mut good = vec![];
    let mut flawed = vec![];
    for (_, row) in offers.into_values() {
        if row.broken.is_empty() {
            good.push(row);
        } else {
            flawed.push(row);
        }
    }
    (good, flawed, refused.into_values().collect())
}

pub fn offer_words(market: &Market, row: &OfferRow, owner: &(Value, f64, String), old: &Numbers, worn: &str, skills: &[String]) -> Vec<String> {
    let (entry, _, runes) = owner;
    let item = &entry["item"];
    let listing = &entry["listing"];
    let amount = listing["price"]["amount"].as_f64().unwrap_or(0.0);
    let currency = listing["price"]["currency"].as_str().unwrap_or("");
    let name = item["name"].as_str().filter(|s| !s.is_empty()).unwrap_or("-");
    let base = item["typeLine"].as_str().unwrap_or("");
    let mut lines = vec![format!("\n== {amount} {currency} (~{:.0} ex): {name}, {base} | {}, instead of {worn}", row.price, row.slot)];
    let new = &row.numbers;
    let dps_str: Vec<String> = skills.iter().zip(&row.dps).map(|(s, d)| format!("{s} {d:+.1}%")).collect();
    let mv = if (new.move_speed - old.move_speed).abs() >= 1.0 { format!(", move speed {:+.0}%", new.move_speed - old.move_speed) } else { String::new() };
    let ch = if new.charmslots != old.charmslots { format!(", charm slots {} -> {}", old.charmslots, new.charmslots) } else { String::new() };
    let brk = if !row.broken.is_empty() { format!(" | BREAKS: {}", row.broken.join(", ")) } else { String::new() };
    lines.push(format!(
        "  {}, EHP {:+.1}% | res {:.0}/{:.0}/{:.0} chaos {:.0} ({:+.0}), life {:+.0}{mv}{ch}{brk}",
        dps_str.join(", "),
        row.ehp,
        new.fire,
        new.cold,
        new.lightning,
        new.chaos,
        new.chaos - old.chaos,
        new.life - old.life
    ));
    if let Some(eq) = new.equip.filter(|&e| e > 0)
        && new.short == 0.0
    {
        lines.push(format!(
            "  {eq} attribute points short while putting it on, if its own attributes do not count then (players report this): fix_requirements finds a way"
        ));
    }
    for text in cautions(new, old) {
        lines.push(format!("  CAREFUL: {text}"));
    }
    if !runes.is_empty() {
        lines.push(format!("  counted with {runes} in its sockets (not in the price; runes already there are destroyed)"));
    }
    for field in ["enchantMods", "runeMods", "implicitMods", "fracturedMods", "explicitMods", "craftedMods", "desecratedMods"] {
        let prefix = if field == "explicitMods" { String::new() } else { format!("({}) ", &field[..field.len() - 4]) };
        for m in mods(item, field) {
            lines.push(format!("    {prefix}{m}"));
        }
    }
    let sockets = item["sockets"].as_array().map_or(0, Vec::len);
    let corr = if item["corrupted"].as_bool() == Some(true) { ", corrupted" } else { "" };
    let seller = listing["account"]["name"].as_str().unwrap_or("");
    lines.push(format!("    sockets {sockets}{corr} | seller {seller}"));
    lines.push(format!("    {}", item_link(market, entry)));
    lines
}

pub fn offer_row_json(market: &Market, row: &OfferRow, owner: &(Value, f64, String), worn: &str) -> Value {
    let (entry, _, runes) = owner;
    let item = &entry["item"];
    let cost = &entry["listing"]["price"];
    let base = item["typeLine"].as_str().unwrap_or("");
    let name = item["name"].as_str().filter(|s| !s.is_empty()).unwrap_or(base);
    let mut mod_list = vec![];
    for f in ["implicitMods", "fracturedMods", "explicitMods", "desecratedMods"] {
        mod_list.extend(mods(item, f));
    }
    json!({
        "slot": row.slot,
        "old": worn,
        "name": name,
        "base": base,
        "price": format!("{} {}", cost["amount"], cost["currency"].as_str().unwrap_or("")),
        "ex": row.price,
        "dps": row.dps,
        "ehp": row.ehp,
        "runes": runes,
        "broken": row.broken.join(", "),
        "link": item_link(market, entry),
        "mods": mod_list,
    })
}

/// The searches of one slot: what failed and what is left for the next time.
struct Asking<'a> {
    saved: &'a Value,
    failed: Vec<String>,
    left: Vec<String>,
}

impl Asking<'_> {
    fn go(&mut self, market: &mut Market, queries: &[SearchQuery], most: usize, lines: &mut Vec<String>) -> Map<String, Value> {
        let say = |said: &str| lines.extend(Some(said.trim()).filter(|said| !said.is_empty()).map(str::to_owned));
        search(market, &go_on(queries, self.saved), say, Some(&mut self.failed), most, Some(&mut self.left))
    }
}

/// Says which modifiers are worth most and what a replacement must not lose.
fn worth_most(weighted: &[WeightedMod], needs: Option<&Needs>) -> Vec<String> {
    if weighted.is_empty() {
        return vec![];
    }
    let shown: Vec<String> = weighted.iter().map(|(m, _, _, s)| format!("{m} = {s:.1}")).collect();
    let mut lines = vec![format!("Worth most here (score for a usual roll): {}", shown.join(", "))];
    if let Some(n) = needs {
        let attr = n.attribute.as_ref().map_or(String::new(), |(_, amt, s)| format!(", {amt} {s}"));
        lines.push(format!("A replacement has to bring: {:.0}% elemental resistance, {:.0} spirit{attr}", n.res, n.spirit));
    }
    lines
}

/// The uniques to look for. For a jewel the plain modifiers join the weights of the whole search.
fn special_items(
    engine: &mut dyn Runner,
    xml: &[u8],
    name: &str,
    level: u32,
    market: &mut Market,
    settings: &Settings,
    options: &SearchOptions,
    weighted: &[WeightedMod],
    full: &mut Vec<WeightedMod>,
) -> Result<Vec<uniques::UniqueRow>, CollectError> {
    let mut special = if options.is_empty() {
        uniques::shortlist(engine, xml, name, level, &settings.skills, &settings.disabled_skills, settings.ehp_weight).map_err(CollectError::Other)?
    } else {
        vec![]
    };
    if name == "jewel" {
        special =
            uniques::with_megalomaniac(special, engine, xml, &settings.skills, &settings.disabled_skills, settings.ehp_weight, |s| market.has_stat(s).unwrap_or(false))
                .map_err(CollectError::Other)?;
        let seen: HashSet<String> = full.iter().map(|f| f.1.clone()).collect();
        for w in weighted {
            if !seen.contains(&w.1) {
                full.push(w.clone());
            }
        }
        full.sort_by(|a, b| b.3.total_cmp(&a.3));
    }
    Ok(special)
}

/// The searches by total value, which need a login: one for each budget.
fn by_total_value(name: &str, budgets: &[i64], query: impl Fn(i64) -> Value, own: &[SearchQuery]) -> Vec<SearchQuery> {
    let max_budget = *budgets.last().unwrap_or(&0);
    let mut step_budgets: Vec<i64> = vec![budgets[0], max_budget];
    step_budgets.extend(budgets.iter().skip(2).copied());
    step_budgets.sort();
    step_budgets.dedup();
    let mut asked: Vec<SearchQuery> = step_budgets.into_iter().map(|b| (format!("highest total value up to {b} ex"), query(b), json!({"statgroup.0": "desc"}))).collect();
    if is_attack(name) {
        let mut a = asked.last().cloned().into_iter().collect::<Vec<_>>();
        a.extend(own.iter().filter(|q| q.2 == json!({"dps": "desc"})).cloned());
        asked = rare_only(a);
    } else if name == "jewel" {
        asked.extend(own.iter().filter(|q| q.2 == json!({"price": "asc"})).cloned());
    }
    asked
}

pub fn collect(
    engine: &mut dyn Runner,
    xml: &[u8],
    name: &str,
    budgets: &[i64],
    level: u32,
    replay: bool,
    fresh: bool,
    market: &mut Market,
    settings: &Settings,
    lines: &mut Vec<String>,
    options: &SearchOptions,
) -> Result<(Map<String, Value>, Option<String>), CollectError> {
    let raw = saved_file(&market.site.data, name, options);
    let saved = store::load(&raw).unwrap_or_else(|_| json!({}));
    let now = market.site.clock.now();
    let age = (now - saved["time"].as_f64().unwrap_or(0.0)) / 60.0;
    let same = saved["level"].as_u64() == Some(u64::from(level))
        && saved["budgets"] == json!(budgets)
        && saved["league"].as_str() == Some(market.league.as_str())
        && saved["options"] == options.to_json();
    let saved_listings = saved["listings"].as_object().cloned().unwrap_or_default();
    if replay && saved_listings.is_empty() {
        return Err(CollectError::Other(format!("no saved listings for {name}")));
    }
    if replay || (same && age < REUSE_MINUTES && !fresh) {
        let ago = if saved["time"].as_f64().unwrap_or(0.0) > 0.0 { format!(" from {:.0} min ago", age) } else { String::new() };
        lines.push(format!("Saved listings{ago}, no new search"));
        return Ok((saved_listings, saved["weighted"].as_str().map(str::to_owned)));
    }
    let has_left = saved["left"].as_array().is_some_and(|a| !a.is_empty());
    let going_on = same && has_left && !fresh && now - saved["began"].as_f64().unwrap_or(0.0) < REUSE_MINUTES * 60.0;
    let saved = if going_on { saved } else { json!({}) };
    let (base, in_hand) = measuring_base(engine, xml, name, &settings.skills, &settings.disabled_skills, options.base.as_deref()).map_err(CollectError::Other)?;
    let (mut full, worn) = full_weights(engine, xml, &market.pob, name, &base, &settings.skills, &settings.disabled_skills, settings.ehp_weight)?;
    let attack = is_attack(name);
    let (weighted, needs) = if attack {
        (vec![], None)
    } else {
        let (w, n) = weights(engine, xml, market, name, &base, &full, &settings.skills, &settings.disabled_skills, settings.ehp_weight)?;
        (w, Some(n))
    };
    lines.extend(worth_most(&weighted, needs.as_ref()));
    let special = special_items(engine, xml, name, level, market, settings, options, &weighted, &mut full)?;
    let special = uniques::worth_it(&special);
    if options.is_empty() {
        lines.extend(uniques::report(&special, settings.skills.first().map(String::as_str).unwrap_or("")));
    }
    let max_budget = *budgets.last().unwrap_or(&0);
    let link =
        (!full.is_empty()).then(|| query_link_sorted(market, &weighted_query(name, &full, worn, needs.as_ref(), level, max_budget), &json!({"statgroup.0": "desc"})));
    let own = if attack {
        rare_only(weapon_queries(name, &full, in_hand, level, budgets, |s| market.has_stat(s).unwrap_or(false)))
    } else {
        queries(name, &weighted, needs.as_ref().unwrap(), level, budgets).map_err(CollectError::Other)?
    };
    let known = if options.is_empty() {
        uniques::queries(|cls, ms| market.filters(cls, ms).map_err(|e| e.to_string()), &special, level, max_budget).map_err(CollectError::Other)?
    } else {
        vec![]
    };
    let item_class = by_name(name).map_or("", |k| k.class);
    let before = saved["listings"].as_object().cloned().unwrap_or_default();
    let mut asking = Asking { saved: &saved, failed: vec![], left: vec![] };
    let mut listings = Map::new();
    if market.site.login.is_some() && !full.is_empty() {
        let asked = by_total_value(name, budgets, |b| weighted_query(name, &full, worn, needs.as_ref(), level, b), &own);
        let mut restricted = restrict(&asked, options, |cls, ms| market.filters(cls, ms).map_err(|e| e.to_string()), item_class, false).map_err(CollectError::Other)?;
        restricted.extend(known.iter().cloned());
        listings = asking.go(market, &restricted, 20, lines);
        if listings.is_empty() && asking.left.is_empty() && before.is_empty() {
            lines.push("Nothing found with the login, searching without it".into());
            market.site.login = None;
            asking.failed.clear();
        }
    }
    if listings.is_empty() && !(market.site.login.is_some() && (!asking.left.is_empty() || !before.is_empty())) {
        let mut asked = own;
        if !attack {
            asked.extend(overlooked(name, &full, &weighted, needs.as_ref(), level, max_budget));
        }
        let mut restricted = restrict(&asked, options, |cls, ms| market.filters(cls, ms).map_err(|e| e.to_string()), item_class, true).map_err(CollectError::Other)?;
        restricted.extend(known);
        listings = asking.go(market, &restricted, 10, lines);
    }
    let Asking { failed, left, .. } = asking;
    let vals: Vec<Value> = listings.values().cloned().collect();
    let _ = worth::note(market, item_class, &vals, None, None);
    let mut merged = before;
    for (k, v) in listings {
        merged.insert(k, v);
    }
    if !left.is_empty() {
        lines.push(format!(
            "NOT FINISHED: {} searches are left ({}). What was found so far is ranked here; call again with the same arguments, without fresh, and it goes on from there.",
            left.len(),
            left.join(", ")
        ));
    }
    let began = saved["began"].as_f64().filter(|&v| v > 0.0).unwrap_or(now);
    let _ = store::save(
        &raw,
        &json!({
            "time": if failed.is_empty() { now } else { 0.0 },
            "began": began,
            "left": left,
            "level": level,
            "budgets": budgets,
            "league": market.league,
            "options": options.to_json(),
            "weighted": link,
            "listings": merged,
        }),
    );
    if merged.is_empty() {
        lines.push(format!("no listings{}", if left.is_empty() { "" } else { " yet" }));
        return Err(CollectError::Other(lines.join("\n")));
    }
    Ok((merged, link))
}

pub fn unranked(market: &mut Market, name: &str, budgets: &[i64], level: u32, options: &SearchOptions, why: &str) -> Result<String, String> {
    let mut lines = vec![format!("NOT RANKED: {why}. These are plain listings; to rank them give a build that uses one (build=).")];
    let mut failed = vec![];
    let item_class = by_name(name).map_or("", |k| k.class);
    let asked = restrict(&plain_queries(name, level, budgets), options, |cls, ms| market.filters(cls, ms).map_err(|e| e.to_string()), item_class, false)?;
    let listings = search(
        market,
        &asked,
        |s| {
            if !s.trim().is_empty() {
                lines.push(s.trim().to_owned());
            }
        },
        Some(&mut failed),
        10,
        None,
    );
    if listings.is_empty() {
        lines.push("no listings".into());
        return Err(lines.join("\n"));
    }
    let _ = store::save(saved_file(&market.site.data, name, options), &json!({"time": 0, "listings": listings}));
    for entry in listings.values() {
        if !entry["listing"]["price"].is_null() {
            lines.push(summary(entry));
            lines.push(format!("      {}", item_link(market, entry)));
        }
    }
    Ok(lines.join("\n"))
}

/// The comparison of finish.rs, for the kinds of items that can be improved after buying. Rings: in the slot that gains more.
fn final_form(
    engine: &mut dyn Runner,
    xml: &[u8],
    market: &mut Market,
    name: &str,
    results: &HashMap<(usize, String), Numbers>,
    owners: &[(Value, f64, String)],
    budget: f64,
    settings: &Settings,
) -> Vec<String> {
    if ["jewel", "quiver", "belt"].contains(&name) || owners.is_empty() {
        return vec![];
    }
    let gain = |slot: &str| {
        let old = &results[&(0, slot.to_owned())];
        results.iter().filter(|((n, place), _)| *n > 0 && place == slot).map(|(_, new)| gains(new, old, settings.ehp_weight).2).fold(f64::NEG_INFINITY, f64::max)
    };
    let mut slots: Vec<&String> = results.keys().filter(|(n, _)| *n == 0).map(|(_, slot)| slot).collect();
    slots.sort();
    let Some(slot) = slots.into_iter().rev().max_by(|a, b| gain(a).total_cmp(&gain(b))) else { return vec![] };
    let found = market.ninja().map_err(|e| e.to_string()).and_then(|known| {
        let known: HashMap<String, f64> = known.iter().map(|(name, &price)| (name.clone(), price)).collect();
        let wanted = if name == "amulet" { finish::notables(engine, xml, &known, settings)? } else { HashMap::new() };
        finish::report(engine, xml, market, slot, results, owners, &known, budget, &wanted, settings)
    });
    // the list above is still good without it
    found.unwrap_or_else(|error| vec![format!("\nThe final form of the items could not be compared: {error}")])
}

pub fn rank(
    engine: &mut dyn Runner,
    xml: &[u8],
    name: &str,
    budgets: Option<&[i64]>,
    level: Option<u32>,
    replay: bool,
    fresh: bool,
    market: &mut Market,
    settings: &Settings,
    options: &SearchOptions,
) -> Result<(String, Vec<RankSummary>), String> {
    let first_skill = settings.skills.first().map(String::as_str).unwrap_or("");
    let (name, options) = wanted_kind(engine, xml, name, options, first_skill, &settings.disabled_skills)?;
    let mut budgets: Vec<i64> = budgets.map(|b| b.to_vec()).unwrap_or_else(|| settings.budgets.iter().map(|&b| b as i64).collect());
    budgets.sort();
    let level = level.unwrap_or_else(|| build_level(xml));
    if is_flask(&name) {
        let raw = saved_file(&market.site.data, &name, &options);
        return Ok((flasks::report(engine, xml, market, &name, &budgets, level, &options, &raw, replay)?, vec![]));
    }
    let mut lines = vec![];
    let (listings, weighted) = match collect(engine, xml, &name, &budgets, level, replay, fresh, market, settings, &mut lines, &options) {
        Ok(v) => v,
        Err(CollectError::Unusable(why)) => return Ok((unranked(market, &name, &budgets, level, &options, &why)?, vec![])),
        Err(CollectError::Other(e)) => return Err(e),
    };
    let (owners, texts, checked) = to_measure(xml, &name, &listings, market)?;
    let slots_csv = by_name(&name).map_or(String::new(), |k| k.slots_csv());
    let (results, worn) = measure_items(engine, xml, &texts, &slots_csv, &settings.skills, &settings.disabled_skills)?;
    let (good, flawed, refused) = judge(&name, &results, &owners, settings.ehp_weight);
    let id_of = |row: &OfferRow| owners[row.index - 1].0["id"].as_str().unwrap_or("").to_owned();
    let whole: HashSet<String> = good.iter().map(id_of).collect();
    let flawed_only: HashSet<String> = flawed.iter().map(id_of).filter(|id| !whole.contains(id)).collect();
    let mut worn_pairs: Vec<(&String, &(String, String))> = worn.iter().collect();
    worn_pairs.sort_by_key(|(k, _)| *k);
    lines.push(format!("Worn: {}", worn_pairs.iter().map(|(s, w)| format!("{s}: {}", w.0)).collect::<Vec<_>>().join("; ")));
    lines.push(format!("{checked} listings checked for level {level}, {} upgrades, {} more that break something", whole.len(), flawed_only.len()));
    if options.base.as_deref().is_none_or(str::is_empty) {
        let refs: Vec<&Value> = listings.values().collect();
        lines.extend(one_kind(&refs));
    }
    let mut chosen = steps(&good);
    let best: Vec<(f64, f64, String, String)> = chosen
        .iter()
        .map(|r| {
            let item_name = owners[r.index - 1].0["item"]["name"].as_str().filter(|s| !s.is_empty()).unwrap_or("-").to_owned();
            (r.price, r.score, r.slot.clone(), item_name)
        })
        .collect();
    if chosen.is_empty() && !flawed.is_empty() {
        lines.push("Nothing keeps resistances, attributes, spirit, speed and charms. Closest, only with other changes:".into());
        let f_steps = steps(&flawed);
        chosen = f_steps.into_iter().rev().take(2).collect::<Vec<_>>().into_iter().rev().collect();
    }
    for row in &chosen {
        lines.extend(offer_words(market, row, &owners[row.index - 1], &results[&(0, row.slot.clone())], &worn[&row.slot].0, &settings.skills));
    }
    if name == "ring" {
        let pairs = best_pairs(engine, xml, &name, &results, &owners, &texts, &budgets, &settings.skills, &settings.disabled_skills, settings.ehp_weight)?;
        let slots = by_name(&name).map_or(&[][..], |k| k.slots);
        for (price, score, dps, ehp, (a, b)) in pairs {
            let single = best.iter().filter(|r| r.0 <= price).map(|r| r.1).fold(0.0_f64, f64::max);
            if score < single + 2.0 {
                continue;
            }
            let dps_str: Vec<String> = settings.skills.iter().zip(&dps).map(|(s, d)| format!("{s} {d:+.1}%")).collect();
            lines.push(format!("\n== two together (~{price:.0} ex): {}, EHP {ehp:+.1}%", dps_str.join(", ")));
            for (&slot, idx) in slots.iter().zip([a, b]) {
                let (entry, cost, _) = &owners[idx - 1];
                let item = &entry["item"];
                let nm = item["name"].as_str().filter(|s| !s.is_empty()).unwrap_or("-");
                let base = item["typeLine"].as_str().unwrap_or("");
                let mut ms = vec![];
                for f in ["implicitMods", "fracturedMods", "explicitMods", "craftedMods", "desecratedMods"] {
                    ms.extend(mods(item, f));
                }
                lines.push(format!("  {slot}: ~{cost:.0} ex | {nm}, {base} | {}", ms.join("; ")));
                lines.push(format!("    {}", item_link(market, entry)));
            }
        }
    }
    lines.extend(final_form(engine, xml, market, &name, &results, &owners, budgets.last().map_or(0.0, |&b| b as f64), settings));
    let shown_ids: HashSet<String> = chosen.iter().map(id_of).collect();
    lines.extend(left_out(&refused, &flawed, &shown_ids, &owners, market));
    let off = if settings.disabled_skills.is_empty() { "nothing" } else { &settings.disabled_skills };
    lines.push(format!("\nPoB numbers against a Pinnacle boss with {off} off; use them to compare, not as real damage."));
    let rows_json: Vec<Value> = chosen.iter().map(|row| offer_row_json(market, row, &owners[row.index - 1], &worn[&row.slot].0)).collect();
    let page = report::update(&market.site.data, &label(&name, &options), &settings.build, &rows_json, &settings.skills, weighted.as_deref())?;
    lines.push(format!("Page with short links: {}", page.display()));
    Ok((lines.join("\n"), best))
}
