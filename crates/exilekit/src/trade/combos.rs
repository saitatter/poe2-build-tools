// SPDX-License-Identifier: AGPL-3.0-only
//! Modifier combinations that buyers look for, and what people ask for them now.
use super::{Error, Market, Result, category, link, mods, price_item::suggestion};
use crate::{
    items::Item,
    store::{self, Put},
    util::general,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::LazyLock,
};

const LISTED: &str = include_str!("combos.json");
const HOURS: f64 = 24.0;
const KEPT: f64 = 24.0 * 7.0;
const LEAST: usize = 3;
const ONE_ROLL: f64 = 45.0;
const SHOWN: [&str; 6] = ["pdps", "edps", "dps", "es", "ev", "ar"];
const TOTALS: [(&str, &str); 1] = [("resistance", "pseudo.pseudo_total_elemental_resistance")];
const ELEMENTS: [(&str, f64); 4] =
    [("#% to fire resistance", 1.0), ("#% to cold resistance", 1.0), ("#% to lightning resistance", 1.0), ("#% to all elemental resistances", 3.0)];
const FIELDS: [&str; 4] = ["fracturedMods", "explicitMods", "desecratedMods", "craftedMods"];

macro_rules! pat {
    ($name:ident, $re:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($re).unwrap());
    };
}
pat!(NUMBER, r"\d+(?:\.\d+)?");
pat!(RANGE, r"\d to \d");
pat!(TAGS, r"\s*\((?:rune|implicit|enchant|crafted|desecrated|fractured|augmented)\)");
pat!(ROLL_RANGE, r"(\d)\(-?[\d.]+--?[\d.]+\)");
pat!(FIXED_LINE, r"\((?:rune|implicit|enchant)\)$");
pat!(DEFENCE_MOD, r"^#% increased (?:armour|evasion|energy shield|evasion rating|, |and | )+$");
pat!(AFFIX_HEADER, r"(?m)^\{.*(?:Prefix|Suffix) Modifier");

pub fn is_shown(name: &str) -> bool {
    SHOWN.contains(&name)
}

pub fn is_total(name: &str) -> bool {
    TOTALS.iter().any(|(k, _)| *k == name)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Combo {
    pub kind: String,
    pub name: String,
    pub needs: Vec<(String, f64)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PriceEntry {
    pub time: f64,
    pub price: Option<f64>,
    #[serde(default)]
    pub listings: usize,
    #[serde(default)]
    pub search: Option<String>,
}

pub fn key_of(text: &str) -> String {
    NUMBER.replace_all(text, "#").replace("+#", "#").trim().to_lowercase()
}

pub fn number(text: &str) -> f64 {
    let found: Vec<f64> = NUMBER.find_iter(text).take(2).filter_map(|m| m.as_str().parse().ok()).collect();
    if RANGE.is_match(text) && found.len() >= 2 {
        (found[0] + found[1]) / 2.0
    } else if !found.is_empty() {
        found[0]
    } else {
        1.0
    }
}

fn find_stat<'a>(text: &'a str, label: &str) -> Option<&'a str> {
    let prefix = format!("{label}: ");
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix(&prefix) {
            let trimmed = rest.trim_start_matches('+');
            let end = trimmed.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',' | '-'))).unwrap_or(trimmed.len());
            if end > 0 {
                return Some(&trimmed[..end]);
            }
        }
    }
    None
}

pub fn base_values(text: &str) -> HashMap<String, f64> {
    let mut values = HashMap::new();
    let lines: Vec<String> = text.lines().filter(|l| !l.starts_with('{')).map(str::to_owned).collect();
    let inside = features_of(&lines);
    let share = find_stat(text, "Quality").and_then(|s| s.parse::<f64>().ok()).map_or(1.0, |q| 1.0 + q / 100.0);
    values.insert("quality".into(), share.max(1.2));
    if let (Some(damage), Some(speed)) = (find_stat(text, "Physical Damage"), find_stat(text, "Attacks per Second"))
        && let Some((low, high)) = damage.split_once('-')
        && let (Ok(low), Ok(high), Ok(_)) = (low.parse::<f64>(), high.parse::<f64>(), speed.parse::<f64>())
    {
        let inc = inside.get("#% increased physical damage").copied().unwrap_or(0.0);
        let flat = inside.get("adds # to # physical damage").copied().unwrap_or(0.0);
        values.insert("phys".into(), ((low + high) / 2.0 / share / (1.0 + inc / 100.0) - flat).max(0.0));
    }
    if let Some(speed) = find_stat(text, "Attacks per Second").and_then(|s| s.parse::<f64>().ok()) {
        let ias = inside.get("#% increased attack speed").copied().unwrap_or(0.0);
        values.insert("speed".into(), speed / (1.0 + ias / 100.0));
    }
    for (name, label) in [("es", "Energy Shield"), ("ev", "Evasion Rating"), ("ar", "Armour")] {
        if let Some(shown) = find_stat(text, label).and_then(|s| s.replace(',', "").parse::<f64>().ok()) {
            let (flat, more) = defence(&inside, name);
            values.insert(name.into(), (shown / share / (1.0 + more / 100.0) - flat).max(0.0));
        }
    }
    values
}

