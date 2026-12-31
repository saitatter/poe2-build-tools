// SPDX-License-Identifier: AGPL-3.0-only
//! Sort collected items: equip, craft and sell, sell (with an approximate price), keep as a crafting base, salvage or disenchant.
use crate::{
    estimates,
    items::{Item, bare, parse},
    store,
    trade::{
        Error, Market, Price, Result, category,
        combos::{self, Book},
        history::History,
        price_item, rolls, sales, searched,
        uses::{UseInfo, Uses},
        worth::{self as learned, Grade},
    },
    util::general,
};
use regex::Regex;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::LazyLock,
};

pub const ORDER: [&str; 8] = ["EQUIP", "CRAFT", "SELL", "CHECK", "BASE", "SALVAGE", "DISENCHANT", "KEEP"];
pub const PROGRESS: &str = "PROGRESS ";
const BASE_CLASSES: [&str; 10] = ["Bows", "Quivers", "Helmets", "Body Armours", "Gloves", "Boots", "Rings", "Amulets", "Belts", "Jewels"];
const MIN_BASE_ILVL: u32 = 75;
const FEW: u64 = 10;
const APART: f64 = 10.0;
const CHEAP: f64 = 2.0;
const ARMOUR: [&str; 4] = ["Helmets", "Body Armours", "Gloves", "Boots"];
const WEAPONS_MARTIAL: [&str; 7] = ["Bows", "Crossbows", "Quarterstaves", "Spears", "One Hand Maces", "Two Hand Maces", "Talismans"];
const WEAPONS_CASTER: [&str; 3] = ["Wands", "Staves", "Sceptres"];

static ASKED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^~\S+ ([\d.]+)(?:/([\d.]+))? (\S+)").unwrap());

#[derive(Debug, Clone)]
pub struct Upgrade {
    pub slot: String,
    pub dps: f64,
    pub ehp: f64,
    pub replaced: String,
    pub warnings: String,
    pub level: u32,
    pub character: u32,
}

#[derive(Debug, Clone)]
pub struct Verdict {
    pub verdict: String,
    pub why: String,
    pub worth: Option<f64>,
    pub price: Option<Price>,
}

pub fn details_of(path: &Path, open: &Path, tabs_dir: &Path, default_details: &Path) -> PathBuf {
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let open_abs = std::path::absolute(open).unwrap_or_else(|_| open.to_path_buf());
    if abs == open_abs {
        return default_details.to_path_buf();
    }
    let stem = abs.with_extension("");
    let tabs_abs = std::path::absolute(tabs_dir).unwrap_or_else(|_| tabs_dir.to_path_buf());
    if abs.parent() == Some(tabs_abs.as_path()) { stem } else { PathBuf::from(format!("{}.prices", stem.display())) }
}

pub fn amount(divine: f64, value: f64) -> String {
    if divine > 0.0 && value >= divine {
        format!("{:.1} div", value / divine)
    } else if value < 10.0 {
        format!("{} ex", general(value, 2))
    } else {
        format!("{value:.0} ex")
    }
}

pub fn crafting_base(item: &Item) -> bool {
    if category(&item.class).is_none() || item.corrupted || item.unidentified {
        return false;
    }
    if item.rarity == "Normal" {
        return price_item::exceptional(item) || item.ilvl >= 80;
    }
    !item.fractured.is_empty() && ["Magic", "Rare"].contains(&item.rarity.as_str())
}

pub fn urgency(item: &Item) -> u8 {
    if !item.fractured.is_empty() || price_item::exceptional(item) {
        0
    } else if ["Rare", "Unique"].contains(&item.rarity.as_str()) {
        1
    } else if item.rarity == "Magic" {
        2
    } else {
        3
    }
}

pub fn asked(market: Option<&mut Market>, item: &Item) -> Option<f64> {
    let cap = ASKED.captures(&item.note)?;
    let num: f64 = cap[1].parse().ok()?;
    let den: f64 = cap.get(2).and_then(|m| m.as_str().parse().ok()).unwrap_or(1.0);
    if den == 0.0 {
        return None;
    }
    let rate = market?.rate(&cap[3]).ok()??;
    Some(num / den * rate)
}

