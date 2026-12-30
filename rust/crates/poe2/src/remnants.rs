//! What each choice in the list of a remnant is worth, from the lines that were read on a picture of the screen. The prices are those of
//! poe.ninja; only for skill and support gems, which it does not have, the trade site is asked, once for each. Nothing is sent to the game.
use crate::{
    trade::{Error, Market, Price, Result, TRADE, asking},
    util::round,
};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    sync::LazyLock,
};

/// The choices end at the same place on the right, give or take this share of the height.
const SAME_EDGE: f64 = 0.012;
/// How much of a name has to be read right.
const ALIKE: f64 = 0.84;
/// Lines ending at one edge that make a list, when no name in it has a price.
const UNPRICED: usize = 3;
const IMAGES: &str = "https://web.poecdn.com";

macro_rules! pattern {
    ($name:ident, $text:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).unwrap());
    };
}
pattern!(REWARD, r"(?i)^\W*([\dli|]+\s*[x\u{d7}]\s|skill\b|support\b|unique\b|uncut\b)"); // how a choice without a price can begin
pattern!(PREFIX, r"(?i)^\W*(skill|support)(\s+level\s+\d+)?\s*:\W*$");
pattern!(STACK, r"^\W*([\dlI|]*)\s*[xX\u{d7}]\s*([A-Z].*)");
pattern!(COUNTED, r"^\W*[\dlI|]+\s*[xX\u{d7}]");
pattern!(UNCUT, r"^uncut(skill|spirit|support)gem");
pattern!(LEVEL, r"(\d+)\D*$");
pattern!(GEM, r"(?i)^\W*(?:skill|support)(?:\s+level\s+(\d+))?\s*:\s*(.+)");
pattern!(LEVELS, r"(Level \d+)-\d+");

/// A line of text on a picture, in its pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub top: f64,
    /// Where it ends.
    pub right: f64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub name: String,
    /// None when that could not be read.
    pub count: Option<u32>,
    /// The price for all of a stack in exalted, None when it is not known.
    pub low: Option<f64>,
    pub high: Option<f64>,
    pub top: f64,
    /// The right end of the list.
    pub edge: f64,
}

fn letters(text: &str) -> String {
    text.to_lowercase().chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).collect()
}

/// (how many or None when that could not be read, name) of a choice. The recognition takes a 1 for an l or an I.
fn split(text: &str) -> (Option<u32>, String) {
    match STACK.captures(text) {
        None => (Some(1), text.trim().into()),
        Some(found) => (found[1].replace(['l', 'I', '|'], "1").parse().ok(), found[2].trim().into()),
    }
}

/// The longest piece that both have, the first of them: (place in a, place in b, length).
fn longest(a: &[char], b: &[char]) -> (usize, usize, usize) {
    let (mut best, mut before) = ((0, 0, 0), vec![0; b.len() + 1]);
    for (i, one) in a.iter().enumerate() {
        let mut now = vec![0; b.len() + 1];
        for (j, _) in b.iter().enumerate().filter(|(_, other)| *other == one) {
            now[j + 1] = before[j] + 1;
            if now[j + 1] > best.2 {
                best = (i + 1 - now[j + 1], j + 1 - now[j + 1], now[j + 1]);
            }
        }
        before = now;
    }
    best
}

/// How alike two words are, 0 to 1: the letters in pieces that both have in the same order.
pub fn ratio(a: &str, b: &str) -> f64 {
    fn same(a: &[char], b: &[char]) -> usize {
        match longest(a, b) {
            (_, _, 0) => 0,
            (i, j, size) => size + same(&a[..i], &b[..j]) + same(&a[i + size..], &b[j + size..]),
        }
    }
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.is_empty() && b.is_empty() { 1.0 } else { 2.0 * same(&a, &b) as f64 / (a.len() + b.len()) as f64 }
}

/// Large first letters, but for the small words.
fn titled(name: &str) -> String {
    let small = |word: &str| ["of", "the", "to"].contains(&word);
    let word = |word: &str| if small(word) { word.into() } else { word.chars().take(1).flat_map(char::to_uppercase).chain(word.chars().skip(1)).collect::<String>() };
    let brackets = |text: &str| text.split('(').map(word).collect::<Vec<_>>().join("(");
    name.split(' ').map(|part| part.split('-').map(brackets).collect::<Vec<_>>().join("-")).collect::<Vec<_>>().join(" ")
}

#[derive(Debug, Clone, PartialEq)]
pub struct Known {
    /// As poe.ninja has it.
    pub name: String,
    /// (lowest, highest) price: that of a gem without its level is a range.
    pub range: Option<(f64, f64)>,
}

