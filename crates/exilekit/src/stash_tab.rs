// SPDX-License-Identifier: AGPL-3.0-only
//! A stash tab as data: the items of a scan file with their prices, what left the tab, and what is said about an item.
use crate::{
    items::{Item, bare, is_item, parse},
    store,
    trade::{Price, uses::UseInfo, worth::Grade},
    util::general,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::{SystemTime, UNIX_EPOCH},
};

pub const GROUPS: [(&str, Option<&[&str]>); 9] = [
    ("All", None),
    ("Craft first", Some(&["CRAFT"])),
    ("Sell", Some(&["SELL"])),
    ("Not known yet", Some(&["CHECK", "BASE", ""])),
    ("For you", Some(&["EQUIP"])),
    ("Salvage", Some(&["SALVAGE"])),
    ("Disenchant", Some(&["DISENCHANT"])),
    ("Little value", Some(&["KEEP"])),
    ("Not done", Some(&[])),
];

pub const SAYS: [(Option<&str>, &str); 9] = [
    (Some("CRAFT"), "CRAFT FIRST, THEN SELL"),
    (Some("SELL"), "SELL AS IT IS"),
    (Some("EQUIP"), "BETTER THAN WHAT YOU WEAR"),
    (Some("CHECK"), "CHECK BY HAND"),
    (Some("BASE"), "CRAFTING BASE"),
    (Some("KEEP"), "LITTLE VALUE"),
    (Some("SALVAGE"), "SALVAGE"),
    (Some("DISENCHANT"), "DISENCHANT"),
    (None, "NOT PRICED YET"),
];

pub const LEGEND: [(&str, &str); 6] = [
    ("head", "WHAT THE MARKS MEAN"),
    ("plain", "Green frame: sell. Purple: craft first. Blue: better than what you wear."),
    ("plain", "Orange: check by hand. Brown: salvage or disenchant. Grey: little value."),
    ("plain", "Blue price at the bottom: what you listed it for."),
    ("plain", "A question mark after a price: few listings, or far apart."),
    ("plain", "no price: nothing was found, not worth nothing."),
];

macro_rules! pat {
    ($name:ident, $re:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($re).unwrap());
    };
}
pat!(MARKER, r"^===== (\S+) (\d+),(\d+)( \d+x\d+)? =====$");
pat!(NOTE_PRICE, r"^~\S+ ([\d.]+) (\S+)");
pat!(GONE_TAG, r"^gone-(\w+)@(\d+)$");

/// (row, column, height, width, text)
pub type ScanRow = (usize, usize, usize, usize, String);
/// (title, ilvl, mods)
pub type SameKey = (String, u32, Vec<String>);
pub type Cell = (usize, usize, usize, usize);
pub type LoadedTab = (Vec<StashItem>, BTreeMap<String, f64>, Vec<String>);
pub type GoneRow = (u128, String, Cell);
type ExistingBlock = (usize, bool, Cell, SameKey);

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LearnedNote {
    pub says: Vec<String>,
    pub price: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StashItem {
    pub text: String,
    pub title: String,
    pub class: String,
    pub rarity: String,
    pub ilvl: u32,
    pub corrupted: bool,
    pub unidentified: bool,
    pub verdict: Option<String>,
    pub why: String,
    pub worth: Option<f64>,
    pub price: Option<Price>,
    pub craft: Option<Value>,
    pub listed: Option<f64>,
    pub grade: Option<Grade>,
    pub uses: Vec<UseInfo>,
    pub closest: crate::trade::combos::Closest,
    pub state: String,
    pub likely: Option<String>,
    #[serde(skip)]
    pub cell: (usize, usize, usize, usize),
    #[serde(skip)]
    pub mark: Option<crate::trade::sales::Row>,
    #[serde(skip)]
    pub learned: LearnedNote,
}

pub fn read_scan(path: &Path) -> io::Result<Vec<ScanRow>> {
    let raw = match fs::read_to_string(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        res => res?.replace('\u{feff}', "").replace("\r\n", "\n"),
    };
    let mut rows = vec![];
    for (marker, lines) in blocks_from(&raw) {
        let Some(cap) = MARKER.captures(&marker) else { continue };
        if cap[1].starts_with("gone") {
            continue;
        }
        let text = lines.join("\n").trim().to_owned();
        if !is_item(&text) {
            continue;
        }
        let r: usize = cap[2].parse().unwrap_or(0);
        let c: usize = cap[3].parse().unwrap_or(0);
        let (h, w) = cap.get(4).and_then(|s| s.as_str().trim().split_once('x')).and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))).unwrap_or((1, 1));
        rows.push((r, c, h, w, text));
    }
    Ok(rows)
}