pub fn defence(have: &HashMap<String, f64>, name: &str) -> (f64, f64) {
    let (word, flat_key) = match name {
        "es" => ("energy shield", "# to maximum energy shield"),
        "ev" => ("evasion", "# to evasion rating"),
        _ => ("armour", "# to armour"),
    };
    let flat = have.get(flat_key).copied().unwrap_or(0.0);
    let needle = format!(" {word}");
    let more: f64 = have.iter().filter(|(k, _)| k.starts_with("#% increased ") && k.contains(&needle) && DEFENCE_MOD.is_match(k)).map(|(_, v)| *v).sum();
    (flat, more)
}

pub fn read_line(line: &str) -> Option<(String, f64)> {
    let stripped = TAGS.replace_all(line, "");
    let stripped = ROLL_RANGE.replace_all(&stripped, "$1");
    let text = stripped.split(" \u{2014} ").next().unwrap_or("").trim();
    NUMBER.is_match(text).then(|| (key_of(text), number(text)))
}

pub fn features_of(lines: &[String]) -> HashMap<String, f64> {
    let mut have = HashMap::new();
    for line in lines {
        if let Some((key, amount)) = read_line(line) {
            *have.entry(key).or_insert(0.0) += amount;
        }
    }
    have
}

pub fn features(lines: &[String], base: &HashMap<String, f64>, fixed: &[String]) -> HashMap<String, f64> {
    let mut all = lines.to_vec();
    all.extend(fixed.iter().cloned());
    let mut result = features_of(lines);
    let every = features_of(&all);
    let res: f64 = ELEMENTS.iter().map(|(k, mult)| every.get(*k).copied().unwrap_or(0.0) * mult).sum();
    result.insert("resistance".into(), res);
    if let Some(&base_speed) = base.get("speed") {
        let speed = base_speed * (1.0 + every.get("#% increased attack speed").copied().unwrap_or(0.0) / 100.0);
        let q = base.get("quality").copied().unwrap_or(1.2);
        let pdps = (base.get("phys").copied().unwrap_or(0.0) + every.get("adds # to # physical damage").copied().unwrap_or(0.0))
            * (1.0 + every.get("#% increased physical damage").copied().unwrap_or(0.0) / 100.0)
            * q
            * speed;
        let edps = speed * ["fire", "cold", "lightning"].iter().map(|e| every.get(&format!("adds # to # {e} damage")).copied().unwrap_or(0.0)).sum::<f64>();
        result.insert("pdps".into(), pdps);
        result.insert("edps".into(), edps);
        result.insert("dps".into(), pdps + edps);
    }
    for name in ["es", "ev", "ar"] {
        if let Some(&base_def) = base.get(name) {
            let (flat, more) = defence(&every, name);
            let q = base.get("quality").copied().unwrap_or(1.2);
            result.insert(name.into(), (base_def + flat) * (1.0 + more / 100.0) * q);
        }
    }
    result
}

pub fn share(combo: &Combo, have: &HashMap<String, f64>) -> Vec<f64> {
    combo
        .needs
        .iter()
        .map(|(k, least)| {
            let lookup = if is_total(k) || is_shown(k) { k.clone() } else { key_of(&k.replace('#', "1")) };
            (have.get(&lookup).copied().unwrap_or(0.0) / *least).clamp(0.0, 1.0)
        })
        .collect()
}

pub fn fits(combo: &Combo, have: &HashMap<String, f64>) -> bool {
    share(combo, have).into_iter().fold(f64::INFINITY, f64::min) >= 1.0
}

