// SPDX-License-Identifier: AGPL-3.0-only
//! Prices already learned, so that the trade site is asked less.
//!
//! Every price a search gave is kept with the shape of the item (kind and modifiers). An item then needs no search when
//!   - you sold one like it lately: what it really brought;
//!   - one like it was searched lately: that answer again;
//!   - every modifier it has was seen on several items of its kind that nearly all turned out cheap, with rolls at least as high.
//!
//! The last one is a prediction. It never becomes advice to destroy an item, and every fifth such item is searched anyway: an expensive
//! one among them ends the predictions for its modifiers.
use super::{Price, market::or_empty, rules, sales};
use crate::{
    items::Item,
    store::{self, Put},
    util::median,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::LazyLock,
};

const KEPT: usize = 3000;
const DAY: f64 = 86400.0;
const SAME_FOR: f64 = 3.0 * DAY;
const SOLD_FOR: f64 = 14.0 * DAY;
const SEEN_FOR: f64 = 7.0 * DAY;
/// Rolls this far apart are "like it".
const CLOSE: f64 = 0.25;
/// In exalted.
const CHEAP: f64 = 2.0;
/// Cheap items a modifier must have been seen on, and the part of all of them that must be cheap.
const SUPPORT: usize = 5;
const SHARE: f64 = 0.9;
/// One in this many predicted items is searched anyway.
const CONTROL: u128 = 5;

static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+(?:\.\d+)?").unwrap());

/// [(modifier without numbers, its first numbers as one value)], sorted.
pub type Shape = Vec<(String, f64)>;

pub fn shape(mods: &[String]) -> Shape {
    let mut found: Shape = mods
        .iter()
        .map(|text| {
            let numbers: Vec<f64> = NUMBER.find_iter(&rules::without_ranges(text)).filter_map(|n| n.as_str().parse().ok()).take(2).collect();
            (rules::template(text), numbers.iter().sum::<f64>() / numbers.len().max(1) as f64)
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    found
}

/// What is kept of a price.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Told {
    pub typical: Option<f64>,
    pub low: Option<f64>,
    pub matches: Option<u64>,
    #[serde(deserialize_with = "or_empty")]
    pub how: String,
}

/// A price that was seen.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Seen {
    pub id: String,
    pub class: String,
    pub shape: Shape,
    pub time: f64,
    /// How the price was chosen from the listings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    pub price: Told,
}

/// Whether the price can be used. Until 2026-12-29 the price of few listings was the middle of those read, far too much.
pub fn sound(row: &Seen) -> bool {
    row.by.is_some() || row.price.matches.is_none_or(|matches| matches >= 20)
}

fn alike(one: &Shape, other: &Shape) -> bool {
    one.len() == other.len() && one.iter().zip(other).all(|((a, x), (b, y))| a == b && (x - y).abs() <= CLOSE * x.abs().max(y.abs()).max(1.0))
}

fn file(data: &Path) -> PathBuf {
    data.join("price_history")
}

/// The usable prices of a league.
pub(super) fn rows(data: &Path, league: &str) -> store::Result<Vec<Seen>> {
    let kept = store::entries(file(data), &format!("{league}|"))?;
    Ok(kept.into_iter().filter_map(|(_, row)| serde_json::from_value(row).ok()).filter(sound).collect())
}

pub struct History {
    data: PathBuf,
    league: String,
    now: f64,
    rows: Vec<Seen>,
    /// (class, shape, what it brought) of what was sold lately, the oldest first.
    sold: Vec<(String, Shape, f64)>,
    added: Vec<Seen>,
}

impl History {
    /// data: the folder with the database.
    pub fn new(data: &Path, league: &str, now: f64) -> store::Result<Self> {
        let sold = sales::rows_of(data, league)?.into_iter().filter(|r| r.state == "sold" && r.ended.is_some_and(|ended| now - ended < SOLD_FOR));
        let sold = sold.filter_map(|r| Some((r.class, shape(&r.mods), r.got?))).collect();
        let mut rows = rows(data, league)?;
        rows.sort_by(|a, b| a.time.total_cmp(&b.time));
        Ok(History { data: data.into(), league: league.into(), now, rows, sold, added: vec![] })
    }

