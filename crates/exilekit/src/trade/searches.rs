// SPDX-License-Identifier: AGPL-3.0-only
//! The searches sent to the trade site for one kind of item, from what its modifiers are worth.
use super::kinds::{by_name, is_armour, is_attack};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

pub const MAX_MODS: usize = 5;
/// The site gives a query 200 points when logged in: 54 for a weighted group, 4 per modifier, about 14 for the
/// other filters used here (numbers from PoB's TradeQueryGenerator). Without a login even 3 modifiers are too many.
pub const WEIGHTED_MODS: usize = 33;
pub const RES: &str = "pseudo.pseudo_total_elemental_resistance";
pub const SPIRIT: &str = "explicit.stat_3981240776";
pub const MOVE: &str = "explicit.stat_2250533757";

static ELEM_RES: LazyLock<Regex> = LazyLock::new(|| Regex::new("(Fire|Cold|Lightning) Resistance").unwrap());
static LEAD_NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\S*\d\S*( to \d+)? (to )?").unwrap());
static LEAD_TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\S*\d\S* ").unwrap());
static WEP_SKIP: LazyLock<Regex> = LazyLock::new(|| Regex::new("Damage|Attack Speed|Critical|Accuracy|Leech").unwrap());

/// `(modifier text, trade stat id, score per point, score of a usual roll)`
pub type WeightedMod = (String, String, f64, f64);
/// `(label, query, sort)`
pub type SearchQuery = (String, Value, Value);

#[derive(Debug, Clone, Default)]
pub struct Needs {
    pub res: f64,
    pub spirit: f64,
    pub base: String,
    pub have: HashMap<String, i64>,
    pub move_speed: f64,
    pub low: HashMap<String, f64>,
    pub attribute: Option<(String, i64, String)>,
}

#[derive(Debug, Clone, Default)]
pub struct SearchOptions {
    pub base: Option<String>,
    pub require: Vec<String>,
    pub min_es: Option<i64>,
    pub min_ev: Option<i64>,
}

impl SearchOptions {
    pub fn is_empty(&self) -> bool {
        self.base.as_deref().is_none_or(str::is_empty) && self.require.is_empty() && self.min_es.is_none() && self.min_ev.is_none()
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        if let Some(b) = self.base.as_deref().filter(|s| !s.is_empty()) {
            m.insert("base".into(), json!(b));
        }
        if !self.require.is_empty() {
            m.insert("require".into(), json!(self.require));
        }
        if let Some(v) = self.min_es {
            m.insert("min_es".into(), json!(v));
        }
        if let Some(v) = self.min_ev {
            m.insert("min_ev".into(), json!(v));
        }
        Value::Object(m)
    }
}

/// Filters for what a replacement must bring so that nothing worn now stops working.
pub fn required(name: &str, needs: &Needs) -> Vec<Value> {
    let rune_help = if is_armour(name) { 18 } else { 0 };
    let mut must = vec![];
    let res = needs.res as i64 - rune_help;
    if res >= 1 {
        must.push(json!({"id": RES, "value": {"min": res}}));
    }
    let mut low_keys: Vec<&String> = needs.low.keys().collect();
    low_keys.sort();
    for r in low_keys {
        let value = needs.low[r] as i64 - rune_help;
        if value >= 1 {
            must.push(json!({"id": format!("pseudo.pseudo_total_{r}_resistance"), "value": {"min": value}}));
        }
    }
    if needs.spirit != 0.0 && name == "body" {
        must.push(json!({"id": SPIRIT, "value": {"min": needs.spirit as i64}}));
    }
    if let Some((ref id, least, _)) = needs.attribute {
        must.push(json!({"id": id, "value": {"min": least}}));
    }
    if needs.move_speed >= 1.0 {
        must.push(json!({"id": MOVE, "value": {"min": needs.move_speed as i64}}));
    }
    must
}

