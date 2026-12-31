// SPDX-License-Identifier: AGPL-3.0-only
//! One item: its price now, a search with the modifiers chosen by hand, and the page of that search on the trade site.
use crate::{
    items::{Item, bare, parse},
    store,
    trade::{Market, Price, Result, base_query, history::History, query_link, rolls, searched, unused, worth as learned},
    triage,
};
use serde_json::{Value, json};
use std::path::Path;

pub const SHARE: f64 = 0.8;

/// [(modifier, value asked for or None, ticked)]: what can be searched for. Weak rolls start unticked.
pub fn choices(market: &mut Market, item: &Item) -> Result<Vec<(String, Option<f64>, bool)>> {
    let best = rolls::best_rolls(&item.class, &market.pob);
    let low = rolls::weak(item, &best);
    let mut found = vec![];
    for modifier in &item.mods {
        let (stats, _) = market.filters(&item.class, std::slice::from_ref(modifier))?;
        if let Some((_, val)) = stats.first() {
            let asked = val.map(|v| ((if v > 0.0 { v * SHARE } else { v }) * 100.0).round() / 100.0);
            found.push((modifier.clone(), asked, !low.contains(modifier)));
        }
    }
    if !found.iter().any(|(_, _, ticked)| *ticked) {
        for (_, _, ticked) in &mut found {
            *ticked = true;
        }
    }
    Ok(found)
}

/// (search query, how it compares). chosen: [(modifier, lowest value or None)]; without it every modifier that matters.
pub fn query(market: &mut Market, item: &Item, chosen: Option<&[(String, Option<f64>)]>) -> Result<(Value, String)> {
    let default_chosen;
    let chosen = match chosen {
        Some(c) => c,
        None => {
            default_chosen = choices(market, item)?.into_iter().filter(|(_, _, ticked)| *ticked).map(|(m, v, _)| (m, v)).collect::<Vec<_>>();
            &default_chosen
        }
    };
    let mut filters = vec![];
    for (modifier, value) in chosen {
        let (stats, _) = market.filters(&item.class, std::slice::from_ref(modifier))?;
        for (stat, rolled) in stats {
            let bound = match value {
                None => json!({}),
                Some(v) if rolled.unwrap_or(0.0) >= 0.0 => json!({"min": v}),
                Some(v) => json!({"max": v}),
            };
            filters.push(json!({"id": stat, "value": bound}));
        }
    }
    let mut found = base_query(item).unwrap_or_else(|| json!({"status": {"option": "securable"}, "type": item.base}));
    let mut stat_groups = vec![json!({"type": "and", "filters": filters})];
    if let Some(u) = unused(item) {
        stat_groups.push(u);
    }
    found["stats"] = Value::Array(stat_groups);
    let how = format!("{} chosen modifiers", filters.len());
    Ok((found, how))
}

pub fn link(market: &mut Market, item: &Item, chosen: Option<&[(String, Option<f64>)]>) -> Result<String> {
    let (q, _) = query(market, item, chosen)?;
    Ok(query_link(market, &q))
}

pub fn search(market: &mut Market, item: &Item, chosen: &[(String, Option<f64>)]) -> Result<Price> {
    let (wanted, how) = query(market, item, Some(chosen))?;
    let res = market.search(&wanted)?;
    let mut price = market.summed(&res, how, item)?;
    price.at = Some(market.site.clock.now());
    Ok(price)
}