pub fn have_of(item: &Item) -> HashMap<String, f64> {
    let mut fixed: Vec<String> = item.text.lines().map(str::trim).filter(|l| FIXED_LINE.is_match(l)).map(str::to_owned).collect();
    let mut header = "";
    for line in item.text.lines() {
        if line.starts_with('{') {
            header = line;
        } else if line.starts_with("---") {
            header = "";
        } else if header.contains("Implicit") {
            fixed.push(line.to_owned());
        }
    }
    features(&item.mods, &base_values(&item.text), &fixed)
}

pub fn words(combo: &Combo) -> String {
    combo
        .needs
        .iter()
        .map(|(k, v)| {
            let g = general(*v, 6);
            if k == "resistance" {
                format!("{g}+ total elemental resistance")
            } else if is_shown(k) {
                format!("{g}+ {k}")
            } else {
                k.replace('#', &g)
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn show(divine: Option<f64>, value: f64) -> String {
    let mut out = format!("~{value:.0} ex");
    if let Some(div) = divine.filter(|&d| d > 0.0 && value >= d) {
        out.push_str(&format!(" ({:.1} div)", value / div));
    }
    out
}

pub fn ask(kind: &str, stats: Vec<Value>, shown: &Map<String, Value>, price: Option<(f64, f64, &str)>) -> Result<Value> {
    let Some(cat) = category(kind) else { return Err(Error::Wrong(format!("unknown class {kind}"))) };
    let mut trade_filters = json!({"collapse": {"option": "true"}});
    if let Some((min, max, currency)) = price {
        trade_filters["price"] = json!({"min": min, "max": max, "option": currency});
        trade_filters["indexed"] = json!({"option": "3days"});
    }
    let mut filters = json!({
        "type_filters": {"filters": {"category": {"option": cat}, "rarity": {"option": "nonunique"}}},
        "misc_filters": {"filters": {"corrupted": {"option": "false"}}},
        "trade_filters": {"filters": trade_filters},
    });
    if !shown.is_empty() {
        filters["equipment_filters"] = json!({"filters": shown});
    }
    Ok(json!({"status": {"option": "securable"}, "stats": [{"type": "and", "filters": stats}], "filters": filters}))
}

pub type Needs = Vec<(String, f64)>;
pub type LearnedEntry = (String, Needs);

pub struct Book {
    data: PathBuf,
    pub league: String,
    pub combos: HashMap<String, Vec<Combo>>,
    pub prices: HashMap<String, PriceEntry>,
    pub learned: HashMap<String, Vec<LearnedEntry>>,
}

impl Book {
    pub fn load(data: &Path, league: &str) -> store::Result<Self> {
        let listed: Map<String, Value> = serde_json::from_str(LISTED).expect("combos.json is valid");
        let mut combos: HashMap<String, Vec<Combo>> = HashMap::new();
        for (kind, rows) in listed {
            let mut list = vec![];
            for row in rows.as_array().into_iter().flatten() {
                let name = row[0].as_str().unwrap_or("").to_owned();
                let needs = row[1].as_object().into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), v.as_f64()?))).collect();
                list.push(Combo { kind: kind.clone(), name, needs });
            }
            combos.insert(kind, list);
        }
        let prices_prefix = format!("{league}|prices|");
        let mut prices = HashMap::new();
        for (k, v) in store::entries(data.join("combos"), &prices_prefix)? {
            if let Ok(entry) = serde_json::from_value::<PriceEntry>(v) {
                prices.insert(k[prices_prefix.len()..].to_owned(), entry);
            }
        }
        let learned_prefix = format!("{league}|learned|");
        let mut learned: HashMap<String, Vec<LearnedEntry>> = HashMap::new();
        for (k, v) in store::entries(data.join("combos"), &learned_prefix)? {
            let kind = k[learned_prefix.len()..].to_owned();
            let mut rows = vec![];
            for row in v.as_array().into_iter().flatten() {
                let name = row[0].as_str().unwrap_or("").to_owned();
                let needs: Vec<(String, f64)> =
                    row[1].as_array().into_iter().flatten().filter_map(|pair| Some((pair[0].as_str()?.to_owned(), pair[1].as_f64()?))).collect();
                rows.push((name, needs));
            }
            let entry_list = combos.entry(kind.clone()).or_default();
            let known: HashSet<Vec<String>> = entry_list
                .iter()
                .map(|c| {
                    let mut ks: Vec<String> = c.needs.iter().map(|(k, _)| k.clone()).collect();
                    ks.sort();
                    ks
                })
                .collect();
            for (name, needs) in &rows {
                let mut ks: Vec<String> = needs.iter().map(|(k, _)| k.clone()).collect();
                ks.sort();
                if !known.contains(&ks) {
                    entry_list.push(Combo { kind: kind.clone(), name: name.clone(), needs: needs.clone() });
                }
            }
            learned.insert(kind, rows);
        }
        Ok(Book { data: data.into(), league: league.into(), combos, prices, learned })
    }

    pub fn id(combo: &Combo) -> String {
        let pairs: Vec<Value> = combo.needs.iter().map(|(k, v)| json!([k, v])).collect();
        format!("{}|{}", combo.kind, Value::Array(pairs))
    }

    pub fn set_price(&mut self, combo: &Combo, now: f64, price: Option<f64>, listings: usize, search: Option<String>) -> store::Result<()> {
        let key = Self::id(combo);
        let entry = PriceEntry { time: now, price, listings, search };
        store::put(self.data.join("combos"), &Map::from_iter([(format!("{}|prices|{key}", self.league), json!(entry))]), Put::default())?;
        self.prices.insert(key, entry);
        Ok(())
    }

    pub fn entry(&self, combo: &Combo, now: f64) -> Option<&PriceEntry> {
        self.prices.get(&Self::id(combo)).filter(|e| now - e.time < KEPT * 3600.0)
    }

    pub fn price(&self, combo: &Combo, now: f64) -> Option<f64> {
        self.entry(combo, now)?.price
    }

    pub fn stale(&self, combo: &Combo, now: f64) -> bool {
        self.entry(combo, now).is_none_or(|e| now - e.time > HOURS * 3600.0)
    }

    pub fn query(&self, market: &mut Market, combo: &Combo) -> Result<Value> {
        let (mut stats, mut shown) = (vec![], Map::new());
        for (name, least) in &combo.needs {
            if is_shown(name) {
                shown.insert(name.clone(), json!({"min": least}));
            } else if let Some((_, id)) = TOTALS.iter().find(|(k, _)| k == name) {
                stats.push(json!({"id": id, "value": {"min": least}}));
            } else {
                let sample = name.replace('#', &general(*least, 6));
                let (found, _) = market.filters(&combo.kind, &[sample])?;
                let Some((id, _)) = found.first() else { return Err(Error::Site(format!("the trade site has no filter for: {name}"))) };
                stats.push(json!({"id": id, "value": {"min": least}}));
            }
        }
        ask(&combo.kind, stats, &shown, None)
    }

    pub fn refresh(&mut self, market: &mut Market, combos: &[Combo], most: usize) -> Option<String> {
        let now = market.site.clock.now();
        let asked: Vec<Combo> = combos.iter().filter(|c| self.stale(c, now)).take(most).cloned().collect();
        for combo in asked {
            let query = match self.query(market, &combo) {
                Ok(q) => q,
                Err(_) => return Some(format!("prices stopped at: {}", combo.name)),
            };
            let result = match market.search(&query) {
                Ok(r) => r,
                Err(_) => return Some(format!("prices stopped at: {}", combo.name)),
            };
            let search_id = result["id"].as_str().map(str::to_owned);
            let listed = match market.listings(&result, None) {
                Ok(l) => l,
                Err(_) => return Some(format!("prices stopped at: {}", combo.name)),
            };
            let mut values: Vec<f64> = listed.iter().map(|l| l.worth).collect();
            values.sort_by(f64::total_cmp);
            let price = if values.len() >= LEAST { suggestion(&values) } else { None };
            let _ = self.set_price(&combo, market.site.clock.now(), price, values.len(), search_id);
        }
        None
    }
}