pub fn worth_pricing(item: &Item) -> bool {
    if item.rarity == "Unique" {
        return true;
    }
    if ["Tablet", "Tablets", "Charms"].contains(&item.class.as_str()) {
        return !item.mods.is_empty() && ["Magic", "Rare"].contains(&item.rarity.as_str());
    }
    category(&item.class).is_some()
        && (item.rarity == "Rare"
            || (item.rarity == "Magic" && if item.class == "Jewels" { !item.mods.is_empty() } else { item.mods.len() >= 2 && item.ilvl >= MIN_BASE_ILVL }))
}

pub fn saved(market: &Market, item: &Item) -> bool {
    (!worth_pricing(item) || market.remembers(&Market::gear_key(item))) && (!crafting_base(item) || market.remembers(&price_item::base_key(item)))
}

pub fn promise(market: &mut Market, book: &Book, history: &History, item: &Item, grade: Option<&Grade>, looks: Option<f64>) -> f64 {
    if item.unidentified {
        return 0.0;
    }
    let now = market.site.clock.now();
    let u = urgency(item);
    let mut guesses = if let (Some(known), None) = (grade, looks)
        && u != 0
    {
        vec![known.typical]
    } else {
        vec![match (looks, u) {
            (Some(l), 1..=3) => l / estimates::PER_PRICE,
            _ => [20.0, 4.0, 1.0, 0.0][u as usize],
        }]
    };
    guesses.push(asked(Some(market), item).unwrap_or(0.0));
    if item.rarity == "Unique"
        && let Ok(Some(p)) = market.unique(item)
        && let Some(typ) = p.typical
    {
        guesses.push(typ);
    }
    guesses.push(combos::promise(book, item, now));
    if let Some(known) = grade {
        guesses.push(known.typical);
        return guesses.into_iter().fold(0.0_f64, f64::max);
    }
    if looks.is_some() {
        return guesses.into_iter().fold(0.0_f64, f64::max);
    }
    guesses.push(history.like(item).unwrap_or(0.0));
    let best = rolls::best_rolls(&item.class, &market.pob);
    let low = rolls::weak(item, &best);
    let good = item.mods.iter().filter(|m| !low.contains(*m)).count() as f64;
    guesses.into_iter().fold(0.0_f64, f64::max) + 0.5 * good
}

pub fn breakdown(market: Option<&mut Market>, item: &Item) -> Option<(&'static str, String)> {
    if category(&item.class).is_none() || item.class == "Jewels" {
        return None;
    }
    let mut salvage = vec![];
    if item.sockets > 0 {
        let worth = market.and_then(|m| m.rate("artificer's orb").ok().flatten()).map(|v| v / 10.0);
        let tail = worth.filter(|&w| w > 0.0).map_or(String::new(), |w| format!(" (~{} ex each)", general(w, 2)));
        salvage.push(format!("Artificer's Shard{tail}"));
    }
    if item.quality > 0 {
        let orb = if WEAPONS_MARTIAL.contains(&item.class.as_str()) {
            "Blacksmith's Whetstone"
        } else if WEAPONS_CASTER.contains(&item.class.as_str()) {
            "Arcanist's Etcher"
        } else {
            "Armourer's Scrap"
        };
        salvage.push(orb.into());
    }
    if !salvage.is_empty() {
        return Some(("SALVAGE", format!("at the Salvage Bench: {}", salvage.join(", "))));
    }
    if ["Magic", "Rare"].contains(&item.rarity.as_str()) {
        let shard = if item.rarity == "Magic" { "Transmutation" } else { "Regal" };
        return Some(("DISENCHANT", format!("at the caster vendor: {shard} Shard")));
    }
    None
}