pub fn noted(note: &str, rates: &BTreeMap<String, f64>) -> Option<f64> {
    let found = NOTE_PRICE.captures(note)?;
    let unit = &found[2];
    let rate = if unit == "exalted" { Some(1.0) } else { rates.get(unit).copied() }?;
    Some(found[1].parse::<f64>().ok()? * rate)
}

pub fn load(path: &Path, details: &Path) -> store::Result<LoadedTab> {
    let saved = store::load(details)?;
    let rates: BTreeMap<String, f64> = saved["rates"].as_object().into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), v.as_f64()?))).collect();
    let mut known: HashMap<String, StashItem> = HashMap::new();
    for entry in saved["items"].as_array().into_iter().flatten() {
        if let Ok(item) = serde_json::from_value::<StashItem>(entry.clone()) {
            known.insert(bare(&item.text), item);
        }
    }
    let mut found = vec![];
    for (row, column, height, width, text) in read_scan(path).unwrap_or_default() {
        let mut item = known.get(&bare(&text)).cloned().unwrap_or_else(|| {
            let plain = parse(&text);
            StashItem {
                text: plain.text,
                title: plain.title,
                class: plain.class,
                rarity: plain.rarity,
                ilvl: plain.ilvl,
                corrupted: plain.corrupted,
                unidentified: plain.unidentified,
                ..StashItem::default()
            }
        });
        if item.text.trim() != text || (item.listed.is_none() && text.contains("\nNote: ")) {
            item.listed = noted(&parse(&text).note, &rates);
            item.text = text;
        }
        item.cell = (row, column, height, width);
        if item.state.is_empty() {
            item.state = if item.verdict.is_some() { "done".into() } else { "waiting".into() };
        }
        found.push(item);
    }
    let mut notes = vec![];
    if let Some(problem) = saved["problem"].as_str().filter(|s| !s.is_empty()) {
        notes.push(format!("prices stopped: {problem}"));
    }
    if let Some(left) = saved["left"].as_u64().filter(|&n| n > 0) {
        notes.push(format!("{left} items not priced yet"));
    }
    if let Some(aged) = saved["aged"].as_str().filter(|s| !s.is_empty()) {
        notes.push(aged.into());
    }
    Ok((found, rates, notes))
}

pub fn money(value: Option<f64>, rates: &BTreeMap<String, f64>, short: bool) -> String {
    let Some(value) = value else { return "?".into() };
    let (divine, chaos) = (rates.get("divine").copied(), rates.get("chaos").copied());
    if let Some(div) = divine.filter(|&d| d > 0.0 && value >= 0.95 * d) {
        return format!("{:.1} div", value / div);
    }
    let number = |some: f64| {
        if some < 10.0 {
            let s = format!("{some:.1}");
            s.strip_suffix(".0").unwrap_or(&s).to_owned()
        } else {
            format!("{some:.0}")
        }
    };
    if let Some(ch) = chaos.filter(|&c| c > 0.0 && value >= 0.95 * c) {
        let base = format!("{} chaos", number(value / ch));
        return if short { base } else { format!("{base} ({value:.0} ex)") };
    }
    format!("{} ex", number(value))
}

