// SPDX-License-Identifier: AGPL-3.0-only
//! What people ask for an item like yours: the same special modifiers, similar rolls, and corrupted apart from not corrupted.
use super::{Error, Market, Price, Result, category, link, mods, rolls};
use crate::{
    items::{Item, bare, is_item, parse},
    util::general,
};
use serde_json::{Value, json};

const TWO_SOCKETS: [&str; 9] = ["Body Armours", "Bows", "Crossbows", "Quarterstaves", "Staves", "Two Hand Maces", "Two Hand Swords", "Two Hand Axes", "Talismans"];

pub fn usual_sockets(item: &Item) -> usize {
    let kind = category(&item.class).unwrap_or("");
    if TWO_SOCKETS.contains(&item.class.as_str()) {
        2
    } else if (kind.starts_with("weapon") || kind.starts_with("armour")) && item.class != "Quivers" {
        1
    } else {
        0
    }
}

pub fn exceptional(item: &Item) -> bool {
    item.rarity == "Normal" && (item.quality > 20 || item.sockets > usual_sockets(item))
}

pub fn base_query(item: &Item, rarity: &str, stats: Vec<Value>, base: Option<&str>, ilvl: u32, quality: u32, sockets: usize) -> Result<Value> {
    let Some(cat) = category(&item.class) else {
        let name = if item.class.is_empty() { "unknown (copy the whole text)" } else { &item.class };
        return Err(Error::Wrong(format!("cannot price items of the class: {name}")));
    };
    let mut kinds = json!({"category": {"option": cat}, "rarity": {"option": rarity}});
    if ilvl > 0 {
        kinds["ilvl"] = json!({"min": ilvl});
    }
    if quality > 0 {
        kinds["quality"] = json!({"min": quality});
    }
    let mut asked = json!({
        "status": {"option": "securable"},
        "stats": [{"type": "and", "filters": stats}],
        "filters": {
            "type_filters": {"filters": kinds},
            "misc_filters": {"filters": {"corrupted": {"option": "false"}}},
            "trade_filters": {"filters": {"collapse": {"option": "true"}}},
        }
    });
    if let Some(base) = base {
        asked["type"] = json!(base);
    }
    if sockets > 0 {
        asked["filters"]["equipment_filters"] = json!({"filters": {"rune_sockets": {"min": sockets}}});
    }
    Ok(asked)
}

pub fn blank_queries(item: &Item) -> Result<Vec<(String, Value)>> {
    let level = [82, 80, 75].into_iter().find(|&least| item.ilvl >= least).unwrap_or(0);
    let more = if item.sockets > usual_sockets(item) { item.sockets } else { 0 };
    let special = if item.quality > 20 { item.quality } else { 0 };
    let name = format!("blank {}, item level {level}+", item.base);
    let label = format!(
        "{name}{}{}",
        if special > 0 { format!(", quality {special}+") } else { String::new() },
        if more > 0 { format!(", {more} sockets") } else { String::new() }
    );
    let mut asked = vec![(label, base_query(item, "normal", vec![], Some(&item.base), level, special, more)?)];
    if special > 21 {
        asked.push((format!("{name}, quality 21+"), base_query(item, "normal", vec![], Some(&item.base), level, 21, more)?));
    }
    Ok(asked)
}

pub fn fractured_queries(market: &mut Market, item: &Item) -> Result<Vec<(String, Value)>> {
    if item.fractured.is_empty() || item.corrupted || item.rarity == "Unique" {
        return Ok(vec![]);
    }
    let (found, unknown) = market.filters(&item.class, &item.fractured)?;
    let mut stats = vec![];
    for (id, v) in found {
        let fid = id.replacen("explicit.", "fractured.", 1);
        let value = match v {
            None => json!({}),
            Some(n) if n > 0.0 => json!({"min": (n * 0.9 * 100.0).round() / 100.0}),
            Some(n) => json!({"max": (n * 0.9 * 100.0).round() / 100.0}),
        };
        stats.push(json!({"id": fid, "value": value}));
    }
    if !unknown.is_empty() || stats.is_empty() {
        return Ok(vec![]);
    }
    for s in &stats {
        if !market.has_stat(s["id"].as_str().unwrap_or(""))? {
            return Ok(vec![]);
        }
    }
    let name = format!("as a base with the fractured modifier {}", item.fractured.join(" / "));
    let mut out = vec![];
    if item.rarity == "Rare" {
        out.push((format!("{name}, same base"), base_query(item, "nonunique", stats.clone(), Some(&item.base), 0, 0, 0)?));
    }
    out.push((format!("{name}, any base"), base_query(item, "nonunique", stats, None, 0, 0, 0)?));
    Ok(out)
}