/// values: those of poe.ninja, by name in small letters.
pub fn known_price(name: &str, values: &BTreeMap<String, f64>) -> Option<Known> {
    let plain = letters(name);
    if let Some(gem) = UNCUT.captures(&plain) {
        // poe2wiki: what drops from area level 78 on; the list does not say the level
        let usual = if &gem[1] == "support" { (1, 5) } else { (17, 19) };
        let (low, high) = LEVEL.captures(name).and_then(|level| level[1].parse().ok()).map_or(usual, |level: u32| (level, level));
        let prices: Vec<f64> = (low..=high).filter_map(|level| values.get(&format!("uncut {} gem (level {level})", &gem[1])).copied()).collect();
        let level = if low == high { low.to_string() } else { format!("{low}-{high}") };
        let range = prices.iter().copied().reduce(f64::min).zip(prices.iter().copied().reduce(f64::max));
        return Some(Known { name: format!("Uncut {} Gem (Level {level})", titled(&gem[1])), range });
    }
    let names: HashMap<String, &String> = values.keys().filter(|key| key.contains(' ')).map(|key| (letters(key), key)).collect();
    // most names are too short, too long or of other letters to be alike, which is told much faster
    let could = |word: &str| {
        let mut left = [0i32; 128];
        plain.bytes().for_each(|b| left[usize::from(b)] += 1);
        let shared = word
            .bytes()
            .filter(|&b| {
                left[usize::from(b)] -= 1;
                left[usize::from(b)] >= 0
            })
            .count();
        2.0 * shared as f64 >= ALIKE * (word.len() + plain.len()) as f64
    };
    let near = names.iter().filter(|(word, _)| could(word)).map(|(word, key)| (ratio(word, &plain), word, *key)).filter(|(same, ..)| *same >= ALIKE);
    let (.., key) = near.max_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(b.1)))?;
    Some(Known { name: titled(key), range: Some((values[key], values[key])) })
}

/// (name of the gem, its level) of a choice such as "Skill Level 20: Repulsion" or "Support: Concussive Runes".
pub fn gem_of(name: &str) -> Option<(String, Option<u32>)> {
    GEM.captures(name).map(|found| (found[2].trim().into(), found.get(1).and_then(|level| level.as_str().parse().ok())))
}

/// (what the cheapest listings of this gem ask in exalted, the address of its picture or ""). name: a choice as gem_of() knows it.
pub fn gem_price(market: &mut Market, name: &str) -> Result<(Option<f64>, String)> {
    let (wanted, level) = gem_of(name).ok_or_else(|| Error::Wrong(format!("{name} is no gem")))?;
    let names = market.cached("gem names", 168.0, 0.0, |market| {
        let data = market.site.get(&format!("{TRADE}/data/items"), None, Some("data"))?;
        let gems = data["result"].as_array().into_iter().flatten().filter(|group| group["label"] == "Gems");
        Ok(gems.flat_map(|group| group["entries"].as_array().into_iter().flatten()).map(|entry| entry["type"].clone()).collect())
    })?;
    // the site minds the capitals
    let Some(kind) = names.as_array().into_iter().flatten().filter_map(Value::as_str).find(|name| letters(name) == letters(&wanted)) else {
        return Ok((None, String::new()));
    };
    let key = format!("gem with picture {kind} {}", level.map_or("None".into(), |level| level.to_string()));
    let found = market.remember(&key, |market| {
        let mut query = json!({"status": {"option": "securable"}, "type": kind, "stats": [{"type": "and", "filters": []}]});
        if let Some(level) = level {
            query["filters"] = json!({"misc_filters": {"filters": {"gem_level": {"min": level, "max": level}}}});
        }
        let result = market.search(&query)?;
        let listed = market.listings(&result, None)?;
        let mut values: Vec<f64> = listed.iter().map(|l| l.worth).collect();
        values.sort_by(f64::total_cmp);
        let total = result["total"].as_u64().unwrap_or(values.len() as u64);
        let icon = listed.iter().find_map(|l| l.entry["item"]["icon"].as_str()).unwrap_or("").to_owned();
        Ok(Some(Price { matches: Some(total), typical: asking(&values, total), how: "gems of this name".into(), icon: Some(icon), ..Price::default() }))
    })?;
    Ok(found.map_or((None, String::new()), |price| (price.typical, price.icon.unwrap_or_default())))
}

