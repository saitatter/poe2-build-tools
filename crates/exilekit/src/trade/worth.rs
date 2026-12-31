// SPDX-License-Identifier: AGPL-3.0-only
//! What each modifier, and each pair of modifiers, adds to the price of an item: learned from the prices seen so far.
//!
//! It learns from three sources, none of which costs a request: the prices of searched items (history.rs), every listing that any search
//! downloaded, and the prices of combinations. A price is the product of what its modifiers add: the logarithm is a sum of weights, one per
//! modifier and kind of item, one per modifier for all kinds, and one per pair. A weight is never negative and is held near zero until there
//! is enough evidence.
//! The model tests itself on items it did not learn from. It is only used where it does better there than the usual price of the kind, only
//! to say what to search first and to stop a cheap prediction, never as a price to sell at. Pairs are used if they help in that test.
use super::{KINDS, Market, Result, history, listings::modifiers, rules};
use crate::{
    items::Item,
    store::{self, Put},
    util::{general, median, round},
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    path::Path,
    sync::LazyLock,
};

/// Listings that are kept, and the newest of them that are learned from.
const KEPT: usize = 20000;
const MOST: usize = 4000;
/// A listing this many times above or below the price is not kept whole; how many are.
const NEAR: f64 = 2.0;
const MOST_WHOLE: usize = 5000;
/// Older prices are of another economy.
const SEEN_FOR: f64 = 30.0 * 86400.0;
/// Parts of the test, and searched items without which there is no model.
const FOLDS: usize = 5;
const LEAST: usize = 60;
const ROUNDS: usize = 40;
/// Learned again after a day, if there is this much more to learn from.
const AGAIN: f64 = 86400.0;
const GROWN: f64 = 1.1;
/// In exalted: cheaper is all the same.
const FLOOR: f64 = 0.5;
/// All elemental ones of an item together: which element it is hardly matters.
const RESISTANCE: &str = "resistance";
/// Agreement of the order (-1 to 1) from which the model is used.
pub const SURE: f64 = 0.3;
const PAIR: &str = "pair";

static NOT_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new("[^a-z]+").unwrap());

/// [(modifier, roll)], each modifier once
pub type Rolls = Vec<(String, f64)>;

/// The rolls of a shape, the same modifier added up, the elemental resistances as one.
pub fn rolls_of(shape: &[(String, f64)]) -> Rolls {
    let mut found = Rolls::new();
    let mut add = |text: &str, value: f64| match found.iter_mut().find(|(known, _)| known == text) {
        Some((_, sum)) => *sum += value,
        None => found.push((text.into(), value)),
    };
    for (text, value) in shape {
        let several = match text {
            _ if !text.contains(RESISTANCE) || !text.starts_with("+#% to ") => 0,
            _ if text.contains("all elemental") => 3,
            _ => ["fire", "cold", "lightning"].iter().filter(|element| text.contains(**element)).count(),
        };
        if several == 0 {
            add(text, *value);
            continue;
        }
        if !text.contains("maximum") {
            add(RESISTANCE, several as f64 * value);
        }
        if text.contains("chaos") {
            add("+#% to chaos resistance", *value);
        }
    }
    found
}

/// Keeps the modifiers and prices of downloaded listings. of: the identity of the item whose search brought them.
pub fn note(market: &mut Market, class: &str, entries: &[Value], of: Option<&str>, when: Option<f64>) -> Result<()> {
    let (mut rows, time) = (Map::new(), when.unwrap_or(market.site.clock.now()));
    for entry in entries {
        let (item, found) = (&entry["item"], modifiers(&entry["item"]));
        let Some(id) = entry["id"].as_str().filter(|_| (item["rarity"] == "Rare" || item["rarity"] == "Magic") && item["corrupted"] != true && !found.is_empty()) else {
            continue;
        };
        if let Some(price) = market.worth(entry)? {
            rows.insert(format!("{}|{id}", market.league), json!({"class": class, "shape": history::shape(&found), "price": price, "time": time, "of": of}));
        }
    }
    if !rows.is_empty() {
        let _ = store::put(market.site.data.join("learned_listings"), &rows, Put { keep: Some(KEPT), ..Put::default() }); // a price is worth more than what is learned from it
    }
    Ok(())
}