pub fn price(market: &mut Market, text: &str, min_sell: f64, chosen: Option<&[(String, Option<f64>)]>, fresh: bool) -> Result<Value> {
    let item = parse(text);
    let (mut verdict, mut why, mut value, mut got_price) = match chosen {
        None => {
            if fresh {
                market.forget(&Market::gear_key(&item));
            }
            let v = triage::judge(market, &item, None, min_sell, true, None)?;
            let mut price = v.price;
            let mut worth = v.worth;
            if price.is_none() && worth.is_none() && searched(&item.class).is_some() && !item.unidentified {
                price = market.gear(&item)?;
                worth = price.as_ref().and_then(|p| p.typical);
            }
            let mut history = History::new(&market.site.data, &market.league, market.site.clock.now())?;
            history.record(&item, price.as_ref());
            let _ = history.save();
            (v.verdict, v.why, worth, price)
        }
        Some(chosen) => {
            let p = search(market, &item, chosen)?;
            let worth = p.typical;
            ("CHECK".into(), String::new(), worth, Some(p))
        }
    };
    let grade = learned::model(market).ok().flatten().and_then(|m| learned::judge(Some(&m), &item));
    let worth = got_price.as_ref().and_then(|p| p.typical).or(value);
    value = worth;
    if let Some(w) = worth {
        verdict = if w >= min_sell { "SELL" } else { "KEEP" }.into();
        why = got_price.as_ref().map(|p| p.how.clone()).unwrap_or_default();
    } else if chosen.is_some() {
        verdict = "CHECK".into();
        why = "no listing with the chosen modifiers".into();
    }
    let rates = match (market.divine(), market.rate("chaos")) {
        (Ok(Some(d)), Ok(Some(c))) => json!({"divine": d, "chaos": c}),
        (Ok(Some(d)), _) => json!({"divine": d}),
        _ => json!({}),
    };
    let now = market.site.clock.now();
    let mut entry = triage::detail(Some(market), None, &item, got_price.as_ref(), value, Some(&verdict), &why, None, 1.0, grade.as_ref(), &[], now);
    entry["state"] = json!("done");
    entry["rates"] = rates;
    let _ = &mut got_price;
    Ok(entry)
}

/// Instant price check from cached data or history (zero network requests).
/// Returns (entry, sure): sure is true if fresh cache/poe.ninja gave the price, false if it's an older or history estimate.
pub fn glance(market: &Market, text: &str, min_sell: f64) -> (Option<Value>, bool) {
    let item = parse(text);
    let now = market.site.clock.now();
    let key = Market::gear_key(&item);
    let rates = store::entry(market.site.data.join("site_cache"), &format!("ninja {}", market.league))
        .ok()
        .flatten()
        .and_then(|v| v["value"].as_object().cloned())
        .unwrap_or_default();
    let rates_json = json!({"divine": rates.get("divine").and_then(Value::as_f64), "chaos": rates.get("chaos").and_then(Value::as_f64)});
    if market.remembers(&key)
        && let Some(p) = market.kept_price(&key)
        && let Some(typ) = p.typical
    {
        let verdict = if typ >= min_sell { "SELL" } else { "KEEP" };
        let mut entry = triage::detail(None, None, &item, Some(p), Some(typ), Some(verdict), &p.how, None, 1.0, None, &[], now);
        entry["state"] = json!("done");
        entry["rates"] = rates_json;
        return (Some(entry), true);
    }
    let old = market.kept_price(&key).cloned().or_else(|| History::new(&market.site.data, &market.league, now).ok()?.estimate(&item));
    if let Some(known) = old
        && let Some(typ) = known.typical
    {
        let mut entry = triage::detail(None, None, &item, Some(&known), Some(typ), Some("CHECK"), &known.how, None, 1.0, None, &[], now);
        entry["state"] = json!("done");
        entry["rates"] = rates_json;
        return (Some(entry), false);
    }
    (None, false)
}

pub fn keep(market: &mut Market, path: &Path, entry: &Value) -> store::Result<()> {
    let rates = match (market.divine(), market.rate("chaos")) {
        (Ok(Some(d)), Ok(Some(c))) => Some(json!({"divine": d, "chaos": c})),
        (Ok(Some(d)), _) => Some(json!({"divine": d})),
        _ => None,
    };
    store::transaction(path, || {
        let mut saved = store::load(path)?;
        if !saved.is_object() {
            saved = json!({});
        }
        let target = bare(entry["text"].as_str().unwrap_or(""));
        let mut items = saved["items"].as_array().cloned().unwrap_or_default();
        let mut updated = false;
        for old in &mut items {
            if bare(old["text"].as_str().unwrap_or("")) == target {
                for key in ["verdict", "why", "worth", "price", "state", "grade"] {
                    old[key] = entry[key].clone();
                }
                updated = true;
            }
        }
        if !updated {
            items.push(entry.clone());
        }
        saved["items"] = Value::Array(items);
        if let Some(rates) = &rates
            && saved.get("rates").is_none()
        {
            saved["rates"] = rates.clone();
        }
        store::save(path, &saved)
    })
}