/// One search for the highest total value, the way PoB's own trade search does it.
pub fn weighted_query(name: &str, full: &[WeightedMod], worn: f64, needs: Option<&Needs>, level: u32, budget: i64) -> Value {
    let must = needs.map(|n| required(name, n)).unwrap_or_default();
    let take = WEIGHTED_MODS.saturating_sub(must.len());
    let chosen: Vec<Value> = full.iter().take(take).map(|w| json!({"id": w.1, "value": {"weight": (w.2 * 10000.0).round() / 10000.0}})).collect();
    let category = by_name(name).map_or("", |k| k.category);
    let min_val = ((worn.max(0.0) / 2.0) * 100.0).round() / 100.0;
    json!({
        "status": {"option": "securable"},
        "stats": [
            {"type": "weight", "value": {"min": min_val}, "filters": chosen},
            {"type": "and", "filters": must},
        ],
        "filters": {
            "type_filters": {"filters": {"category": {"option": category}}},
            "req_filters": {"filters": {"lvl": {"max": level}}},
            "trade_filters": {"filters": {"price": {"max": budget}}},
        }
    })
}

/// A search for the strongest modifier missing from the common ones, if it can compete with the best common one.
pub fn overlooked(name: &str, full: &[WeightedMod], weighted: &[WeightedMod], needs: Option<&Needs>, level: u32, budget: i64) -> Vec<SearchQuery> {
    let common: HashSet<&str> = weighted.iter().map(|w| w.1.as_str()).collect();
    let Some(new) = full.iter().find(|w| !common.contains(w.1.as_str()) && !w.1.contains('|')) else { return vec![] };
    let Some(top) = weighted.first() else { return vec![] };
    if new.3 < top.3 * 0.7 {
        return vec![];
    }
    let mut query = weighted_query(name, full, 0.0, needs, level, budget);
    let mut must = query["stats"][1]["filters"].as_array().cloned().unwrap_or_default();
    must.push(json!({"id": new.1}));
    query["stats"] = json!([{"type": "and", "filters": must}]);
    vec![(format!("best {}", new.0), query, json!({format!("stat.{}", new.1): "desc"}))]
}

/// Searches in shapes the site accepts without a login.
pub fn queries(name: &str, weighted: &[WeightedMod], needs: &Needs, level: u32, budgets: &[i64]) -> Result<Vec<SearchQuery>, String> {
    if name == "jewel" {
        return jewel_queries(weighted, level, budgets);
    }
    let must = required(name, needs);
    let filtered: Vec<&WeightedMod> = weighted.iter().filter(|w| w.1 != MOVE && !ELEM_RES.is_match(&w.0)).collect();
    let mut useful: Vec<&WeightedMod> = filtered.iter().take(MAX_MODS).copied().collect();
    useful.extend(filtered.iter().skip(MAX_MODS).copied().filter(|w| w.0.ends_with("to maximum Life")));
    if useful.is_empty() {
        return Err("PoB sees no value in any known modifier for this slot".into());
    }
    let wanted = |share: f64| -> Vec<Value> { useful.iter().map(|w| json!({"id": w.1, "value": {"min": ((share * w.3 / w.2) as i64).max(1)}})).collect() };
    let mut limits = Map::new();
    limits.insert("lvl".into(), json!({"max": level}));
    if is_armour(name) {
        for (a, &v) in &needs.have {
            limits.insert(a.clone(), json!({"max": v}));
        }
    }
    let category = by_name(name).map_or("", |k| k.category);
    let make_query = |share: f64, price: i64, sort: Option<usize>| -> Value {
        let mut and_filters = must.clone();
        let w = wanted(share);
        if let Some(idx) = sort {
            and_filters.push(w[idx].clone());
        }
        let mut q = json!({
            "status": {"option": "securable"},
            "filters": {
                "type_filters": {"filters": {"category": {"option": category}}},
                "req_filters": {"filters": limits},
                "trade_filters": {"filters": {"price": {"max": price}}},
            },
            "stats": [
                {"type": "and", "filters": and_filters},
                {"type": "count", "value": {"min": useful.len().min(3)}, "filters": w},
            ],
        });
        if needs.spirit != 0.0 && name == "amulet" {
            q["type"] = json!(needs.base);
        }
        q
    };
    let best = |place: usize, budget: i64| -> SearchQuery {
        let label = LEAD_NUM.replace(&useful[place].0, "").replace("Adds 2 to 40 ", "");
        (format!("best {label} up to {budget} ex"), make_query(0.6, budget, Some(place)), json!({format!("stat.{}", useful[place].1): "desc"}))
    };
    let mut found: Vec<SearchQuery> = budgets.iter().map(|&b| best(0, b)).collect();
    if useful.len() > 1 {
        found.push(best(1, *budgets.last().unwrap_or(&0)));
    }
    found.push(("cheapest with 3 good modifiers".into(), make_query(0.5, *budgets.last().unwrap_or(&0), None), json!({"price": "asc"})));
    Ok(found)
}