/// The listings that a price rests on, whole, to learn rules and weights from later. listings: [(entry, its value in exalted)].
/// Those far from the price say little about what such an item brings.
pub fn keep_whole(market: &Market, class: &str, listings: &[(Value, f64)], typical: f64) {
    let now = market.site.clock.now();
    let near = listings.iter().filter(|(entry, worth)| entry["item"].is_object() && (typical / NEAR..=typical * NEAR).contains(worth));
    let rows: Map<String, Value> = near
        .filter_map(|(entry, worth)| {
            Some((
                format!("{}|{}", market.league, entry["id"].as_str()?),
                json!({"class": class, "item": entry["item"], "listing": entry["listing"], "worth": worth, "typical": typical, "time": now}),
            ))
        })
        .collect();
    if !rows.is_empty() {
        let _ = store::put(market.site.data.join("market_items"), &rows, Put { keep: Some(MOST_WHOLE), ..Put::default() });
    }
}

/// The listings that the search for upgrades still has from before they were kept here.
fn look_back(market: &mut Market) -> Result<()> {
    for kind in &KINDS {
        let saved = store::load(market.site.data.join(format!("upgrades_{}", NOT_NAME.replace_all(kind.name, "_"))))?;
        if let Some(listings) = saved["listings"].as_object().filter(|_| saved["league"] == market.league.as_str()) {
            let when = [&saved["began"], &saved["time"]].into_iter().filter_map(Value::as_f64).find(|&time| time > 0.0);
            note(market, kind.class, &listings.values().cloned().collect::<Vec<_>>(), None, when)?;
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Searched,
    Listing,
    Combination,
}

impl Source {
    fn trust(self) -> f64 {
        if self == Source::Searched { 1.0 } else { 0.5 }
    }

    fn key(self) -> &'static str {
        match self {
            Source::Searched => "from searched",
            Source::Listing => "from listing",
            Source::Combination => "from combination",
        }
    }
}

/// A price to learn from.
#[derive(Debug, Clone)]
pub struct Example {
    pub class: String,
    pub source: Source,
    pub rolls: Rolls,
    /// log2 of the price
    pub price: f64,
    /// The identity of the item it belongs to.
    pub of: Option<String>,
}

fn examples(data: &Path, league: &str, now: f64) -> Result<Vec<Example>> {
    let (since, mut found) = (now - SEEN_FOR, vec![]);
    let mut add = |class: String, source, shape: &[(String, f64)], price: f64, of| {
        found.push(Example { class, source, rolls: rolls_of(shape), price: price.max(FLOOR).log2(), of })
    };
    for row in history::rows(data, league)?.into_iter().filter(|row| row.time > since) {
        if let Some(price) = row.price.typical {
            add(row.class, Source::Searched, &row.shape, price, Some(row.id));
        }
    }
    #[derive(Deserialize)]
    struct Listing {
        class: String,
        shape: history::Shape,
        price: f64,
        time: f64,
        of: Option<String>,
    }
    let kept = store::entries(data.join("learned_listings"), &format!("{league}|"))?;
    let mut recent: Vec<Listing> = kept.into_iter().filter_map(|(_, row)| serde_json::from_value(row).ok()).filter(|row: &Listing| row.time > since).collect();
    recent.sort_by(|a, b| a.time.total_cmp(&b.time));
    for row in recent.drain(recent.len().saturating_sub(MOST)..) {
        add(row.class, Source::Listing, &row.shape, row.price, row.of);
    }
    for (key, row) in store::entries(data.join("combos"), &format!("{league}|prices|"))? {
        let price = row["price"].as_f64().filter(|&price| price != 0.0 && row["time"].as_f64().is_some_and(|time| time > since));
        let mut parts = key.splitn(4, '|').skip(2);
        if let (Some(price), Some(class), Some(needs)) =
            (price, parts.next(), parts.next().and_then(|mods| serde_json::from_str::<Vec<(String, Option<f64>)>>(mods).ok()))
        {
            let needs: Rolls = needs.into_iter().map(|(text, least)| (rules::template(&text), least.unwrap_or(0.0))).collect();
            // damage per second is no modifier: such a price teaches nothing here
            if !needs.iter().any(|(text, _)| text == "dps" || text == "pdps") {
                add(class.into(), Source::Combination, &needs, price, None);
            }
        }
    }
    Ok(found)
}

fn key_of(parts: &[&str]) -> String {
    parts.join("\t")
}

/// How the model did on items it did not learn from.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Test {
    pub items: usize,
    /// How well the order of its guesses agrees with that of the prices, -1 to 1.
    pub order: f64,
    /// The same for the usual price of the kind alone.
    #[serde(rename = "order of the kind")]
    pub of_kind: f64,
    /// Half of the guesses are within this many times the price.
    #[serde(rename = "half within")]
    pub half_within: f64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Model {
    /// {"class or *", modifier} or {"pair", modifier, modifier}, joined with tabs: log2 of what it adds
    pub weights: BTreeMap<String, f64>,
    /// {class, modifier}: the highest roll seen
    pub tops: BTreeMap<String, f64>,
    pub pairs: bool,
    pub test: Test,
    /// What it says about the searched items, sorted: the scale of score().
    pub marks: Vec<f64>,
}

impl Model {
    fn features(&self, class: &str, mods: &Rolls, source: Source) -> Vec<(String, f64)> {
        let rolls: Vec<(&str, f64)> = mods
            .iter()
            .map(|(text, value)| {
                let top = self.tops.get(&key_of(&[class, text])).filter(|&&top| top != 0.0 && *value > 0.0);
                (text.as_str(), top.map_or(1.0, |top| (value / top).min(1.0).powi(2))) // high rolls are worth far more than middle ones
            })
            .collect();
        let mut found = vec![("all".into(), 1.0), (source.key().into(), 1.0)];
        for (text, roll) in &rolls {
            found.push((key_of(&[class, text]), *roll));
            found.push((key_of(&["*", text]), *roll));
        }
        if self.pairs {
            let mut names = rolls;
            names.sort_by(|a, b| a.0.cmp(b.0));
            for (n, (one, roll)) in names.iter().enumerate() {
                found.extend(names[n + 1..].iter().map(|(other, more)| (key_of(&[PAIR, one, other]), roll * more)));
            }
        }
        found
    }

    fn learned(pairs: bool, rows: &[&Example]) -> Self {
        let mut model = Model { pairs, ..Model::default() };
        for row in rows {
            for (text, value) in &row.rolls {
                let top = model.tops.entry(key_of(&[&row.class, text])).or_default();
                *top = top.max(*value);
            }
        }
        // every feature that was seen often enough gets a place
        let made: Vec<_> = rows.iter().map(|row| model.features(&row.class, &row.rolls, row.source)).collect();
        let (mut places, mut seen): (HashMap<&str, usize>, Vec<(&str, usize)>) = Default::default();
        for (key, _) in made.iter().flatten() {
            let place = *places.entry(key).or_insert(seen.len());
            if place == seen.len() {
                seen.push((key, 0));
            }
            seen[place].1 += 1;
        }
        let is_pair = |key: &str| key.starts_with("pair\t");
        let keys: Vec<&str> = seen.iter().filter(|(key, count)| *count >= if is_pair(key) { 3 } else { 2 }).map(|(key, _)| *key).collect();
        let places: HashMap<&str, usize> = keys.iter().enumerate().map(|(n, key)| (*key, n)).collect();
        let size = keys.len();
        let free: Vec<bool> = keys.iter().map(|key| !key.contains('\t')).collect();
        // the least squares with a pull towards zero, as one table and one row
        let (mut square, mut goal) = (vec![0.0; size * size], vec![0.0; size]);
        for (n, key) in keys.iter().enumerate() {
            square[n * size + n] = if free[n] {
                0.1
            } else if is_pair(key) {
                1.5
            } else {
                1.0
            };
        }
        for (row, features) in rows.iter().zip(&made) {
            let known: Vec<(usize, f64)> = features.iter().filter_map(|(key, value)| Some((*places.get(key.as_str())?, *value))).collect();
            for &(a, x) in &known {
                goal[a] += x * row.source.trust() * row.price;
                for &(b, y) in &known {
                    square[a * size + b] += x * row.source.trust() * y;
                }
            }
        }
        let mut weights = vec![0.0; size];
        for _ in 0..ROUNDS {
            // one weight after another, none below zero
            for n in 0..size {
                let line = &square[n * size..(n + 1) * size];
                let sum: f64 = line.iter().zip(&weights).map(|(a, b)| a * b).sum();
                let best = weights[n] + (goal[n] - sum) / line[n];
                weights[n] = if free[n] { best } else { best.max(0.0) };
            }
        }
        model.weights = keys.iter().zip(&weights).filter(|(_, w)| w.abs() >= 0.01).map(|(key, w)| (key.to_string(), round(*w, 4))).collect();
        let mut said: Vec<f64> = rows.iter().filter(|row| row.source == Source::Searched).map(|row| model.guess(&row.class, &row.rolls)).collect();
        said.sort_by(f64::total_cmp);
        model.marks = (0..=100).filter_map(|n| Some(round(*said.get(n * said.len().checked_sub(1)? / 100)?, 3))).collect();
        model
    }

    /// 0 to 100: how many of a hundred searched items are worth less, by the same weights.
    fn score(&self, guess: f64) -> usize {
        self.marks.partition_point(|&mark| mark < round(guess, 3)).min(100)
    }

    /// log2 of the price
    fn guess(&self, class: &str, mods: &Rolls) -> f64 {
        self.features(class, mods, Source::Searched).iter().map(|(key, value)| self.weights.get(key).unwrap_or(&0.0) * value).sum()
    }

    /// [(modifiers, how many times the price they make)], the largest first.
    fn parts(&self, class: &str, mods: &Rolls) -> Vec<(Vec<String>, f64)> {
        let mut found: Vec<(Vec<String>, f64)> = vec![];
        for (key, value) in self.features(class, mods, Source::Searched) {
            if let (Some((_, names)), Some(weight)) = (key.split_once('\t'), self.weights.get(&key)) {
                let names: Vec<String> = names.split('\t').map(str::to_owned).collect();
                match found.iter_mut().find(|(known, _)| *known == names) {
                    Some((_, sum)) => *sum += weight * value,
                    None => found.push((names, weight * value)),
                }
            }
        }
        found.sort_by(|a, b| b.1.total_cmp(&a.1));
        found.into_iter().filter(|(_, weight)| *weight >= 0.1).map(|(names, weight)| (names, weight.exp2())).collect()
    }

    pub fn useful(&self) -> bool {
        self.test.order >= SURE && self.test.order > self.test.of_kind
    }

    /// The weight of a modifier on a class, with that for all classes.
    fn weight(&self, class: &str, text: &str) -> f64 {
        [class, "*"].iter().filter_map(|kind| self.weights.get(&key_of(&[kind, text]))).sum()
    }
}

/// The place of each value, the middle one for equal values.
fn ranks(values: &[f64]) -> Vec<f64> {
    let mut order: Vec<usize> = (0..values.len()).collect();
    order.sort_by(|&a, &b| values[a].total_cmp(&values[b]));
    let (mut found, mut n) = (vec![0.0; values.len()], 0);
    while n < order.len() {
        let same = order[n..].iter().take_while(|&&k| values[k] == values[order[n]]).count();
        order[n..n + same].iter().for_each(|&k| found[k] = n as f64 + (same - 1) as f64 / 2.0);
        n += same;
    }
    found
}

/// How well two rows of numbers agree in their order, -1 to 1.
fn agreement(one: &[f64], other: &[f64]) -> f64 {
    let middle = (one.len().max(1) - 1) as f64 / 2.0;
    let away = |values: &[f64]| ranks(values).into_iter().map(|rank| rank - middle).collect::<Vec<_>>();
    let (a, b) = (away(one), away(other));
    let size = (a.iter().map(|x| x * x).sum::<f64>() * b.iter().map(|y| y * y).sum::<f64>()).sqrt();
    if size == 0.0 { 0.0 } else { a.iter().zip(&b).map(|(x, y)| x * y).sum::<f64>() / size }
}

/// The model against items it did not see: neither them nor the listings that their own search brought. Only searched items count: they are
/// the ones it is asked about.
pub fn examine(rows: &[Example], pairs: bool) -> Test {
    let asked: Vec<usize> = (0..rows.len()).filter(|&n| rows[n].source == Source::Searched).collect();
    let part = |part: usize| {
        let out: Vec<usize> = asked.iter().copied().skip(part).step_by(FOLDS).collect();
        let (hidden, away): (HashSet<usize>, HashSet<&String>) = (out.iter().copied().collect(), out.iter().filter_map(|&n| rows[n].of.as_ref()).collect());
        let known: Vec<&Example> =
            rows.iter().enumerate().filter(|(n, row)| !hidden.contains(n) && row.of.as_ref().is_none_or(|of| !away.contains(of))).map(|(_, row)| row).collect();
        let model = Model::learned(pairs, &known);
        let usual = |class: Option<&str>| median(known.iter().filter(|r| r.source == Source::Searched && class.is_none_or(|c| r.class == c)).map(|r| r.price).collect());
        out.iter()
            .map(|&n| {
                let Example { class, rolls, price, .. } = &rows[n];
                (model.guess(class, rolls), usual(Some(class)).or_else(|| usual(None)).unwrap_or(0.0), *price)
            })
            .collect::<Vec<_>>()
    };
    let told: Vec<(f64, f64, f64)> = std::thread::scope(|scope| {
        let part = &part;
        let parts: Vec<_> = (0..FOLDS).map(|n| scope.spawn(move || part(n))).collect();
        parts.into_iter().flat_map(|p| p.join().expect("a part of the test")).collect()
    });
    let column = |of: fn(&(f64, f64, f64)) -> f64| told.iter().map(of).collect::<Vec<f64>>();
    let (guessed, usual, real) = (column(|t| t.0), column(|t| t.1), column(|t| t.2));
    let off = median(told.iter().map(|t| (t.0 - t.2).abs()).collect()).unwrap_or(0.0);
    Test { items: asked.len(), order: agreement(&guessed, &real), of_kind: agreement(&usual, &real), half_within: off.exp2() }
}

/// The better of the models with and without pairs, learned from everything; None while too little was seen.
fn learn(rows: &[Example]) -> Option<Model> {
    if rows.iter().filter(|row| row.source == Source::Searched).count() < LEAST {
        return None;
    }
    let (single, both) = (examine(rows, false), examine(rows, true));
    let pairs = both.order > single.order + 0.01;
    Some(Model { test: if pairs { both } else { single }, ..Model::learned(pairs, &rows.iter().collect::<Vec<_>>()) })
}

/// The model of the league of this market: the kept one, or a new one when there is much more to learn from. None without enough prices.
pub fn model(market: &mut Market) -> Result<Option<Model>> {
    let (now, league, data) = (market.site.clock.now(), market.league.clone(), market.site.data.clone());
    let file = data.join("worth_model");
    let mut kept = store::load(&file)?.get_mut(&league).map(Value::take).unwrap_or_default();
    if kept["back"] != true {
        // once: the listings from before, and nothing that was learned without them
        look_back(market)?;
        kept = Value::Null;
    }
    let start = format!("{league}|");
    let size = store::entries(data.join("price_history"), &start)?.len() + store::entries(data.join("learned_listings"), &start)?.len();
    if let (Some(time), Some(before), true) = (kept["time"].as_f64(), kept["size"].as_f64(), kept["weights"].is_object())
        && (now - time < AGAIN || (size as f64) < before * GROWN && now - time < SEEN_FOR)
        && let Ok(model) = serde_json::from_value(kept.clone())
    {
        return Ok(Some(model));
    }
    let made = learn(&examples(&data, &league, now)?);
    if made.is_some() || kept.is_null() {
        let mut keep = made.as_ref().map_or_else(|| json!({}), |model| json!(model));
        for (name, value) in [("back", json!(true)), ("time", json!(now)), ("size", json!(size))] {
            keep[name] = value;
        }
        store::transaction(&file, || {
            let mut all = store::load(&file)?;
            all[&league] = keep;
            store::save(&file, &all)
        })?;
    }
    Ok(made)
}

/// What the model says about an item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Grade {
    pub typical: f64,
    pub score: usize,
    pub within: f64,
    /// [(modifiers, how many times the price they make)]
    pub parts: Vec<(Vec<String>, f64)>,
}