/// The address of the picture the trade site shows for a thing it trades by name, or "".
pub fn picture_address(market: &mut Market, name: &str) -> Result<String> {
    let pictures = market.cached("static pictures", 168.0, 0.0, |market| {
        let data = market.site.get(&format!("{TRADE}/data/static"), None, Some("data"))?;
        let entries = data["result"].as_array().into_iter().flatten().flat_map(|group| group["entries"].as_array().into_iter().flatten());
        Ok(entries.filter_map(|e| Some((letters(e["text"].as_str()?), json!(e["image"].as_str()?)))).collect::<Map<_, _>>().into())
    })?;
    // the list says neither how much of it nor the level of a gem
    let name = LEVELS.replace(name.strip_suffix(" Pile").unwrap_or(name), "$1");
    let address = pictures[letters(&name)].as_str().unwrap_or("");
    Ok(if address.starts_with('/') { format!("{IMAGES}{address}") } else { address.into() })
}

/// The first of the edges with the largest number of rows beside it.
fn widest(edges: impl Iterator<Item = f64>, count: impl Fn(f64) -> usize) -> Option<f64> {
    edges.fold(None, |best: Option<(usize, f64)>, edge| Some((count(edge), edge)).filter(|(n, _)| best.is_none_or(|(most, _)| *n > most)).or(best)).map(|(_, edge)| edge)
}

/// The choices from the top down. high: the height of the picture. The list is told from all other words by its right edge.
pub fn choices(lines: &[Line], values: &BTreeMap<String, f64>, high: f64) -> Vec<Row> {
    let (same, mut lines) = (high * SAME_EDGE, lines.to_vec());
    // sometimes "Skill:" is read apart from the name
    for before in lines.clone().iter().filter(|line| PREFIX.is_match(&line.text)) {
        lines.retain(|line| line != before);
        for line in lines.iter_mut().filter(|line| (line.top - before.top).abs() <= same && line.right > before.right) {
            line.text = format!("{} {}", before.text, line.text);
        }
    }
    struct Read<'a> {
        line: &'a Line,
        count: Option<u32>,
        name: String,
        known: Option<Known>,
    }
    let read: Vec<Read> = lines
        .iter()
        .map(|line| {
            let (count, name) = split(&line.text);
            Read { line, count, known: known_price(&name, values), name }
        })
        .collect();
    let beside = |rows: &[&Read], edge: f64| rows.iter().filter(|r| (r.line.right - edge).abs() <= same).count();
    let all: Vec<&Read> = read.iter().collect();
    let mut known: Vec<&Read> = read.iter().filter(|r| r.known.is_some()).collect();
    if known.is_empty() {
        // skills, supports and the like: then the shape of the list tells it
        let edges = read.iter().filter(|r| REWARD.is_match(&r.line.text)).map(|r| r.line.right);
        if let Some(edge) = widest(edges, |edge| beside(&all, edge)).filter(|&edge| beside(&all, edge) >= UNPRICED) {
            known = read.iter().filter(|r| (r.line.right - edge).abs() <= same).collect();
        }
    }
    let mut edges: Vec<f64> = known.iter().map(|r| r.line.right).collect();
    edges.sort_by(|a, b| b.total_cmp(a));
    let Some(edge) = widest(edges.into_iter(), |edge| beside(&known, edge)) else { return vec![] };
    let near: Vec<&Read> = known.into_iter().filter(|r| (r.line.right - edge).abs() <= same).collect();
    if near.len() == 1 && !COUNTED.is_match(&near[0].line.text) {
        return vec![]; // the name of a single orb is on the screen for many reasons
    }
    let (first, last) = near.iter().fold((f64::MAX, f64::MIN), |(first, last), r| (first.min(r.line.top), last.max(r.line.top)));
    let room = high * 0.05; // one line above and below the known ones may be a choice without a price
    let inside = |r: &&&Read| (r.line.right - edge).abs() <= same && (first - room..=last + room).contains(&r.line.top) && letters(&r.name).len() >= 4;
    let mut rows: Vec<Row> = all
        .iter()
        .filter(inside)
        .map(|r| {
            let (name, range) = r.known.as_ref().map_or((&r.name, None), |known| (&known.name, known.range));
            let stack = f64::from(r.count.unwrap_or(1).max(1));
            let (low, high) = range.map(|(low, high)| (round(low * stack, 9), round(high * stack, 9))).unzip();
            Row { name: name.clone(), count: r.count, low, high, top: r.line.top, edge }
        })
        .collect();
    rows.sort_by(|a, b| a.top.total_cmp(&b.top));
    rows
}