/// [(name, price, [(need text, share 0..1)])]
pub type Closest = Vec<(String, f64, Vec<(String, f64)>)>;

pub fn closest(book: &Book, item: &Item, worth: Option<f64>, most: usize, now: f64) -> Closest {
    let have = have_of(item);
    let floor = worth.unwrap_or(0.0) + 1.0;
    let mut rows: Vec<(Vec<f64>, f64, &Combo)> = book
        .combos
        .get(&item.class)
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let p = book.price(c, now)?;
            (p > floor).then(|| (share(c, &have), p, c))
        })
        .collect();
    rows.sort_by(|a, b| {
        let avg = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
        avg(&b.0).total_cmp(&avg(&a.0)).then(b.1.total_cmp(&a.1))
    });
    rows.into_iter()
        .take(most)
        .map(|(parts, price, c)| {
            let needs = c
                .needs
                .iter()
                .zip(parts)
                .map(|(need, part)| {
                    let single = Combo { kind: c.kind.clone(), name: c.name.clone(), needs: vec![need.clone()] };
                    (words(&single), (part * 100.0).round() / 100.0)
                })
                .collect();
            (c.name.clone(), price, needs)
        })
        .collect()
}

pub fn chance(book: &Book, item: &Item, worth: Option<f64>, least: f64, divine: Option<f64>, now: f64) -> Option<(String, bool)> {
    if item.corrupted || item.unidentified || !["Rare", "Magic"].contains(&item.rarity.as_str()) {
        return None;
    }
    let list = book.combos.get(&item.class)?;
    let have = have_of(item);
    let headed = AFFIX_HEADER.find_iter(&item.text).count();
    let affixes = if headed > 0 { headed } else { item.mods.len() };
    let room = affixes < if item.class == "Jewels" { 4 } else { 6 };
    let floor = least.max(2.0 * worth.unwrap_or(0.0));
    let mut rows: Vec<(f64, &Combo)> = list.iter().filter_map(|c| book.price(c, now).filter(|&p| p >= floor).map(|p| (p, c))).collect();
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (price, combo) in &rows {
        if fits(combo, &have) {
            return Some((format!("has {}, listed from {}: check with price_item", combo.name, show(divine, *price)), true));
        }
    }
    if room {
        let short_floor = least.max(4.0 * worth.unwrap_or(0.0));
        for (price, combo) in &rows {
            let mut parts = share(combo, &have);
            parts.sort_by(f64::total_cmp);
            let res = have.get("resistance").copied().unwrap_or(0.0);
            let far = combo.needs.iter().any(|(k, req)| k == "resistance" && req - res > ONE_ROLL);
            if parts.len() > 1 && parts[1] >= 1.0 && !far && *price >= short_floor {
                return Some((format!("one modifier short of {} ({}) with a free place: try sell_plan", combo.name, show(divine, *price)), false));
            }
        }
    }
    None
}