/// For the app and the triage; None when the model has nothing to say about this item.
pub fn judge(made: Option<&Model>, item: &Item) -> Option<Grade> {
    let made = made.filter(|made| made.useful() && ["Rare", "Magic"].contains(&item.rarity.as_str()) && !item.mods.is_empty())?;
    let mods = rolls_of(&history::shape(&item.mods));
    if 2 * mods.iter().filter(|(text, _)| made.tops.contains_key(&key_of(&[&item.class, text]))).count() < mods.len() {
        return None; // most of its modifiers were never seen on this kind of item
    }
    let guess = made.guess(&item.class, &mods);
    let parts = made.parts(&item.class, &mods).into_iter().take(4).map(|(names, times)| (names, round(times, 1))).collect();
    Some(Grade { typical: guess.exp2().max(FLOOR), score: made.score(guess), within: made.test.half_within, parts })
}

/// The learned value in one line.
pub fn words(found: &Grade) -> String {
    let parts: Vec<String> = found.parts.iter().map(|(names, times)| format!("{} x{}", names.join(" with "), general(*times, 6))).collect();
    let parts = if parts.is_empty() { String::new() } else { format!(": {}", parts.join(", ")) };
    format!("value score {} of 100: about {} ex by its modifiers, half of the time within x{:.1}{parts}", found.score, general(found.typical, 3), found.within)
}