pub type NamedQuery = (String, Value);

pub fn queries(market: &mut Market, item: &Item) -> Result<(Vec<NamedQuery>, Vec<String>)> {
    if item.rarity == "Normal" {
        return Ok((blank_queries(item)?, vec![]));
    }
    let best = rolls::best_rolls(&item.class, &market.pob);
    let (steps, unknown) = rolls::similar(market, item, 0.8, &best)?;
    let (found, _) = market.filters(&item.class, &item.mods)?;
    let fixed: Vec<Value> = found.iter().filter(|(_, v)| v.is_none()).map(|(id, _)| json!({"id": id, "value": {}})).collect();
    let rolled: Vec<Value> = found
        .iter()
        .filter_map(|(id, v)| {
            let n = (*v)?;
            let bound = if n > 0.0 { json!({"min": (n * 0.85 * 100.0).round() / 100.0}) } else { json!({"max": (n * 0.85 * 100.0).round() / 100.0}) };
            Some(json!({"id": id, "value": bound}))
        })
        .collect();
    let make_query = |stats: Vec<Value>, corrupted: bool| -> Result<Value> {
        let mut asked = json!({
            "status": {"option": "securable"},
            "stats": stats,
            "filters": {"misc_filters": {"filters": {"corrupted": {"option": if corrupted { "true" } else { "false" }}}}},
        });
        if item.rarity != "Unique" {
            let Some(cat) = category(&item.class) else {
                let name = if item.class.is_empty() { "unknown (copy the whole text)" } else { &item.class };
                return Err(Error::Wrong(format!("cannot price items of the class: {name}")));
            };
            asked["filters"]["type_filters"] = json!({"filters": {"category": {"option": cat}, "rarity": {"option": "nonunique"}}});
        } else {
            asked["name"] = json!(item.name);
            asked["type"] = json!(item.base);
        }
        Ok(asked)
    };
    let state = if item.corrupted { "corrupted" } else { "not corrupted" };
    if item.rarity == "Unique" {
        let mut every_filters = fixed.clone();
        every_filters.extend(rolled);
        let every = vec![json!({"type": "and", "filters": every_filters})];
        let loose = vec![json!({"type": "and", "filters": fixed})];
        let other = if item.corrupted { "not corrupted" } else { "corrupted" };
        let asked = vec![
            (format!("{state}, all modifiers, rolls at 85% or more"), make_query(every, item.corrupted)?),
            (format!("{state}, same special modifiers, any rolls"), make_query(loose.clone(), item.corrupted)?),
            (format!("{other}, same special modifiers, any rolls"), make_query(loose, !item.corrupted)?),
        ];
        Ok((asked, unknown))
    } else {
        let mut asked = vec![];
        for step in steps {
            asked.push((format!("{state}, {}", step.how), make_query(step.stats, item.corrupted)?));
        }
        Ok((asked, unknown))
    }
}

/// A price to list at: the cheapest listings that agree with each other. One far below the rest is ignored.
pub fn suggestion(values: &[f64]) -> Option<f64> {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let slice = if sorted.len() >= 3 && sorted[0] < sorted[1] * 0.7 { &sorted[1..] } else { &sorted[..] };
    slice.get(1).or(slice.first()).copied()
}

pub fn first_price(market: &mut Market, asked: &[(String, Value)]) -> Result<(Option<f64>, Option<String>, u64)> {
    for (label, query) in asked {
        let result = market.search(query)?;
        let total = result["total"].as_u64().unwrap_or(0);
        let listed = market.listings(&result, None)?;
        let values: Vec<f64> = listed.iter().map(|l| l.worth).collect();
        if values.len() >= 3 {
            return Ok((suggestion(&values), Some(label.clone()), total.max(values.len() as u64)));
        }
    }
    Ok((None, None, 0))
}

pub fn estimate(market: &mut Market, text: &str) -> Result<(Option<f64>, Option<String>)> {
    let item = parse(text);
    let state = if item.corrupted { "corrupted" } else { "not corrupted" };
    let (all, _) = queries(market, &item)?;
    let asked: Vec<(String, Value)> = all.into_iter().filter(|(label, _)| item.rarity != "Unique" || label.starts_with(state)).collect();
    let (price, source, _) = first_price(market, &asked)?;
    let frac = fractured_queries(market, &item)?;
    let (base, how, _) = first_price(market, &frac)?;
    if base.unwrap_or(0.0) > price.unwrap_or(0.0) { Ok((base, how)) } else { Ok((price, source)) }
}

