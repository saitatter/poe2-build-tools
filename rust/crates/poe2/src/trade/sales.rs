//! What was listed and what it really sold for. The ledger that changes it is not ported yet.
use super::{Market, Result, market::hash};
use crate::{items::Item, store};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{path::Path, sync::LazyLock};

static PRICE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:~(?:price|b/o) )?\s*(\d+(?:\.\d+)?)(?:/(\d+))?\s*([a-z][a-z' -]*)$").unwrap());

/// An item in the ledger. Prices are in exalted.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub class: String,
    pub rarity: String,
    pub mods: Vec<String>,
    /// "listed", "sold" or "withdrawn"
    pub state: String,
    pub since: f64,
    /// What similar ones were listed for.
    pub guess: Option<f64>,
    pub asked: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub got: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended: Option<f64>,
    pub corrupted: bool,
    /// The program took it for taken back.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub auto: bool,
    /// Everything else that is kept of it.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// "2 chaos", "1.5 div" or "~price 2 chaos" in exalted, or None when it is not a price.
pub fn in_exalted(market: &mut Market, text: &str) -> Result<Option<f64>> {
    let text = text.trim().to_lowercase();
    let Some(found) = PRICE.captures(&text) else { return Ok(None) };
    let currency = match found[3].trim() {
        "ex" | "exalts" | "exalted orb" => "exalted",
        "div" | "divines" | "divine orb" => "divine",
        "chaos orb" => "chaos",
        other => other,
    };
    let number = |n: usize, usual: f64| found.get(n).and_then(|m| m.as_str().parse().ok()).unwrap_or(usual);
    let each = number(1, 0.0) / number(2, 1.0);
    Ok(market.rate(currency)?.filter(|&rate| rate != 0.0 && each.is_finite()).map(|rate| each * rate))
}

/// The same item gives the same id in a scan, a copy and the ledger.
pub fn identity(item: &Item) -> String {
    let parts = [item.class.clone(), item.title.clone(), item.ilvl.to_string()];
    hash(&parts.iter().chain(&item.mods).map(String::as_str).collect::<Vec<_>>().join("|"))
}

/// The rows of a league, the oldest first. data: the folder with the database.
pub fn rows_of(data: &Path, league: &str) -> store::Result<Vec<Row>> {
    let found = store::entries(data.join("sales"), &format!("{league}|"))?;
    Ok(found.into_iter().filter_map(|(_, row)| serde_json::from_value(row).ok()).collect())
}
