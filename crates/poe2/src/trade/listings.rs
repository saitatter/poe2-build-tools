// SPDX-License-Identifier: AGPL-3.0-only
//! Trade site listings: run searches, download the results, turn a listing into text Path of Building can read.
use super::{Error, Market, TRADE};
use crate::util::quote;
use regex::Regex;
use serde_json::{Map, Value, json};
use std::{collections::HashMap, sync::LazyLock};

static MARKUP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[(?:[^\]|]*\|)?([^\]]*)\]").unwrap());

/// Trade markup "[Physical|Physical] Damage" -> "Physical Damage".
pub fn clean(text: &str) -> String {
    MARKUP.replace_all(text, "$1").into_owned()
}

/// The lines of one kind of modifiers of a listed item, such as "explicitMods".
pub fn mods(item: &Value, field: &str) -> Vec<String> {
    item[field].as_array().into_iter().flatten().map(|m| clean(m.as_str().or(m["description"].as_str()).unwrap_or(""))).collect()
}

/// The modifiers that were rolled or crafted on a listing, without base, runes and enchantment.
pub fn modifiers(item: &Value) -> Vec<String> {
    ["fracturedMods", "explicitMods", "craftedMods", "desecratedMods"].iter().flat_map(|field| mods(item, field)).collect()
}

/// Modifiers that make an item worse in play while PoB counts nothing for them.
pub fn drawbacks(item: &Value) -> Vec<String> {
    let mut found = vec![];
    for field in ["implicitMods", "explicitMods"] {
        for m in mods(item, field) {
            if m.contains("reduced Projectile Range") {
                found.push(format!("{m}, which PoB ignores"));
            }
        }
    }
    found
}

pub fn quality(item: &Value) -> u32 {
    let shown =
        item["properties"].as_array().into_iter().flatten().find(|p| clean(p["name"].as_str().unwrap_or("")).contains("Quality") && p["values"][0][0].is_string());
    let digits: String = shown.and_then(|p| p["values"][0][0].as_str()).unwrap_or("").chars().filter(char::is_ascii_digit).collect();
    digits.parse().unwrap_or(0)
}

/// The page of a search that was made.
pub fn link(market: &Market, search: &str) -> String {
    format!("https://www.pathofexile.com/trade2/search/poe2/{}/{search}", quote(&market.league))
}

/// A page that runs this search in the browser with a custom sort.
pub fn query_link_sorted(market: &Market, query: &Value, sort: &Value) -> String {
    let text = json!({"query": query, "sort": sort}).to_string();
    format!("https://www.pathofexile.com/trade2/search/poe2/{}?q={}", quote(&market.league), quote(&text))
}

/// A page that runs this search in the browser, sorted by cheapest first.
pub fn query_link(market: &Market, query: &Value) -> String {
    query_link_sorted(market, query, &json!({"price": "asc"}))
}

/// A page that shows only this listing.
pub fn item_link(market: &Market, entry: &Value) -> String {
    let item = &entry["item"];
    let text = |name: &str| item[name].as_str().filter(|text| !text.is_empty());
    let mut query = json!({"status": {"option": "securable"}, "type": text("baseType").or(text("typeLine")), "stats": [{"type": "and", "filters": []}],
                           "filters": {"trade_filters": {"filters": {"account": {"input": entry["listing"]["account"]["name"]}}}}});
    if let Some(name) = text("name") {
        // "name" only accepts uniques; rare names are free text
        query[if item["rarity"] == "Unique" { "name" } else { "term" }] = json!(name);
    }
    query_link(market, &query)
}

/// A listing in one line: price, name, quality, damage or defences as the site counts them, modifiers.
pub fn summary(entry: &Value) -> String {
    let item = &entry["item"];
    let price = &entry["listing"]["price"];
    let amount = price["amount"].as_f64().unwrap_or(0.0);
    let currency = price["currency"].as_str().unwrap_or("");
    let amount_str = if (amount - amount.round()).abs() < 1e-9 { format!("{:.0}", amount) } else { format!("{amount}") };
    let name_parts: Vec<&str> = [item["name"].as_str().filter(|s| !s.is_empty()), item["typeLine"].as_str().filter(|s| !s.is_empty())].into_iter().flatten().collect();
    let known = &item["extended"];
    let mut numbers = vec![];
    for (key, label) in [("dps", "DPS"), ("es", "energy shield"), ("ev", "evasion"), ("ar", "armour")] {
        if let Some(val) = known[key].as_f64().filter(|&v| v != 0.0) {
            numbers.push(format!("{label} {:.0}", val));
        }
    }
    let mut texts = vec![];
    for field in ["implicitMods", "fracturedMods", "explicitMods", "craftedMods", "desecratedMods"] {
        texts.extend(mods(item, field));
    }
    let nums = numbers.iter().map(|n| format!(" | {n}")).collect::<String>();
    let corr = if item["corrupted"].as_bool() == Some(true) { " | corrupted" } else { "" };
    format!("  {amount_str} {currency} | {} | quality {}{nums} | {}{corr}", name_parts.join(" "), quality(item), texts.join("; "))
}