pub fn judge(market: &mut Market, item: &Item, upgrade: Option<&Upgrade>, min_sell: f64, price_it: bool, known: Option<Price>) -> Result<Verdict> {
    let mut notes = vec![];
    if let Some(up) = upgrade {
        let gain = format!("{} instead of {}: DPS {:+.0}%, EHP {:+.0}%", up.slot, up.replaced, up.dps, up.ehp);
        let better = (up.dps >= 2.0 && up.ehp >= -3.0) || (up.ehp >= 5.0 && up.dps >= -1.0);
        if better && up.warnings.is_empty() && up.level <= up.character {
            return Ok(Verdict { verdict: "EQUIP".into(), why: gain, worth: None, price: None });
        }
        if up.dps >= 5.0 || up.ehp >= 10.0 {
            let warn = if up.warnings.is_empty() { String::new() } else { format!("; {}", up.warnings) };
            let lvl = if up.level > up.character { format!("; needs level {}", up.level) } else { String::new() };
            notes.push(format!("possible upgrade ({gain}{warn}{lvl})"));
        }
    }
    if item.unidentified {
        return Ok(Verdict { verdict: "CHECK".into(), why: "unidentified: identify it first".into(), worth: None, price: None });
    }
    if price_it
        && searched(&item.class).is_none()
        && item.rarity != "Unique"
        && let Some(stack) = market.stackable(item)?
    {
        let div = market.divine().ok().flatten().unwrap_or(0.0);
        let each_str = if item.stack > 1 { format!(" ({} x {})", item.stack, amount(div, stack.each)) } else { String::new() };
        let text = format!("{}{each_str} [{}]", amount(div, stack.total), stack.source);
        let verdict = if stack.total >= min_sell { "SELL" } else { "KEEP" };
        return Ok(Verdict { verdict: verdict.into(), why: text, worth: Some(stack.total), price: None });
    }
    let mut price = known.clone();
    if price.is_none() && price_it && worth_pricing(item) {
        price = market.gear(item)?;
    }
    if price_it
        && crafting_base(item)
        && let Some(base_price) = price_item::as_base(market, item)?
        && base_price.typical.unwrap_or(0.0) > price.as_ref().and_then(|p| p.typical).unwrap_or(0.0)
    {
        price = Some(base_price);
    }
    let base = ["Normal", "Magic"].contains(&item.rarity.as_str())
        && BASE_CLASSES.contains(&item.class.as_str())
        && item.ilvl >= MIN_BASE_ILVL
        && !item.corrupted
        && (!ARMOUR.contains(&item.class.as_str()) || item.evasion);
    let destroy = breakdown(if price_it { Some(market) } else { None }, item);
    if let Some(k) = &known
        && k.history.as_deref() == Some("cheap")
        && k.typical.is_some_and(|t| t < min_sell)
    {
        let mut all = vec![format!("probably worth little, not searched: {}", k.how)];
        all.extend(notes);
        return Ok(Verdict { verdict: "KEEP".into(), why: all.join("; "), worth: k.typical, price });
    }
    if price.is_none() && (worth_pricing(item) || crafting_base(item)) {
        let mut msg = "no price: check before destroying it".to_owned();
        if let Some((_, how)) = &destroy {
            msg.push_str(&format!("; if it is weak, {how}"));
        }
        notes.push(msg);
        return Ok(Verdict { verdict: "CHECK".into(), why: notes.join("; "), worth: None, price: None });
    }
    if let Some(p) = &price
        && let Some(typical) = p.typical
    {
        let div = market.divine().ok().flatten().unwrap_or(0.0);
        let low = p.low.unwrap_or(typical);
        let matches_str = p.matches.map_or(String::new(), |m| format!("{m} listings, "));
        let text = format!("~{} (from {}; {matches_str}{})", amount(div, typical), amount(div, low), p.how);
        if typical >= min_sell {
            let mut all = vec![text];
            all.extend(notes);
            if let Some(m) = p.matches {
                if m < 4 {
                    return Ok(Verdict { verdict: "CHECK".into(), why: format!("few comparable listings: {}", all.join("; ")), worth: Some(typical), price });
                }
                if m < FEW && p.high.unwrap_or(0.0) >= APART * typical {
                    return Ok(Verdict {
                        verdict: "CHECK".into(),
                        why: format!("few comparable listings, and they differ up to {}: {}", amount(div, p.high.unwrap_or(0.0)), all.join("; ")),
                        worth: Some(typical),
                        price,
                    });
                }
            }
            return Ok(Verdict { verdict: "SELL".into(), why: all.join("; "), worth: Some(typical), price });
        }
        notes.push(format!("on trade only {text}"));
        let mine = if price_it || !item.note.is_empty() { asked(Some(market), item) } else { None };
        if let Some(mine) = mine
            && mine >= min_sell.max(3.0 * typical)
        {
            let mut all = vec![format!("you ask {} for it, much more than similar ones: look before destroying it", amount(div, mine))];
            all.extend(notes);
            return Ok(Verdict { verdict: "CHECK".into(), why: all.join("; "), worth: Some(typical), price });
        }
    } else if let Some(p) = &price {
        let mut all = vec![format!("no comparable listing ({})", p.how)];
        all.extend(notes);
        return Ok(Verdict { verdict: "CHECK".into(), why: all.join("; "), worth: None, price });
    }
    if notes.first().is_some_and(|n| n.starts_with("possible upgrade")) {
        return Ok(Verdict { verdict: "CHECK".into(), why: notes.join("; "), worth: None, price });
    }
    if base {
        let mut all = vec![format!("ilvl {}, {}", item.ilvl, item.base)];
        all.extend(notes);
        return Ok(Verdict { verdict: "BASE".into(), why: all.join("; "), worth: None, price });
    }
    if destroy.is_some() && price.as_ref().is_some_and(|p| p.history.is_some()) {
        let mut all = vec!["worth little if it is like that other item; search it before destroying it".to_owned()];
        all.extend(notes);
        let worth = price.as_ref().and_then(|p| p.typical);
        return Ok(Verdict { verdict: "KEEP".into(), why: all.join("; "), worth, price });
    }
    if let Some((verdict, how)) = destroy {
        let mut all = vec![how];
        all.extend(notes);
        return Ok(Verdict { verdict: verdict.into(), why: all.join("; "), worth: None, price });
    }
    if price.is_none() && item.rarity == "Normal" && searched(&item.class).is_some() && !item.text.contains("(enchant)") {
        let mut all = vec!["a plain base without modifiers: worth no more than its base".to_owned()];
        all.extend(notes);
        return Ok(Verdict { verdict: "KEEP".into(), why: all.join("; "), worth: None, price: None });
    }
    if price.is_none() {
        let fallback = if item.class.is_empty() { "this item" } else { &item.class };
        let why = if notes.is_empty() { format!("no price or rule for {fallback}: look at it yourself") } else { notes.join("; ") };
        return Ok(Verdict { verdict: "CHECK".into(), why, worth: None, price: None });
    }
    Ok(Verdict { verdict: "KEEP".into(), why: notes.join("; "), worth: None, price })
}