pub fn unsure(item: &StashItem) -> bool {
    let Some(worth) = item.worth.filter(|&w| w > 0.0) else { return false };
    let Some(price) = &item.price else { return false };
    let Some(matches) = price.matches.filter(|&m| m > 0) else { return false };
    matches < 20 || price.low.is_some_and(|low| low > 0.0 && worth > 4.0 * low)
}

pub fn listed_price(item: &StashItem) -> Option<f64> {
    if let Some(mark) = &item.mark {
        return (mark.state == "listed").then_some(mark.asked).flatten();
    }
    item.listed
}

pub fn age(seconds: f64) -> String {
    for (size, word) in [(86400.0, "day"), (3600.0, "hour"), (60.0, "minute")] {
        if seconds >= size {
            let number = (seconds / size).floor() as u64;
            return format!("{number} {word}{} ago", if number == 1 { "" } else { "s" });
        }
    }
    "just now".into()
}

pub fn matches(item: &StashItem, wanted: &str) -> bool {
    let have = format!("{} {} {}", item.title, item.class, item.text).to_lowercase();
    wanted.to_lowercase().split_whitespace().all(|word| have.contains(word))
}

pub fn says_for(verdict: Option<&str>) -> &'static str {
    SAYS.iter().find(|(k, _)| *k == verdict).map_or("NOT PRICED YET", |(_, v)| *v)
}