    /// price: what a search or poe.ninja answered for this item; predictions are not learned from.
    pub fn record(&mut self, item: &Item, price: Option<&Price>) {
        let Some(price) = price.filter(|p| p.history.is_none() && p.typical.is_some() && ["Rare", "Magic"].contains(&item.rarity.as_str())) else { return };
        let told = Told { typical: price.typical, low: price.low, matches: price.matches, how: price.how.clone() };
        let (id, class) = (sales::identity(item), item.class.clone());
        self.added.push(Seen { id, class, shape: shape(&item.mods), time: price.at.unwrap_or(self.now), by: Some("cheap quarter".into()), price: told });
    }

    pub fn save(&mut self) -> store::Result<()> {
        if self.added.is_empty() {
            return Ok(());
        }
        let fresh: HashSet<&str> = self.added.iter().map(|r| r.id.as_str()).collect();
        self.rows.retain(|r| !fresh.contains(r.id.as_str()));
        let entries: Map<String, Value> = self.added.iter().map(|r| (format!("{}|{}", self.league, r.id), json!(r))).collect();
        store::put(file(&self.data), &entries, Put { keep: Some(KEPT), ..Put::default() })?;
        self.rows.append(&mut self.added);
        self.rows.drain(..self.rows.len().saturating_sub(KEPT));
        Ok(())
    }

    /// What the items of this kind that share at least half of its modifiers were listed for (the median). For the order only.
    pub fn like(&self, item: &Item) -> Option<f64> {
        let mine: HashSet<String> = shape(&item.mods).into_iter().map(|(text, _)| text).collect();
        let shared = |row: &Seen| row.shape.iter().map(|(text, _)| text).filter(|text| mine.contains(*text)).collect::<HashSet<_>>().len();
        median(self.rows.iter().filter(|r| !mine.is_empty() && r.class == item.class && 2 * shared(r) >= mine.len()).filter_map(|r| r.price.typical).collect())
    }

    /// A price without a search, marked with "history", or None when the trade site has to be asked.
    pub fn estimate(&self, item: &Item) -> Option<Price> {
        if !["Rare", "Magic"].contains(&item.rarity.as_str()) || item.corrupted || item.mods.is_empty() {
            return None;
        }
        let mine = shape(&item.mods);
        let told = |history: &str, typical, low, matches, how| Some(Price { history: Some(history.into()), typical, low, matches, how, ..Price::default() });
        if let Some((.., got)) = self.sold.iter().rev().find(|(class, shape, _)| *class == item.class && alike(&mine, shape)) {
            return told("sold", Some(*got), Some(*got), None, "you sold one like it".into());
        }
        let known: Vec<&Seen> = self.rows.iter().filter(|r| r.class == item.class && self.now - r.time < SEEN_FOR).collect();
        if let Some(row) = known.iter().rev().find(|r| self.now - r.time < SAME_FOR && alike(&mine, &r.shape)) {
            return told("same", row.price.typical, row.price.low, row.price.matches, format!("one like it was searched: {}", row.price.how));
        }
        let (value, seen) = self.cheap(item, &mine, &known)?;
        told("cheap", Some(value), Some(value), None, format!("items with these modifiers were cheap ({seen} seen)"))
    }

    /// (the middle price of the items that say it is cheap, how many they are)
    fn cheap(&self, item: &Item, mine: &Shape, known: &[&Seen]) -> Option<(f64, usize)> {
        let mut like: Vec<&Seen> = vec![];
        for (text, value) in mine {
            let rolls = |row: &Seen| row.shape.iter().filter(|(t, _)| t == text).map(|(_, v)| *v).fold(None, |most: Option<f64>, v| Some(most.map_or(v, |m| m.max(v))));
            let rows: Vec<&Seen> = known.iter().copied().filter(|r| rolls(r).is_some()).collect();
            let cheap: Vec<&Seen> = rows.iter().copied().filter(|r| r.price.typical.is_some_and(|t| t < CHEAP)).collect();
            let highest = cheap.iter().filter_map(|r| rolls(r)).fold(f64::NEG_INFINITY, f64::max);
            if cheap.len() < SUPPORT || (cheap.len() as f64) < SHARE * rows.len() as f64 || *value > highest {
                return None;
            }
            like.extend(cheap);
        }
        // the control: searched to see that the prediction still holds
        let name = sales::identity(item).bytes().fold(0, |rest: u128, digit| (rest * 16 + u128::from(char::from(digit).to_digit(16).unwrap_or(0))) % CONTROL);
        let value = median(like.iter().filter_map(|r| r.price.typical).collect())?;
        (name != 0).then(|| (value, like.iter().map(|r| r.id.as_str()).collect::<HashSet<_>>().len()))
    }
}