#[allow(clippy::too_many_arguments)]
pub fn detail(
    market: Option<&mut Market>,
    book: Option<&Book>,
    item: &Item,
    price: Option<&Price>,
    worth: Option<f64>,
    verdict: Option<&str>,
    why: &str,
    craft: Option<Value>,
    _sells_at: f64,
    grade: Option<&Grade>,
    uses: &[UseInfo],
    now: f64,
) -> Value {
    let near = !item.corrupted && !item.unidentified && ["Normal", "Magic", "Rare"].contains(&item.rarity.as_str());
    let closest = if let (true, Some(book)) = (near, book) { combos::closest(book, item, worth, 3, now) } else { vec![] };
    json!({
        "text": item.text, "title": item.title, "class": item.class, "rarity": item.rarity,
        "ilvl": item.ilvl, "corrupted": item.corrupted, "unidentified": item.unidentified,
        "verdict": verdict, "why": why, "worth": worth, "price": price, "craft": craft,
        "listed": asked(market, item), "grade": grade, "uses": uses, "closest": closest,
    })
}

pub fn table(divine: f64, rows: &[(&str, &str, Option<f64>, &str, &str)]) -> Vec<String> {
    let cell = |text: &str| text.replace('|', "/");
    let mut lines = vec!["| Do | Item | Sells for | Craft first | Details |".into(), "|---|---|---|---|---|".into()];
    for (verdict, title, worth, extra, why) in rows {
        let w = worth.map_or_else(|| "?".into(), |v| format!("~{}", amount(divine, v)));
        lines.push(format!("| {} | {} | {} | {} | {} |", cell(verdict), cell(title), cell(&w), cell(extra), cell(why)));
    }
    lines
}

pub struct TriageOptions<'a> {
    pub min_sell: f64,
    pub prices: bool,
    pub max_searched: Option<usize>,
    pub save: bool,
    pub reuse: bool,
    pub details_files: Option<Vec<PathBuf>>,
    pub only_new: bool,
    pub progress: Option<&'a mut dyn FnMut(Value)>,
}

impl Default for TriageOptions<'_> {
    fn default() -> Self {
        TriageOptions { min_sell: 2.0, prices: true, max_searched: None, save: true, reuse: true, details_files: None, only_new: false, progress: None }
    }
}

