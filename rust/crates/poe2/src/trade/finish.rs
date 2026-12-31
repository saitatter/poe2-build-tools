// SPDX-License-Identifier: AGPL-3.0-only
//! Selecting and ranking finished items for find_upgrades.
use super::{Market, item_link};
use serde_json::Value;

pub const POINT: f64 = 60.0;

#[derive(Debug, Clone, Default)]
pub struct ComparedRow {
    pub score: f64,
    pub total: f64,
    pub price: f64,
    pub spent: f64,
    pub plain: f64,
    pub dps: Vec<f64>,
    pub ehp: f64,
    pub done: Vec<String>,
    pub broken: Vec<String>,
    pub cautions: Vec<String>,
    pub entry: Value,
    pub text: String,
}

/// Whole items within budget that beat the finished worn one, best after price, then the strongest.
pub fn pick(rows: &[ComparedRow], budget: f64, most: usize) -> Vec<ComparedRow> {
    let fits: Vec<&ComparedRow> = rows.iter().filter(|r| r.broken.is_empty() && r.total <= budget && r.score >= 1.0).collect();
    let mut shown: Vec<ComparedRow> = fits.iter().take(most.saturating_sub(1)).map(|r| (*r).clone()).collect();
    if let Some(&strongest) = fits.iter().max_by(|a, b| a.score.total_cmp(&b.score))
        && !shown.iter().any(|s| (s.score - strongest.score).abs() < 1e-12 && (s.total - strongest.total).abs() < 1e-12)
    {
        shown.push(strongest.clone());
    }
    shown
}

/// Items that lose a requirement and are still clearly better than everything offered.
pub fn nearly(rows: &[ComparedRow], budget: f64, most: usize) -> Vec<ComparedRow> {
    let best = rows.iter().filter(|r| r.broken.is_empty() && r.total <= budget).map(|r| r.score).fold(0.0_f64, f64::max);
    let mut found: Vec<ComparedRow> = rows.iter().filter(|r| !r.broken.is_empty() && r.total <= budget && r.score >= best + 2.0).cloned().collect();
    found.sort_by(|a, b| b.score.total_cmp(&a.score));
    found.truncate(most);
    found
}

pub fn repairs(market: &Market, rows: &[ComparedRow]) -> Vec<String> {
    if rows.is_empty() {
        return vec![];
    }
    let mut lines = vec!["Better, but something has to be repaired first (fix_requirements shows which attribute points of the tree can change):".into()];
    for row in rows {
        let item = &row.entry["item"];
        let name = item["name"].as_str().filter(|s| !s.is_empty()).unwrap_or("-");
        let base = item["typeLine"].as_str().unwrap_or("");
        lines.push(format!("  {:+.1} against the finished worn item | ~{:.0} ex in total | {name}, {base} | {}", row.score, row.total, row.broken.join(", ")));
        lines.push(format!("      do: {}", if row.done.is_empty() { "nothing".into() } else { row.done.join("; ") }));
        lines.push(format!("      {}", item_link(market, &row.entry)));
    }
    lines
}