pub fn details(item: &StashItem, rates: &BTreeMap<String, f64>, now: f64) -> Vec<(&'static str, String)> {
    let cost = |v: Option<f64>| money(v, rates, false);
    let mut sub = vec![item.rarity.clone(), item.class.clone()];
    if item.ilvl > 0 {
        sub.push(format!("item level {}", item.ilvl));
    }
    if item.corrupted {
        sub.push("corrupted".into());
    }
    let sub: Vec<String> = sub.into_iter().filter(|s| !s.is_empty()).collect();
    let mut out = vec![("title", item.title.clone()), ("quiet", sub.join(" | ")), ("big", says_for(item.verdict.as_deref()).into())];
    let state = if item.state.is_empty() { "done" } else { item.state.as_str() };
    if state != "done" {
        let msg = match state {
            "working" => "Being priced now.",
            "failed" => "Pricing failed; press Price items to try again.",
            _ => "Waiting to be priced.",
        };
        out.push(("bad", msg.into()));
        if state == "waiting" && item.likely.as_deref() == Some("cheap") {
            out.push(("quiet", "Probably cheap by its modifiers, so it is searched late. That is a guess from asking prices: do not destroy it for that.".into()));
        }
    }
    if let Some(mark) = &item.mark {
        let value = if mark.state == "sold" { mark.got } else { mark.asked };
        let tail = if mark.state != "withdrawn" && value.is_some() { format!(" for {}", cost(value)) } else { String::new() };
        out.push(("good", format!("Marked {}{tail}", mark.state)));
    }
    out.push(("head", "PRICE".into()));
    if let Some(worth) = item.worth {
        out.push(("good", format!("Ask about {}", cost(Some(worth)))));
        if let Some(price) = &item.price {
            if let Some(at) = price.at {
                out.push(("quiet", format!("Searched {}", age((now - at).max(0.0)))));
            }
            if price.history.is_some() {
                out.push(("quiet", format!("Not searched now: {}", price.how)));
            } else if let Some(matches) = price.matches.filter(|&m| m > 0) {
                out.push(("plain", format!("Cheapest similar: {} | {matches} listings", cost(price.low))));
                out.push(("quiet", format!("Compared by: {}", price.how)));
                if matches < 20 {
                    out.push(("bad", "Few listings: this price is uncertain.".into()));
                }
                if price.low.is_some_and(|low| low > 0.0 && worth > 4.0 * low) {
                    out.push(("bad", "The asking prices are far apart: lower it step by step if it does not sell.".into()));
                }
            }
        }
        if let Some(listed) = item.listed {
            if listed > 1.5 * worth {
                out.push(("bad", format!("You list it for {}: probably too much.", cost(Some(listed)))));
            } else if listed < 0.7 * worth {
                out.push(("bad", format!("You list it for {}: probably too little.", cost(Some(listed)))));
            }
        }
    } else {
        out.push(("bad", if item.unidentified { "Identify it first." } else { "No price known. Do not destroy it before checking." }.into()));
    }
    if !item.text.is_empty() {
        out.push(("item", String::new()));
    }
    if let Some(grade) = &item.grade {
        out.push(("head", "VALUE SCORE".into()));
        out.push((if grade.score >= 80 { "good" } else { "plain" }, format!("{} of 100 by its modifiers, about {}", grade.score, cost(Some(grade.typical)))));
        for (names, times) in &grade.parts {
            let joined = names.iter().map(|n| n.replace('#', "").replace("  ", " ").trim().to_owned()).collect::<Vec<_>>().join(" with ");
            out.push(("quiet", format!("{joined}: x{}", general(*times, 6))));
        }
        out.push(("quiet", format!("Learned from earlier prices; half of the time within x{:.1}. The searched price counts, not this one.", grade.within)));
    }
    if !item.learned.says.is_empty() {
        out.push(("head", "YOUR SALES SAY".into()));
        if let Some(p) = item.learned.price {
            out.push(("good", format!("Ask about {} instead", cost(Some(p)))));
        }
        for line in &item.learned.says {
            out.push(("quiet", line.clone()));
        }
    }
    if !item.uses.is_empty() {
        out.push(("head", "OTHER USES".into()));
        for u in &item.uses {
            let style = if u.warning {
                "bad"
            } else if u.value.is_some() {
                "good"
            } else {
                "plain"
            };
            out.push((style, u.says.clone()));
        }
    }
    out.push(("head", "CRAFTING FOR PROFIT".into()));
    match &item.craft {
        Some(craft) if craft["steps"].as_array().is_some_and(|s| !s.is_empty()) => {
            out.push(("good", format!("About +{} on average, for ~{} of materials", cost(craft["net"].as_f64()), cost(craft["cost"].as_f64()))));
            out.push((
                "plain",
                format!(
                    "Profit in {:.0}% of the tries, worth less than now in {:.0}%.",
                    craft["better"].as_f64().unwrap_or(0.0) * 100.0,
                    craft["worse"].as_f64().unwrap_or(0.0) * 100.0
                ),
            ));
            for (n, step) in craft["steps"].as_array().into_iter().flatten().enumerate() {
                let stop = step["stop"].as_f64().map_or(String::new(), |s| format!("\n    only while it would list for less than {}", cost(Some(s))));
                out.push(("plain", format!("{}. {} (~{}){stop}", n + 1, step["name"].as_str().unwrap_or(""), cost(step["cost"].as_f64()))));
            }
            for hit in craft["hits"].as_array().into_iter().flatten() {
                out.push((
                    "quiet",
                    format!("{:.0}%: {} ({})", hit["chance"].as_f64().unwrap_or(0.0) * 100.0, hit["name"].as_str().unwrap_or(""), hit["needs"].as_str().unwrap_or("")),
                ));
            }
            out.push(("quiet", "An average from community odds, not a promise. Copy the item and plan again after every step.".into()));
        }
        None => out.push(("bad", "Not tried.".into())),
        Some(craft) if craft["says"].as_str() == Some("no") => {
            out.push(("plain", format!("Not worth it: {}.", craft["why"].as_str().unwrap_or(""))));
        }
        Some(craft) => {
            let why = craft["why"].as_str().unwrap_or("");
            let mut chars = why.chars();
            let cap = chars.next().map_or(String::new(), |c| c.to_uppercase().collect::<String>() + chars.as_str());
            out.push((if craft["says"].as_str() == Some("-") { "plain" } else { "bad" }, format!("{cap}.")));
        }
    }
    if !item.closest.is_empty() {
        out.push(("quiet", "Better paid combinations it is closest to:".into()));
        for (name, asked, needs) in &item.closest {
            out.push(("plain", format!("{name}: ~{}", cost(Some(*asked)))));
            for (need, part) in needs {
                let pct = if *part > 0.0 && *part < 1.0 { format!(" ({:.0}% there)", part * 100.0) } else { String::new() };
                out.push((if *part >= 1.0 { "good" } else { "quiet" }, format!("    {} {need}{pct}", if *part >= 1.0 { "has" } else { "needs" })));
            }
        }
    }
    let notes = split_notes(&item.why);
    if !notes.is_empty() {
        out.push(("head", "NOTES".into()));
        for n in notes {
            let mut chars = n.chars();
            let cap = chars.next().map_or(String::new(), |c| c.to_uppercase().collect::<String>() + chars.as_str());
            out.push(("plain", cap));
        }
    }
    out
}

