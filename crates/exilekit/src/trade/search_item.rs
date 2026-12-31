// SPDX-License-Identifier: AGPL-3.0-only
//! Cheapest instant-buyout listings of a named base or unique, or currency prices.
use super::{
    Error, Market, Result,
    listings::{clean, item_link, link, mods, search},
    report::listings_page,
};
use crate::util::general;
use serde_json::{Map, Value, json};

pub fn query(market: &mut Market, name: &str, unique: bool, min_ilvl: Option<u32>, max_price: Option<f64>, wanted: &[String]) -> Result<Value> {
    let mut stats = vec![];
    for m in wanted {
        let (ids, _) = market.filters("", std::slice::from_ref(m))?;
        let Some((id, val)) = ids.into_iter().next() else {
            return Err(Error::Wrong(format!("the trade site has no modifier like: {m}")));
        };
        stats.push(match val {
            Some(v) => json!({"id": id, "value": {"min": v}}),
            None => json!({"id": id, "value": {}}),
        });
    }
    let mut filters = Map::new();
    if let Some(ilvl) = min_ilvl {
        filters.insert("type_filters".into(), json!({"filters": {"ilvl": {"min": ilvl}}}));
    }
    if let Some(price) = max_price {
        filters.insert("trade_filters".into(), json!({"filters": {"price": {"max": price}}}));
    }
    let mut q = Map::new();
    q.insert("status".into(), json!({"option": "securable"}));
    q.insert(if unique { "name" } else { "type" }.into(), json!(name));
    q.insert("stats".into(), json!([{"type": "and", "filters": stats}]));
    q.insert("filters".into(), Value::Object(filters));
    Ok(Value::Object(q))
}

#[allow(clippy::too_many_arguments)]
pub fn find(
    market: &mut Market,
    name: &str,
    unique: bool,
    min_ilvl: Option<u32>,
    max_price: Option<f64>,
    wanted: &[String],
    most: usize,
    long_links: bool,
) -> Result<String> {
    let asked = query(market, name, unique, min_ilvl, max_price, wanted)?;
    let mut lines = vec![];
    let found = search(
        market,
        &[(name.to_owned(), asked, json!({"price": "asc"}))],
        |s| {
            if !s.trim().is_empty() {
                lines.push(s.trim().to_owned());
            }
        },
        None,
        most,
        None,
    );
    let mut rows: Vec<(String, String, Vec<String>, String)> = vec![];
    for entry in found.values() {
        let item = &entry["item"];
        let price = &entry["listing"]["price"];
        let Some(amt) = price["amount"].as_f64() else { continue };
        let curr = price["currency"].as_str().unwrap_or("");
        let rate = market.rate(curr)?;
        let props: Vec<String> = item["properties"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|p| {
                let pname = clean(p["name"].as_str().unwrap_or(""));
                let vals: Vec<String> = p["values"].as_array().into_iter().flatten().filter_map(|v| v[0].as_str().map(str::to_owned)).collect();
                format!("{pname} {}", vals.join(" ")).trim().to_owned()
            })
            .collect();
        let ex_str = rate.map_or(String::new(), |r| format!(" (~{:.0} ex)", amt * r));
        let ilvl = item["ilvl"].as_u64().map_or_else(|| "None".into(), |v| v.to_string());
        lines.push(format!("== {} {curr}{ex_str} | item level {ilvl} | {}", general(amt, 6), props.join("; ")));
        let mut texts = mods(item, "implicitMods");
        texts.extend(mods(item, "explicitMods"));
        for m in &texts {
            lines.push(format!("    {m}"));
        }
        let ilink = item_link(market, entry);
        if long_links {
            lines.push(format!("    {ilink}"));
        }
        let title = item["name"].as_str().filter(|s| !s.is_empty()).or_else(|| item["typeLine"].as_str()).unwrap_or("").to_owned();
        rows.push((title, format!("{} {curr}", general(amt, 6)), texts, ilink));
    }
    if !rows.is_empty() {
        if let Some(search_id) = found.values().next().and_then(|e| e["search"].as_str()) {
            lines.push(format!("All of them, cheapest first: {}", link(market, search_id)));
        }
        let page_path = market.site.data.join("search_report.html");
        let refs: Vec<(&str, &str, &[String], &str)> = rows.iter().map(|(n, p, ms, l)| (n.as_str(), p.as_str(), ms.as_slice(), l.as_str())).collect();
        if listings_page(&page_path, name, &refs).is_ok() {
            lines.push(format!("Page with a link per listing: {}", page_path.display()));
        }
    }
    Ok(lines.join("\n"))
}

/// Values in exalted from poe.ninja: its digest of the in-game currency exchange, and its lists of uniques. Sends no search.
/// names: separated by commas.
pub fn prices(market: &mut Market, names: &str) -> Result<String> {
    let (known, mut lines) = (market.ninja()?, vec![]);
    for name in names.split(',').map(|name| name.trim().to_lowercase()).filter(|name| !name.is_empty()) {
        let exact = known.contains_key(&name);
        // ids and page names use dashes; only the display names are shown
        let hits: Vec<&String> = known.keys().filter(|key| if exact { **key == name } else { key.contains(&name) && !key.contains('-') }).take(15).collect();
        let uniques = if exact { vec![] } else { market.uniques_named(&name)? };
        lines.extend(hits.iter().map(|key| format!("{key}: {} ex", general(known[*key], 4))));
        lines.extend(
            uniques.iter().take(15).map(|(key, price, count)| format!("{}: ~{} ex, unique, any rolls ({count} listings)", key.replace('|', ", "), general(*price, 4))),
        );
        if hits.is_empty() && uniques.is_empty() {
            lines.push(format!("{name}: not on poe.ninja; search_item finds what is listed on the trade site (uniques with unique=true)"));
        }
    }
    Ok(lines.join("\n"))
}