pub fn promise(book: &Book, item: &Item, now: f64) -> f64 {
    if item.corrupted || item.unidentified || !["Rare", "Magic"].contains(&item.rarity.as_str()) {
        return 0.0;
    }
    let Some(list) = book.combos.get(&item.class) else { return 0.0 };
    let have = have_of(item);
    let mut best = 0.0_f64;
    for combo in list {
        let price = book.price(combo, now).unwrap_or(0.0);
        let mut parts = share(combo, &have);
        parts.sort_by(f64::total_cmp);
        let val = if fits(combo, &have) {
            price
        } else if parts.len() > 1 && parts[1] >= 1.0 {
            price / 10.0
        } else {
            0.0
        };
        best = best.max(val);
    }
    best
}

pub fn pairs(cheap: &[HashMap<String, f64>], dear: &[HashMap<String, f64>], most: usize) -> Vec<(Vec<(String, f64)>, usize)> {
    let count = |items: &[HashMap<String, f64>]| -> HashMap<(String, String), usize> {
        let mut counts = HashMap::new();
        for have in items {
            let mut keys: Vec<&String> = have.keys().collect();
            keys.sort();
            for i in 0..keys.len() {
                for j in (i + 1)..keys.len() {
                    *counts.entry((keys[i].clone(), keys[j].clone())).or_insert(0) += 1;
                }
            }
        }
        counts
    };
    let (low, high) = (count(cheap), count(dear));
    let mut found: Vec<(f64, Needs, usize)> = vec![];
    for (pair, seen) in high {
        let low_count = low.get(&pair).copied().unwrap_or(0);
        let lift = (seen as f64 / dear.len().max(1) as f64) / ((low_count + 1) as f64 / (cheap.len() + 1) as f64);
        if seen >= 4 && lift >= 3.0 {
            let both: Vec<&HashMap<String, f64>> = dear.iter().filter(|h| h.contains_key(&pair.0) && h.contains_key(&pair.1)).collect();
            let needs: Vec<(String, f64)> = [&pair.0, &pair.1]
                .into_iter()
                .map(|name| {
                    let mut vals: Vec<f64> = both.iter().map(|h| h[name]).collect();
                    vals.sort_by(f64::total_cmp);
                    (name.clone(), (vals[seen / 4] * 10.0).round() / 10.0)
                })
                .collect();
            found.push((seen as f64 * lift, needs, seen));
        }
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    found.into_iter().take(most).map(|(_, needs, seen)| (needs, seen)).collect()
}

pub fn learn(book: &mut Book, market: &mut Market, kind: &str) -> Result<Vec<Combo>> {
    let mut samples = vec![];
    for band in [(1.0, 3.0, "exalted"), (3.0, 15.0, "divine")] {
        let query = ask(kind, vec![], &Map::new(), Some(band))?;
        let result = market.search(&query)?;
        let listed = market.listings(&result, None)?;
        let mut rows = vec![];
        for l in listed {
            let item = &l.entry["item"];
            let (mut have, mut names) = (HashMap::<String, f64>::new(), HashMap::<String, String>::new());
            let mut all_lines = vec![];
            for field in FIELDS {
                for part in mods(item, field) {
                    for line in part.lines() {
                        all_lines.push(line.to_owned());
                        let k = key_of(line);
                        if NUMBER.is_match(line) && !ELEMENTS.iter().any(|(e, _)| *e == k) {
                            let display = NUMBER.replace_all(line, "#").into_owned();
                            let name = names.entry(k).or_insert(display).clone();
                            *have.entry(name).or_insert(0.0) += number(line);
                        }
                    }
                }
            }
            let implicits = mods(item, "implicitMods");
            let total = features(&all_lines, &HashMap::new(), &implicits).get("resistance").copied().unwrap_or(0.0);
            if total >= 40.0 {
                have.insert("resistance".into(), total);
            }
            rows.push(have);
        }
        samples.push(rows);
    }
    let known: HashSet<Vec<String>> = book
        .combos
        .get(kind)
        .into_iter()
        .flatten()
        .map(|c| {
            let mut ks: Vec<String> = c.needs.iter().map(|(k, _)| k.clone()).collect();
            ks.sort();
            ks
        })
        .collect();
    let mut new = vec![];
    for (needs, _) in pairs(&samples[0], &samples[1], 5) {
        let name = format!(
            "market: {}",
            needs.iter().map(|(n, v)| if n == "resistance" { "resistances".into() } else { n.replace('#', &general(*v, 6)) }).collect::<Vec<_>>().join(" + ")
        );
        let combo = Combo { kind: kind.into(), name, needs: needs.clone() };
        if book.query(market, &combo).is_err() {
            continue;
        }
        let mut ks: Vec<String> = needs.iter().map(|(k, _)| k.clone()).collect();
        ks.sort();
        if !known.contains(&ks) {
            new.push(combo);
        }
    }
    if !new.is_empty() {
        let mut combined: Vec<(String, Vec<(String, f64)>)> = new.iter().map(|c| (c.name.clone(), c.needs.clone())).collect();
        combined.extend(book.learned.get(kind).cloned().unwrap_or_default());
        combined.truncate(15);
        store::put(book.data.join("combos"), &Map::from_iter([(format!("{}|learned|{kind}", book.league), json!(combined))]), Put::default())?;
        book.learned.insert(kind.into(), combined);
        book.combos.entry(kind.into()).or_default().extend(new.clone());
    }
    Ok(new)
}

pub fn report(book: &Book, market: &mut Market, kind: &str) -> String {
    let now = market.site.clock.now();
    let divine = market.divine().ok().flatten();
    let mut rows = book.combos.get(kind).cloned().unwrap_or_default();
    rows.sort_by(|a, b| book.price(b, now).unwrap_or(0.0).total_cmp(&book.price(a, now).unwrap_or(0.0)));
    let mut lines = vec![format!("{kind}: what people ask for these combinations (cheapest listings that agree, not corrupted)")];
    for combo in rows {
        let entry = book.entry(&combo, now);
        let price = book.price(&combo, now);
        let cost = match price {
            Some(p) => show(divine, p),
            None if entry.is_some() => format!("fewer than {LEAST} listings"),
            None => "not asked yet".into(),
        };
        let age = entry.map_or(String::new(), |e| format!(", {:.0} h ago", (now - e.time) / 3600.0));
        lines.push(format!("  {cost:<20} {}: {}{age}", combo.name, words(&combo)));
        if let (Some(e), Some(p)) = (entry, price)
            && let Some(search) = &e.search
            && p >= 50.0
        {
            lines.push(format!("  {:<20} {}", "", link(market, search)));
        }
    }
    lines.push("Asking prices, not sales. An item with more good modifiers can be worth more than its best combination.".into());
    lines.join("\n")
}