/// The usual price limits below the highest one, the highest, and steps between them where the gap is wide.
pub fn price_steps(usual: &[i64], highest: f64) -> Vec<i64> {
    let mut steps: Vec<i64> = usual.iter().copied().filter(|&b| (b as f64) < highest).collect();
    if let Some(&last) = steps.last() {
        let gap = highest / last as f64;
        let parts = (gap.ln() / 4.0_f64.ln()).ceil().max(1.0) as usize;
        for n in 1..parts {
            steps.push((last as f64 * gap.powf(n as f64 / parts as f64)).round() as i64);
        }
    }
    steps.push(highest as i64);
    steps
}

/// Attack weapons: the site knows their own damage, so that is asked for, measured against the weapon worn now.
pub fn weapon_queries(name: &str, full: &[WeightedMod], worn: (f64, f64), level: u32, budgets: &[i64], mut exists: impl FnMut(&str) -> bool) -> Vec<SearchQuery> {
    let (dps, physical) = worn;
    let category = by_name(name).map_or("", |k| k.category);
    let max_budget = *budgets.last().unwrap_or(&0);
    let mut make_query = |equipment: Option<&[(&str, f64)]>, stat: Option<&WeightedMod>, price: Option<i64>| -> Value {
        let mut stats = vec![json!({"type": "and", "filters": []})];
        if let Some(s) = stat {
            let suffix = s.1.strip_prefix("explicit").unwrap_or(&s.1);
            let min_val = ((s.3 / s.2 / 2.0) as i64).max(1);
            let mut choices = vec![];
            for source in ["explicit", "fractured", "desecrated"] {
                let id = format!("{source}{suffix}");
                if exists(&id) {
                    choices.push(json!({"id": id, "value": {"min": min_val}}));
                }
            }
            stats.push(json!({"type": "count", "value": {"min": 1}, "filters": choices}));
        }
        let mut filters = json!({
            "type_filters": {"filters": {"category": {"option": category}}},
            "req_filters": {"filters": {"lvl": {"max": level}}},
            "trade_filters": {"filters": {"price": {"max": price.unwrap_or(max_budget)}}},
        });
        if let Some(eq) = equipment {
            let mut eq_map = Map::new();
            for &(k, v) in eq {
                eq_map.insert(k.into(), json!({"min": v as i64}));
            }
            filters["equipment_filters"] = json!({"filters": eq_map});
        }
        json!({"status": {"option": "securable"}, "filters": filters, "stats": stats})
    };
    let cheap = json!({"price": "asc"});
    let by_dps = json!({"dps": "desc"});
    let extra: Vec<&WeightedMod> = full.iter().filter(|w| w.1.starts_with("explicit.") && !WEP_SKIP.is_match(&w.0)).take(2).collect();
    let mut found = vec![];
    if dps != 0.0 {
        for share in [1.0, 1.25] {
            found.push((format!("dps {}+", (dps * share) as i64), make_query(Some(&[("dps", dps * share)]), None, None), cheap.clone()));
        }
    }
    for w in extra {
        let label = if dps != 0.0 { format!("{}, dps {}+", w.0, (dps * 0.8) as i64) } else { w.0.clone() };
        let eq = (dps != 0.0).then_some([("dps", dps * 0.8)]);
        let sort = if dps != 0.0 { cheap.clone() } else { by_dps.clone() };
        found.push((label, make_query(eq.as_ref().map(|a| a.as_slice()), Some(w), None), sort));
    }
    if physical > dps * 0.3 {
        found.push((format!("physical dps {}+", (dps * 0.8) as i64), make_query(Some(&[("pdps", dps * 0.8)]), None, None), cheap.clone()));
    }
    for &b in budgets {
        found.push((format!("best dps up to {b} ex"), make_query(None, None, Some(b)), by_dps.clone()));
    }
    found
}

