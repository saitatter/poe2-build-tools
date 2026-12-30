//! Trade site listings: what they say, and pages of the site that show them.
use super::Market;
use crate::util::quote;
use regex::Regex;
use serde_json::{Value, json};
use std::sync::LazyLock;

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

/// A page that runs this search in the browser. The query travels in the address, so making it costs no request.
pub fn query_link(market: &Market, query: &Value) -> String {
    let text = json!({"query": query, "sort": {"price": "asc"}}).to_string();
    format!("https://www.pathofexile.com/trade2/search/poe2/{}?q={}", quote(&market.league), quote(&text))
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
