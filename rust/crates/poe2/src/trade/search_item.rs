//! Prices by name.
use super::{Market, Result};
use crate::util::general;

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