pub fn triage(texts: &[String], market: &mut Market, mut opts: TriageOptions) -> Result<String> {
    let items: Vec<Item> = texts.iter().map(|t| parse(t)).collect();
    let default_file = market.site.data.join("triage_items");
    let files: Vec<PathBuf> = opts.details_files.unwrap_or_else(|| vec![default_file; items.len()]);
    let unique_files: Vec<PathBuf> = {
        let mut seen = HashSet::new();
        files.iter().filter(|p| seen.insert((*p).clone())).cloned().collect()
    };
    let mut old: HashMap<String, Value> = HashMap::new();
    if opts.save && opts.prices {
        for path in &unique_files {
            if let Ok(saved) = store::load(path) {
                for d in saved["items"].as_array().into_iter().flatten() {
                    if let Some(t) = d["text"].as_str() {
                        old.insert(bare(t), d.clone());
                    }
                }
            }
        }
    }
    let todo: Vec<usize> = (0..items.len()).filter(|&n| !(opts.only_new && old.get(&bare(&items[n].text)).and_then(|d| d["state"].as_str()) == Some("done"))).collect();
    let book = Book::load(&market.site.data, &market.league)?;
    let mut history = History::new(&market.site.data, &market.league, market.site.clock.now())?;
    if opts.prices {
        market.skim = true;
    }
    let weights = if opts.prices { learned::model(market).ok().flatten() } else { None };
    let grades: Vec<Option<Grade>> = items.iter().map(|item| learned::judge(weights.as_ref(), item)).collect();
    let mut uses_finder = Uses::new();

    let mut needy = vec![];
    for &n in &todo {
        let item = &items[n];
        if opts.prices && !item.unidentified && (worth_pricing(item) || crafting_base(item)) && !saved(market, item) {
            needy.push(n);
        }
    }
    let mut known: HashMap<usize, Price> = HashMap::new();
    if opts.prices && opts.reuse {
        let now = market.site.clock.now();
        let divine = market.divine().ok().flatten();
        for &n in &needy {
            let item = &items[n];
            if worth_pricing(item) && !crafting_base(item) {
                let Some(guess) = history.estimate(item) else { continue };
                if guess.history.as_deref() == Some("cheap") && grades[n].as_ref().is_some_and(|g| g.typical / g.within >= CHEAP) {
                    continue;
                }
                if !(guess.history.as_deref() == Some("cheap") && combos::chance(&book, item, guess.typical, 30.0, divine, now).is_some()) {
                    known.insert(n, guess);
                }
            }
        }
    }
    let needy: Vec<usize> = needy.into_iter().filter(|n| !known.contains_key(n)).collect();
    let (needy_looks, unasked) = if !needy.is_empty() {
        let needy_items: Vec<Item> = needy.iter().map(|&n| items[n].clone()).collect();
        estimates::of(&market.site.data, &needy_items, &market.league)
    } else {
        (HashMap::new(), None)
    };
    let looks: HashMap<usize, f64> = needy_looks.into_iter().map(|(pos, price)| (needy[pos], price)).collect();
    let mut hope: HashMap<usize, f64> = HashMap::new();
    for &n in &needy {
        hope.insert(n, promise(market, &book, &history, &items[n], grades[n].as_ref(), looks.get(&n).copied()));
    }
    let likely: HashSet<usize> = if !looks.is_empty() {
        looks.iter().filter(|&(&n, &price)| price < estimates::CHEAP && hope[&n] < estimates::CHEAP / estimates::PER_PRICE).map(|(&n, _)| n).collect()
    } else {
        needy.iter().copied().filter(|&n| grades[n].is_some() && hope[&n] < CHEAP).collect()
    };
    let mut by_hope = needy.clone();
    by_hope.sort_by(|a, b| hope[b].total_cmp(&hope[a]));
    if let Some(max) = opts.max_searched {
        by_hope.truncate(max);
    }
    let asked_set: HashSet<usize> = by_hope.into_iter().collect();
    let mut order = todo.clone();
    order.sort_by(|a, b| {
        hope.contains_key(a)
            .cmp(&hope.contains_key(b))
            .then_with(|| hope.get(b).copied().unwrap_or(0.0).total_cmp(&hope.get(a).copied().unwrap_or(0.0)))
            .then_with(|| urgency(&items[*a]).cmp(&urgency(&items[*b])))
    });

    type RowInfo = (String, f64, String, String, Option<f64>, String);
    let mut rows: HashMap<usize, RowInfo> = HashMap::new();
    let mut details_map: HashMap<usize, Value> = HashMap::new();
    let mut problem: Option<String> = None;
    let todo_set: HashSet<usize> = todo.iter().copied().collect();

    let write_files = |market: &mut Market,
                       rows: &HashMap<usize, RowInfo>,
                       details_map: &HashMap<usize, Value>,
                       problem: &Option<String>,
                       current: Option<usize>,
                       only: Option<&HashSet<PathBuf>>| {
        if !(opts.save && opts.prices) {
            return;
        }
        let rates = match (market.divine(), market.rate("chaos")) {
            (Ok(Some(d)), Ok(Some(c))) => json!({"divine": d, "chaos": c}),
            (Ok(Some(d)), _) => json!({"divine": d}),
            _ => json!({}),
        };
        let now = market.site.clock.now();
        let mut listed: HashMap<PathBuf, Vec<Value>> = unique_files.iter().filter(|p| only.is_none_or(|o| o.contains(*p))).map(|p| (p.clone(), vec![])).collect();
        let mut left: HashMap<PathBuf, usize> = unique_files.iter().map(|p| (p.clone(), 0)).collect();
        for (n, item) in items.iter().enumerate() {
            let file = &files[n];
            if todo_set.contains(&n) && rows.get(&n).is_none_or(|r| r.5 != "done") {
                *left.entry(file.clone()).or_insert(0) += 1;
            }
            let Some(bucket) = listed.get_mut(file) else { continue };
            let state = if let Some(r) = rows.get(&n) {
                r.5.as_str()
            } else if !todo_set.contains(&n) {
                "done"
            } else if current == Some(n) {
                "working"
            } else {
                "waiting"
            };
            let mut entry = details_map
                .get(&n)
                .or_else(|| old.get(&bare(&item.text)))
                .cloned()
                .unwrap_or_else(|| detail(None, None, item, None, None, None, "", None, 1.0, grades[n].as_ref(), &[], now));
            entry["state"] = json!(state);
            entry["likely"] = if likely.contains(&n) && state != "done" { json!("cheap") } else { Value::Null };
            bucket.push(entry);
        }
        for (path, entries) in listed {
            let _ = store::save(&path, &json!({"time": now, "rates": rates, "problem": problem, "left": left[&path], "items": entries}));
        }
    };

    if opts.progress.is_some() && (unique_files.len() > 1 || !likely.is_empty()) {
        write_files(market, &rows, &details_map, &problem, None, None);
    }

    let mut before: Option<PathBuf> = None;
    for (count, &n) in order.iter().enumerate() {
        if let Some(cb) = opts.progress.as_deref_mut() {
            let mut only = HashSet::new();
            only.insert(files[n].clone());
            if let Some(prev) = &before {
                only.insert(prev.clone());
            }
            write_files(market, &rows, &details_map, &problem, Some(n), Some(&only));
            before = Some(files[n].clone());
            let searches = order[count..].iter().filter(|m| needy.contains(m)).count();
            let cheap = order[count..].iter().filter(|m| needy.contains(m)).all(|m| likely.contains(m));
            cb(json!({"phase": "pricing", "item": items[n].title, "done": count, "total": order.len(), "searches": searches, "saved": known.len(), "cheap": cheap}));
        }
        let price_it = opts.prices && (!needy.contains(&n) || (problem.is_none() && asked_set.contains(&n)));
        let base_state = if opts.prices && needy.contains(&n) && !price_it { "waiting" } else { "done" };
        let (mut verdict, mut why, value, price, state) = loop {
            match judge(market, &items[n], None, opts.min_sell, price_it, known.get(&n).cloned()) {
                Ok(v) => break (v.verdict, v.why, v.worth, v.price, base_state.to_owned()),
                Err(Error::Limited { wait, .. }) if opts.progress.is_some() => {
                    if let Some(cb) = opts.progress.as_deref_mut() {
                        cb(json!({"phase": "limit", "wait": wait}));
                    }
                    market.site.clock.sleep(wait + 1.0);
                }
                Err(err) => {
                    if opts.progress.is_none() || matches!(err, Error::Limited { .. }) {
                        problem = Some(err.to_string());
                    }
                    break ("CHECK".into(), format!("no price: {err}"), None, None, "failed".into());
                }
            }
        };
        let now = market.site.clock.now();
        let divine = market.divine().ok().flatten();
        if opts.prices
            && verdict != "EQUIP"
            && (verdict != "KEEP" || known.contains_key(&n))
            && let Some((note, _)) = combos::chance(&book, &items[n], value, 30.0, divine, now)
        {
            why = if why.is_empty() { note } else { format!("{why}; {note}") };
            if ["SALVAGE", "DISENCHANT", "BASE", "KEEP"].contains(&verdict.as_str()) {
                verdict = "CHECK".into();
            }
        }
        if !items[n].note.is_empty() {
            let tail = items[n].note.split_once(' ').map_or(items[n].note.as_str(), |(_, rest)| rest);
            why.push_str(&format!("; listed now for {tail}"));
        }
        if opts.prices && !known.contains_key(&n) {
            history.record(&items[n], price.as_ref());
            let _ = history.save();
        }
        let worth = price.as_ref().and_then(|p| p.typical).or_else(|| (["SELL", "CRAFT"].contains(&verdict.as_str())).then_some(value).flatten());
        let mut key = -value.unwrap_or(0.0);
        let item_uses = if opts.prices { uses_finder.of(market, &items[n], worth, problem.is_none()) } else { vec![] };
        if !item_uses.is_empty() {
            let extra: Vec<&str> = item_uses.iter().map(|u| u.says.trim_end_matches('.')).collect();
            if why.is_empty() {
                why = extra.join("; ");
            } else {
                why.push_str("; ");
                why.push_str(&extra.join("; "));
            }
            if ["KEEP", "SALVAGE", "DISENCHANT"].contains(&verdict.as_str()) && item_uses.iter().any(|u| u.warning || u.value.unwrap_or(0.0) >= opts.min_sell) {
                verdict = "CHECK".into();
                key = -item_uses.iter().filter_map(|u| u.value).fold(0.0_f64, f64::max);
            }
        }
        rows.insert(n, (verdict.clone(), key, items[n].title.clone(), why.clone(), worth, state));
        if opts.prices {
            let d = detail(Some(market), Some(&book), &items[n], price.as_ref(), worth, Some(&verdict), &why, None, 1.0, grades[n].as_ref(), &item_uses, now);
            details_map.insert(n, d);
        }
    }
    if let Some(cb) = opts.progress.as_deref_mut() {
        cb(json!({"phase": "done", "done": order.len(), "total": order.len()}));
    }
    if opts.prices
        && opts.save
        && let Ok(mut ledger) = sales::Ledger::of(market)
    {
        let pairs: Vec<(Item, Option<f64>)> = items.iter().enumerate().map(|(n, item)| (item.clone(), rows.get(&n).and_then(|r| r.4))).collect();
        let _ = ledger.record(market, &pairs);
    }
    if !items.is_empty() {
        write_files(market, &rows, &details_map, &problem, None, None);
    }

    let mut ranked: Vec<_> = rows.into_iter().collect();
    ranked.sort_by_key(|(n, _)| *n);
    let mut lines = vec![format!("# Item triage ({})", ranked.len())];
    if opts.prices {
        match market.divine() {
            Ok(Some(div)) => lines.push(format!("League {}. 1 divine = {div:.0} exalted. Prices are what sellers ask, not confirmed sales.", market.league)),
            Ok(None) => {}
            Err(err) => problem = Some(err.to_string()),
        }
    }
    for verdict in ORDER {
        let mut group: Vec<_> = ranked.iter().filter(|(_, r)| r.0 == verdict).map(|(_, r)| r).collect();
        group.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.2.cmp(&b.2)).then(a.3.cmp(&b.3)));
        if !group.is_empty() {
            lines.push(format!("\n## {verdict} ({})", group.len()));
            for r in group {
                lines.push(format!("- **{}** - {}", r.2, r.3));
            }
        }
    }
    lines.push("\nThe salvage/disenchant rules come from a Dec 2024 guide: check in game whether they changed. Uniques have no destroy rule here.".into());
    if needy.len() > asked_set.len() {
        lines.push(format!("{} items were not priced yet: call this again, the prices found so far are kept.", needy.len() - asked_set.len()));
    }
    if !known.is_empty() {
        lines.push(format!("{} items took their price from the history instead of a search.", known.len()));
    }
    if let Some(reason) = &unasked {
        lines.push(format!("The order is the one without estimates: {reason}"));
    }
    if let Some(p) = &problem {
        lines.push(format!("Prices stopped: {p}"));
    }
    Ok(lines.join("\n"))
}