/// For what the build cannot use, so nothing says which modifiers are good: the strongest weapons, or the cheapest items.
pub fn plain_queries(name: &str, level: u32, budgets: &[i64]) -> Vec<SearchQuery> {
    if is_attack(name) {
        return rare_only(weapon_queries(name, &[], (0.0, 0.0), level, budgets, |s| s.starts_with("explicit.")));
    }
    let mut query = weighted_query(name, &[], 0.0, None, level, *budgets.last().unwrap_or(&0));
    query["stats"] = json!([{"type": "and", "filters": []}]);
    vec![("cheapest".into(), query, json!({"price": "asc"}))]
}

/// Jewels have few modifiers and narrow rolls: ask for three useful ones of any size and let PoB rank them.
pub fn jewel_queries(weighted: &[WeightedMod], level: u32, budgets: &[i64]) -> Result<Vec<SearchQuery>, String> {
    let mut useful: Vec<&WeightedMod> = weighted.iter().filter(|w| w.3 >= 0.8).collect();
    if useful.is_empty() {
        useful = weighted.iter().collect();
    }
    if useful.is_empty() {
        return Err("PoB sees no value in any known modifier for this slot".into());
    }
    let category = by_name("jewel").map_or("jewel", |k| k.category);
    let make_query = |price: i64, first: &[&str]| -> Value {
        json!({
            "status": {"option": "securable"},
            "stats": [
                {"type": "and", "filters": first.iter().map(|&id| json!({"id": id})).collect::<Vec<_>>()},
                {"type": "count", "value": {"min": useful.len().min(3)}, "filters": useful.iter().map(|w| json!({"id": w.1})).collect::<Vec<_>>()},
            ],
            "filters": {
                "type_filters": {"filters": {"category": {"option": category}}},
                "req_filters": {"filters": {"lvl": {"max": level}}},
                "trade_filters": {"filters": {"price": {"max": price}}},
            }
        })
    };
    let top = useful[0];
    let mut found: Vec<SearchQuery> = budgets.iter().map(|&b| (format!("3 good modifiers up to {b} ex"), make_query(b, &[]), json!({"price": "desc"}))).collect();
    let label = LEAD_TOKEN.replace(&top.0, "");
    for &b in budgets.iter().take(2) {
        found.push((format!("best {label} up to {b} ex"), make_query(b, &[&top.1]), json!({format!("stat.{}", top.1): "desc"})));
    }
    found.push(("cheapest with 3 good modifiers".into(), make_query(*budgets.last().unwrap_or(&0), &[]), json!({"price": "asc"})));
    Ok(found)
}