fn split_notes(why: &str) -> Vec<String> {
    let mut parts = vec![];
    let (mut start, mut depth) = (0, 0usize);
    let bytes = why.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b';' if depth == 0 && bytes.get(i + 1) == Some(&b' ') => {
                parts.push(&why[start..i]);
                start = i + 2;
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    parts.push(&why[start..]);
    parts
        .into_iter()
        .filter(|n| !n.is_empty() && !["~", "on trade only ~", "listed now", "no price:", "unidentified"].iter().any(|p| n.starts_with(p)))
        .map(str::to_owned)
        .collect()
}

pub fn selling(items: &[StashItem]) -> f64 {
    items.iter().filter(|i| matches!(i.verdict.as_deref(), Some("SELL" | "CRAFT"))).filter_map(|i| i.worth).sum()
}

pub fn total(items: &[StashItem], rates: &BTreeMap<String, f64>) -> String {
    let count = items.iter().filter(|i| matches!(i.verdict.as_deref(), Some("SELL" | "CRAFT")) && i.worth.is_some_and(|w| w > 0.0)).count();
    let gain: f64 = items.iter().filter(|i| i.verdict.as_deref() == Some("CRAFT")).filter_map(|i| i.craft.as_ref()?.get("net")?.as_f64()).sum();
    let craft = if gain > 0.0 { format!(" | crafting first: about +{}", money(Some(gain), rates, false)) } else { String::new() };
    format!("{} items | {count} to sell, asking up to {} together{craft}", items.len(), money(Some(selling(items)), rates, false))
}

pub fn in_group(item: &StashItem, group: &str) -> bool {
    if group == "Not done" {
        return !item.state.is_empty() && item.state != "done";
    }
    let Some((_, kinds)) = GROUPS.iter().find(|(name, _)| *name == group) else { return true };
    match kinds {
        None => true,
        Some(list) => list.contains(&item.verdict.as_deref().unwrap_or("")),
    }
}

pub fn left_file(base: &Path) -> PathBuf {
    base.parent().unwrap_or(Path::new(".")).join("left_public")
}

pub fn same_item(item: &Item) -> SameKey {
    (item.title.clone(), item.ilvl, item.mods.clone())
}

fn blocks_from(raw: &str) -> Vec<(String, Vec<String>)> {
    let mut blocks: Vec<(String, Vec<String>)> = vec![];
    for line in raw.split('\n') {
        if MARKER.is_match(line) {
            blocks.push((line.to_owned(), vec![]));
        } else if let Some(last) = blocks.last_mut() {
            last.1.push(line.to_owned());
        }
    }
    blocks
}

fn read_blocks(path: &Path) -> io::Result<Vec<(String, Vec<String>)>> {
    match fs::read_to_string(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
        res => Ok(blocks_from(&res?.replace('\u{feff}', "").replace("\r\n", "\n"))),
    }
}

fn save_blocks(path: &Path, blocks: &[(String, Vec<String>)]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let content: String = blocks.iter().map(|(marker, lines)| format!("{marker}\n{}\n", lines.join("\n").trim_matches('\n'))).collect();
    let temp = path.with_extension("txt.new");
    fs::write(&temp, content)?;
    fs::rename(&temp, path)
}

fn retag(marker: &str, tag: &str) -> String {
    let rest = marker.splitn(3, ' ').nth(2).unwrap_or("");
    format!("===== {tag} {rest}")
}

/// Adds items [(row, column, height, width, text)] to a scan file without taking any away.
pub fn add(path: &Path, items: &[ScanRow], elsewhere: &HashSet<SameKey>) -> io::Result<Vec<(usize, usize)>> {
    let mut blocks = read_blocks(path)?;
    // (block_index, gone, (r, c, h, w), same_item)
    let mut there: Vec<ExistingBlock> = vec![];
    for (idx, (marker, lines)) in blocks.iter().enumerate() {
        let Some(cap) = MARKER.captures(marker) else { continue };
        let (h, w) = cap.get(4).and_then(|s| s.as_str().trim().split_once('x')).and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))).unwrap_or((1, 1));
        let text = lines.join("\n").trim().to_owned();
        if is_item(&text) {
            there.push((idx, cap[1].starts_with("gone"), (cap[2].parse().unwrap_or(0), cap[3].parse().unwrap_or(0), h, w), same_item(&parse(&text))));
        }
    }
    let mut written = vec![];
    for (row, column, height, width, text) in items {
        let key = same_item(&parse(text));
        if let Some((idx, _, _, _)) = there.iter().find(|(_, left, cell, other)| !left && cell.0 == *row && cell.1 == *column && *other == key) {
            blocks[*idx].1 = text.split('\n').map(str::to_owned).collect();
            written.push((*row, *column));
            continue;
        }
        let clash = elsewhere.contains(&key)
            || there.iter().any(|(_, _, _, other)| *other == key)
            || there.iter().any(|(_, left, (r, c, h, w), _)| !left && *row < r + h && *r < row + height && *column < c + w && *c < column + width);
        if clash {
            continue;
        }
        let idx = blocks.len();
        blocks.push((format!("===== public {row},{column} {height}x{width} ====="), text.split('\n').map(str::to_owned).collect()));
        there.push((idx, false, (*row, *column, *height, *width), key));
        written.push((*row, *column));
    }
    save_blocks(path, &blocks)?;
    Ok(written)
}