/// The listing as item text for PoB. `named=true` also gives the sockets and the names of the augments, so that they can be
/// replaced; without it PoB only gets their modifiers.
pub fn pob_text(item: &Value, named: bool) -> String {
    let rarity = item["rarity"].as_str().unwrap_or("Rare");
    let type_line = item["typeLine"].as_str().unwrap_or("");
    let name = item["name"].as_str().filter(|s| !s.is_empty()).unwrap_or(type_line);
    let base = item["baseType"].as_str().filter(|s| !s.is_empty()).unwrap_or(type_line);
    let ilvl = item["ilvl"].as_u64().unwrap_or(80);
    let mut lines = vec![format!("Rarity: {rarity}"), name.to_owned(), base.to_owned(), format!("Quality: {}", quality(item)), format!("Item Level: {ilvl}")];
    if named && let Some(sockets) = item["sockets"].as_array().filter(|s| !s.is_empty()) {
        lines.push(format!("Sockets: {}", vec!["S"; sockets.len()].join(" ")));
        let mut inside: HashMap<usize, String> = HashMap::new();
        for (n, sock) in item["socketedItems"].as_array().into_iter().flatten().enumerate() {
            let idx = sock["socket"].as_u64().map_or(n, |v| v as usize);
            if let Some(t) = sock["baseType"].as_str().or_else(|| sock["typeLine"].as_str()) {
                inside.insert(idx, t.to_owned());
            }
        }
        for i in 0..sockets.len() {
            lines.push(format!("Rune: {}", inside.get(&i).map_or("None", String::as_str)));
        }
    }
    for prop in item["properties"].as_array().into_iter().flatten() {
        if clean(prop["name"].as_str().unwrap_or("")) == "Limited to"
            && let Some(val) = prop["values"][0][0].as_str()
        {
            lines.push(format!("Limited to: {val}"));
        }
    }
    let mut implicits = vec![];
    implicits.extend(mods(item, "enchantMods").into_iter().map(|m| format!("{{enchant}}{m}")));
    implicits.extend(mods(item, "runeMods").into_iter().map(|m| format!("{{enchant}}{{rune}}{m}")));
    implicits.extend(mods(item, "implicitMods"));
    lines.push(format!("Implicits: {}", implicits.len()));
    lines.extend(implicits);
    for (field, tag) in [("fracturedMods", "{fractured}"), ("explicitMods", ""), ("craftedMods", "{crafted}"), ("desecratedMods", "{desecrated}")] {
        lines.extend(mods(item, field).into_iter().map(|m| format!("{tag}{m}")));
    }
    if item["corrupted"].as_bool() == Some(true) {
        lines.push("Corrupted".into());
    }
    lines.join("\n")
}

/// Run `(label, query, sort)` searches, downloading the first `most` results of each (10 per request).
/// Returns `{listing id: entry}` with `entry["search"]` set. Labels that did not finish go into `failed`,
/// and those stopped by rate limits also go into `left`.
pub fn search(
    market: &mut Market,
    queries: &[(String, Value, Value)],
    mut log: impl FnMut(&str),
    mut failed: Option<&mut Vec<String>>,
    most: usize,
    mut left: Option<&mut Vec<String>>,
) -> Map<String, Value> {
    let mut found = Map::new();
    let url = format!("{TRADE}/search/poe2/{}", quote(&market.league));
    let mut waiting: Vec<(String, Value, Value)> = queries.to_vec();
    while !waiting.is_empty() {
        let (label, query, sort) = waiting[0].clone();
        let body = json!({"query": query, "sort": sort});
        match market.site.get(&url, Some(&body), Some("search")) {
            Ok(result) => {
                let search_id = result["id"].as_str().unwrap_or("").to_owned();
                let ids: Vec<String> = result["result"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .take(most)
                    .filter(|id| !found.contains_key(*id))
                    .map(str::to_owned)
                    .collect();
                let mut fetch_err: Option<Error> = None;
                for chunk in ids.chunks(10) {
                    let fetch_url = format!("{TRADE}/fetch/{}?query={search_id}", chunk.join(","));
                    match market.site.get(&fetch_url, None, Some("fetch")) {
                        Ok(data) => {
                            for mut entry in data["result"].as_array().cloned().unwrap_or_default() {
                                if !entry.is_null()
                                    && let Some(id) = entry["id"].as_str().map(str::to_owned)
                                {
                                    if let Some(obj) = entry.as_object_mut() {
                                        obj.insert("search".into(), json!(search_id));
                                    }
                                    found.insert(id, entry);
                                }
                            }
                        }
                        Err(e) => {
                            fetch_err = Some(e);
                            break;
                        }
                    }
                }
                if let Some(err) = fetch_err {
                    match err {
                        Error::Limited { said, wait } => {
                            log(&format!("{label}: {said}"));
                            if wait + 5.0 > market.patience {
                                let rem: Vec<String> = waiting.iter().map(|q| q.0.clone()).collect();
                                if let Some(f) = failed.as_deref_mut() {
                                    f.extend(rem.iter().cloned());
                                }
                                if let Some(l) = left.as_deref_mut() {
                                    l.extend(rem);
                                }
                                break;
                            }
                            log("waiting, then going on with this search");
                            market.patience -= wait + 5.0;
                            market.site.clock.sleep(wait + 5.0);
                            continue;
                        }
                        other => {
                            log(&format!("{label}: {other}"));
                            if let Some(f) = failed.as_deref_mut() {
                                f.push(label);
                            }
                        }
                    }
                } else {
                    log(&format!("{label:<28} {} matches", result["total"]));
                }
            }
            Err(Error::Limited { said, wait }) => {
                log(&format!("{label}: {said}"));
                if wait + 5.0 > market.patience {
                    let rem: Vec<String> = waiting.iter().map(|q| q.0.clone()).collect();
                    if let Some(f) = failed.as_deref_mut() {
                        f.extend(rem.iter().cloned());
                    }
                    if let Some(l) = left.as_deref_mut() {
                        l.extend(rem);
                    }
                    break;
                }
                log("waiting, then going on with this search");
                market.patience -= wait + 5.0;
                market.site.clock.sleep(wait + 5.0);
                continue;
            }
            Err(other) => {
                log(&format!("{label}: {other}"));
                if let Some(f) = failed.as_deref_mut() {
                    f.push(label);
                }
            }
        }
        waiting.remove(0);
    }
    found
}