/// Narrow the searches to what the user asked for: a base, modifiers, energy shield or evasion on the item.
/// `wide` adds searches for just that, without other good modifiers.
pub fn restrict(
    found: &[SearchQuery],
    options: &SearchOptions,
    mut filter_fn: impl FnMut(&str, &[String]) -> Result<(Vec<(String, Option<f64>)>, Vec<String>), String>,
    item_class: &str,
    wide: bool,
) -> Result<Vec<SearchQuery>, String> {
    if options.is_empty() {
        return Ok(found.to_vec());
    }
    let mut required = vec![];
    for m in &options.require {
        let (ids, _) = filter_fn(item_class, std::slice::from_ref(m))?;
        let Some((id, val)) = ids.into_iter().next() else {
            return Err(format!("the trade site has no modifier like: {m}"));
        };
        required.push(match val {
            Some(v) => json!({"id": id, "value": {"min": v}}),
            None => json!({"id": id, "value": {}}),
        });
    }
    let mut armour = Map::new();
    if let Some(es) = options.min_es {
        armour.insert("es".into(), json!({"min": es}));
    }
    if let Some(ev) = options.min_ev {
        armour.insert("ev".into(), json!({"min": ev}));
    }
    let has_base = options.base.as_deref().is_some_and(|s| !s.is_empty());
    let narrow = |query: &Value| -> Value {
        let mut q = query.clone();
        if let Some(groups) = q["stats"].as_array_mut() {
            if let Some(and_group) = groups.iter_mut().find(|g| g["type"] == "and")
                && let Some(filters) = and_group["filters"].as_array_mut()
            {
                filters.extend(required.iter().cloned());
            }
            let and_len = groups.get(1).and_then(|g| g["filters"].as_array()).map_or(0, Vec::len);
            let keep = WEIGHTED_MODS.saturating_sub(and_len + armour.len() + usize::from(has_base));
            for group in groups.iter_mut() {
                if group["type"] == "weight"
                    && let Some(filters) = group["filters"].as_array_mut()
                {
                    filters.truncate(keep);
                }
            }
        }
        if let Some(base) = options.base.as_deref().filter(|s| !s.is_empty()) {
            q["type"] = json!(base);
            if let Some(limits) = q["filters"]["req_filters"]["filters"].as_object_mut() {
                for a in ["str", "dex", "int"] {
                    limits.remove(a);
                }
            }
        }
        if !armour.is_empty() {
            let eq = q["filters"].as_object_mut().unwrap().entry("equipment_filters").or_insert_with(|| json!({"filters": {}}));
            if let Some(map) = eq["filters"].as_object_mut() {
                for (k, v) in &armour {
                    map.insert(k.clone(), v.clone());
                }
            }
        }
        q
    };
    let narrowed: Vec<SearchQuery> = found.iter().map(|(label, q, sort)| (label.clone(), narrow(q), sort.clone())).collect();
    if !wide || narrowed.is_empty() {
        return Ok(narrowed);
    }
    let mut plain = narrowed.last().unwrap().1.clone();
    if let Some(stats) = plain["stats"].as_array_mut() {
        stats.truncate(1);
    }
    let max_price = narrowed.iter().filter_map(|(_, q, _)| q["filters"]["trade_filters"]["filters"]["price"]["max"].as_i64()).max().unwrap_or(0);
    plain["filters"]["trade_filters"] = json!({"filters": {"price": {"max": max_price}}});
    let mut alone = vec![("cheapest with what you asked for".into(), plain.clone(), json!({"price": "asc"}))];
    for (key, label) in [("es", "energy shield"), ("ev", "evasion")] {
        if armour.contains_key(key) {
            alone.push((format!("most {label}"), plain.clone(), json!({key: "desc"})));
        }
    }
    if armour.is_empty() {
        alone.extend(narrowed);
    }
    Ok(alone)
}

/// Without uniques: many copies of the same one otherwise fill the first results of a search by bow DPS.
pub fn rare_only(mut asked: Vec<SearchQuery>) -> Vec<SearchQuery> {
    for (_, query, _) in &mut asked {
        let tf = query["filters"].as_object_mut().unwrap().entry("type_filters").or_insert_with(|| json!({"filters": {}}));
        tf["filters"]["rarity"] = json!({"option": "nonunique"});
    }
    asked
}