pub fn base_key(item: &Item) -> String {
    let tail = if item.rarity == "Normal" {
        blank_queries(item).ok().and_then(|mut q| q.drain(..).next()).map_or_else(|| bare(&item.text), |(label, _)| label)
    } else {
        bare(&item.text)
    };
    format!("base {tail}")
}

pub fn as_base(market: &mut Market, item: &Item) -> Result<Option<Price>> {
    let key = base_key(item);
    market.remember(&key, |market| {
        let asked = if item.rarity == "Normal" { blank_queries(item)? } else { fractured_queries(market, item)? };
        let (price, label, count) = first_price(market, &asked)?;
        Ok(Some(match price {
            Some(p) => Price { matches: Some(count), how: label.unwrap_or_default(), low: Some(p), typical: Some(p), ..Price::default() },
            None => Price { matches: Some(0), how: "blank or fractured base".into(), ..Price::default() },
        }))
    })
}

pub fn value(market: &mut Market, text: &str) -> Result<String> {
    let text = text.trim();
    if !is_item(text) {
        return Err(Error::Wrong("this is not an item text: copy it in the game with Ctrl+Alt+C".into()));
    }
    let item = parse(text);
    let (asked, unknown) = queries(market, &item)?;
    let fractured = fractured_queries(market, &item)?;
    let mut lines = vec![format!("{}{}", item.title, if item.corrupted { ", CORRUPTED" } else { ", not corrupted" })];
    let divine = market.divine().ok().flatten();
    let show = |ex: f64| {
        let mut s = format!("~{ex:.0} ex");
        if let Some(d) = divine.filter(|&d| d > 0.0 && ex >= d) {
            s.push_str(&format!(" ({:.1} divine)", ex / d));
        }
        s
    };
    let mut best: Option<(f64, String)> = None;
    let mut base: Option<(f64, String)> = None;
    let asked_len = asked.len();
    for (n, (label, query)) in asked.into_iter().chain(fractured).enumerate() {
        if n >= asked_len && base.is_some() {
            break;
        }
        if n < asked_len && best.is_some() && item.rarity != "Unique" {
            continue;
        }
        let result = market.search(&query)?;
        let search_id = result["id"].as_str().unwrap_or("").to_owned();
        let total = result["total"].as_u64().unwrap_or(0);
        let listed = market.listings(&result, None)?;
        let mut rows: Vec<(f64, String, String)> = listed
            .into_iter()
            .map(|l| {
                let price = &l.entry["listing"]["price"];
                let amount = format!("{} {}", general(price["amount"].as_f64().unwrap_or(0.0), 6), price["currency"].as_str().unwrap_or(""));
                let texts = ["fracturedMods", "explicitMods", "desecratedMods"].iter().flat_map(|f| mods(&l.entry["item"], f)).collect::<Vec<_>>().join("; ");
                (l.worth, amount, texts.split_whitespace().collect::<Vec<_>>().join(" "))
            })
            .collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        lines.push(format!("== {label} ({total} matches)"));
        for (ex, amount, texts) in rows.iter().take(6) {
            lines.push(format!("  {}, {amount} | {texts}", show(*ex)));
        }
        if !rows.is_empty() && !search_id.is_empty() {
            lines.push(format!("  {}", link(market, &search_id)));
        }
        let own_state = !(item.rarity == "Unique" && n == 2);
        let vals: Vec<f64> = rows.iter().map(|r| r.0).collect();
        if n >= asked_len && rows.len() >= 3 {
            if let Some(p) = suggestion(&vals) {
                base = Some((p, label));
            }
        } else if n < asked_len
            && own_state
            && best.is_none()
            && rows.len() >= 3
            && let Some(p) = suggestion(&vals)
        {
            best = Some((p, label));
        }
    }
    if let Some((bp, bl)) = base
        && best.as_ref().is_none_or(|(p, _)| bp > *p)
    {
        best = Some((bp, bl));
    }
    match best {
        Some((p, how)) => lines.push(format!("Ask about {} (from: {how}).", show(p))),
        None => lines.push("Fewer than three similar listings: there is no reliable price. Start high and lower it day by day.".into()),
    }
    if item.rarity == "Unique"
        && let Ok(Some(general)) = market.unique(&item)
        && let Some(typ) = general.typical
    {
        lines.push(format!("poe.ninja, any version and rolls: {}, {} listings.", show(typ), general.matches.unwrap_or(0)));
    }
    if !unknown.is_empty() {
        lines.push(format!("Not searchable on the site: {}", unknown.join("; ")));
    }
    lines.push("These are asking prices, not sales.".into());
    Ok(lines.join("\n"))
}