pub fn take_out(path: &Path, cell: (usize, usize), how: &str) -> io::Result<bool> {
    let mut blocks = read_blocks(path)?;
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    for (marker, _) in &mut blocks {
        if let Some(cap) = MARKER.captures(marker)
            && !cap[1].starts_with("gone")
            && (cap[2].parse::<usize>().ok(), cap[3].parse::<usize>().ok()) == (Some(cell.0), Some(cell.1))
        {
            *marker = retag(marker, &format!("gone-{how}@{ms}"));
            save_blocks(path, &blocks)?;
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn gone(path: &Path) -> io::Result<Vec<GoneRow>> {
    let mut found = vec![];
    for (marker, _) in read_blocks(path)? {
        if let Some(cap) = MARKER.captures(&marker)
            && let Some(tag) = GONE_TAG.captures(&cap[1])
        {
            let (h, w) = cap.get(4).and_then(|s| s.as_str().trim().split_once('x')).and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))).unwrap_or((1, 1));
            found.push((tag[2].parse().unwrap_or(0), tag[1].to_owned(), (cap[2].parse().unwrap_or(0), cap[3].parse().unwrap_or(0), h, w)));
        }
    }
    found.sort_by_key(|r| r.0);
    Ok(found)
}

pub fn bring_back(path: &Path) -> io::Result<bool> {
    let left = gone(path)?;
    let Some((when, _, _)) = left.last() else { return Ok(false) };
    let mut blocks = read_blocks(path)?;
    let needle = format!("@{when} ");
    for (marker, _) in &mut blocks {
        if marker.starts_with("===== gone-") && marker.contains(&needle) {
            *marker = retag(marker, "hand");
        }
    }
    save_blocks(path, &blocks)?;
    Ok(true)
}