/// What was learned, for all kinds of items or more of one.
pub fn report(market: &mut Market, class: Option<&str>) -> Result<String> {
    let Some(made) = model(market)? else {
        return Ok(format!("Not enough prices yet: at least {LEAST} searched items of this league are needed. Price a stash tab first."));
    };
    let test = &made.test;
    let mut lines = vec![
        format!("Learned from the prices seen in {}, tested on {} searched items it did not learn from:", market.league, test.items),
        format!(
            "  order of the items: agreement {:.2} (1 is perfect, the usual price of the kind alone gives {:.2}); half of the guesses within x{:.1}",
            test.order, test.of_kind, test.half_within
        ),
        format!("  pairs of modifiers: {}", if made.pairs { "used, they made the test better" } else { "not used, they did not make the test better yet" }),
        format!(
            "  {}",
            if made.useful() {
                "used to choose what is searched first; never as a price to sell at"
            } else {
                "NOT USED for anything yet: it does not do better than the usual price of the kind"
            }
        ),
    ];
    let tops: Vec<(&str, &str, f64)> = made.tops.iter().filter_map(|(key, &top)| key.split_once('\t').map(|(kind, text)| (kind, text, top))).collect();
    let mut classes: BTreeSet<&str> = tops.iter().map(|top| top.0).collect();
    if let Some(wanted) = class {
        let plain = |name: &str| name.to_lowercase().trim_end_matches('s').to_owned();
        let Some(&one) = classes.iter().find(|c| plain(c) == plain(wanted)) else {
            lines.push(format!("Nothing is known about {wanted}. Known: {}", classes.into_iter().collect::<Vec<_>>().join(", ")));
            return Ok(lines.join("\n"));
        };
        classes = [one].into();
    }
    let times = |weight: f64| format!("x{:<5}", format!("{:.1}", weight.exp2()));
    for name in classes {
        let mut rows: Vec<(f64, &str, f64)> = tops.iter().filter(|top| top.0 == name).map(|&(_, text, top)| (made.weight(name, text), text, top)).collect();
        rows.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.cmp(a.1)));
        let here: HashSet<&str> = rows.iter().map(|row| row.1).collect();
        lines.push(format!("{name}: a high roll makes the price this many times higher"));
        lines.extend(
            rows.iter()
                .take(if class.is_some() { 15 } else { 4 })
                .filter(|row| row.0 >= 0.1)
                .map(|(weight, text, top)| format!("  {} {text} (highest seen {})", times(*weight), general(*top, 6))),
        );
        if made.pairs && class.is_some() {
            let mut pairs: Vec<(f64, Vec<&str>)> = made
                .weights
                .iter()
                .filter_map(|(key, &weight)| Some((weight, key.strip_prefix("pair\t")?.split('\t').collect::<Vec<_>>())))
                .filter(|(weight, names)| *weight >= 0.1 && names.iter().all(|name| here.contains(name)))
                .collect();
            pairs.sort_by(|a, b| b.0.total_cmp(&a.0));
            lines.extend(pairs.iter().take(10).map(|(weight, names)| format!("  {} more for both: {}", times(*weight), names.join(" + "))));
        }
    }
    Ok(lines.join("\n"))
}
