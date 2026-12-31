// SPDX-License-Identifier: AGPL-3.0-only
//! Which modifiers of an item make its price: how good each roll is, and what a similar item has to have.
//!
//! The best roll of a modifier on a kind of item is read from Path of Building's data file, without starting its engine.
use super::{Market, Result, market::Filter};
use crate::{items::Item, util::round};
use regex::Regex;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
};

/// A roll under this share of the best one adds next to nothing to the price.
const WEAK: f64 = 0.4;

macro_rules! pattern {
    ($name:ident, $text:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).unwrap());
    };
}
// buyers search for these first; an item without them is another item
pattern!(KEY, r"(?i)to level of all|movement speed|to spirit$|additional arrow");
pattern!(WHOLE, r"(?i)to level of all|additional arrow"); // one less is a different price
pattern!(RANGE, r"\(\d+(?:\.\d+)?-(\d+(?:\.\d+)?)\)|(\d+(?:\.\d+)?)");
pattern!(LINE, r#"type = "(?:Prefix|Suffix)", affix = "[^"]*", (.*?), statOrder = .*?weightKey = \{(.*?)\}, weightVal = \{(.*?)\}"#);
pattern!(QUOTED, r#""([^"]*)""#);
pattern!(DIGITS, r"\d+");

/// What Path of Building calls a kind of item.
pub fn tags(class: &str) -> Option<&'static [&'static str]> {
    Some(match class {
        "Gloves" => &["gloves", "armour"],
        "Boots" => &["boots", "armour"],
        "Helmets" => &["helmet", "armour"],
        "Body Armours" => &["body_armour", "armour"],
        "Rings" => &["ring"],
        "Amulets" => &["amulet"],
        "Belts" => &["belt"],
        "Quivers" => &["quiver"],
        "Bows" => &["bow", "ranged", "two_hand_weapon", "weapon"],
        "Crossbows" => &["crossbow", "ranged", "two_hand_weapon", "weapon"],
        "Quarterstaves" => &["warstaff", "two_hand_weapon", "weapon"],
        "Two Hand Maces" => &["mace", "two_hand_weapon", "weapon"],
        "Staves" => &["staff"],
        "Wands" => &["wand"],
        "Sceptres" => &["sceptre"],
        "Spears" => &["spear", "one_hand_weapon", "weapon"],
        "One Hand Maces" => &["mace", "one_hand_weapon", "weapon"],
        _ => return None,
    })
}

/// A modifier with # for its numbers and ranges.
pub fn template(text: &str) -> String {
    RANGE.replace_all(text, "#").replace("+#", "#").trim().to_lowercase()
}

/// The best roll of "Adds (5-8) to (10-15) ...", as one number like the trade site's.
pub fn highest(text: &str) -> Option<f64> {
    let found: Vec<f64> = RANGE.captures_iter(text).filter_map(|c| c.get(1).or(c.get(2))?.as_str().parse().ok()).take(2).collect();
    (!found.is_empty()).then(|| found.iter().sum::<f64>() / found.len() as f64)
}

/// Whether a modifier with these weights can be on an item with these tags.
pub fn rolls_on(tags: &[&str], keys: &[&str], weights: &[f64]) -> bool {
    for (key, &weight) in keys.iter().zip(weights) {
        if tags.contains(key) || *key == "default" {
            return weight > 0.0;
        }
        if weight > 0.0 && tags.contains(&"armour") && key.ends_with("_armour") && *key != "body_armour" {
            return true; // which defence the base has is not known here
        }
    }
    false
}

/// {modifier with # for numbers: best roll}
pub type Best = HashMap<String, f64>;

/// The best rolls on this class of item; none without Path of Building or for an unknown class.
pub fn best_rolls(class: &str, pob: &Path) -> Arc<Best> {
    type Read = HashMap<(String, PathBuf), Arc<Best>>;
    static READ: LazyLock<Mutex<Read>> = LazyLock::new(Mutex::default);
    let mut read = READ.lock().unwrap_or_else(|broken| broken.into_inner());
    read.entry((class.into(), pob.into())).or_insert_with(|| Arc::new(read_best(class, pob).unwrap_or_default())).clone()
}

fn read_best(class: &str, pob: &Path) -> Option<Best> {
    let (tags, mut best) = (tags(class)?, Best::new());
    let text = fs::read_to_string(pob.join("Data").join("ModItem.lua")).ok()?;
    for found in LINE.captures_iter(&text) {
        let quoted = |n: usize| QUOTED.captures_iter(found.get(n).map_or("", |m| m.as_str())).map(|c| c.get(1).map_or("", |m| m.as_str())).collect::<Vec<_>>();
        let weights: Vec<f64> = DIGITS.find_iter(&found[3]).filter_map(|w| w.as_str().parse().ok()).collect();
        if let ([line], true) = (&quoted(1)[..], rolls_on(tags, &quoted(2), &weights))
            && let Some(value) = highest(line).filter(|&value| value != 0.0)
        {
            let known = best.entry(template(line)).or_default();
            *known = known.max(value);
        }
    }
    Some(best)
}

/// The modifiers of the item that rolled too low to matter. One that is not in the data counts as good.
pub fn weak(item: &Item, best: &Best) -> Vec<String> {
    item.mods.iter().filter(|text| highest(text).unwrap_or(0.0) < WEAK * best.get(&template(text)).unwrap_or(&0.0)).cloned().collect()
}

/// A search for similar items.
#[derive(Debug, Clone)]
pub struct Step {
    /// What it asks for, in words.
    pub how: String,
    /// The stat groups for the trade site.
    pub stats: Vec<Value>,
}

/// (the searches, closest first; the modifiers that cannot be searched). Every step leaves out more of what matters less: first the weak
/// rolls, then one good modifier, then two. The key modifiers are always asked for.
pub fn similar(market: &mut Market, item: &Item, share: f64, best: &Best) -> Result<(Vec<Step>, Vec<String>)> {
    let (found, unknown) = market.filters(&item.class, &item.mods)?;
    let low = weak(item, best);
    let keys: Vec<String> = item.mods.iter().filter(|text| KEY.is_match(text) && !low.contains(text)).cloned().collect();
    let mut ids = |some: &[String]| -> Result<HashSet<String>> { Ok(market.filters(&item.class, some)?.0.into_iter().map(|(id, _)| id).collect()) };
    let (key, little) = (ids(&keys)?, ids(&low)?);
    let whole = ids(&keys.iter().filter(|text| WHOLE.is_match(text)).cloned().collect::<Vec<_>>())?;
    let least = |stats: &[&Filter], part: f64| -> Vec<Value> {
        stats
            .iter()
            .map(|(id, value)| {
                let bound = match value.map(|v| if whole.contains(id) { v } else { round(v * part, 2) }) {
                    None => json!({}),
                    Some(at) if at > 0.0 => json!({"min": at}),
                    Some(at) => json!({"max": at}),
                };
                json!({"id": id, "value": bound})
            })
            .collect()
    };
    let every: Vec<&Filter> = found.iter().collect();
    let (needed, others): (Vec<&Filter>, Vec<&Filter>) = found.iter().partition(|(id, value)| value.is_none() || key.contains(id));
    let good: Vec<&Filter> = others.into_iter().filter(|(id, _)| !little.contains(id)).collect();
    let percent = (share * 100.0) as u32;
    let mut steps = vec![Step { how: "all modifiers, rolls at 85% or more".into(), stats: vec![json!({"type": "and", "filters": least(&every, 0.85)})] }];
    if !little.is_empty() && !(good.is_empty() && needed.is_empty()) {
        let how = format!("the {} modifiers that matter, rolls at {percent}% or more", good.len() + needed.len());
        steps.push(Step { how, stats: vec![json!({"type": "and", "filters": least(&[&needed[..], &good].concat(), share)})] });
    }
    for (missing, name) in [(1, "one"), (2, "two")] {
        if good.len() >= missing + if needed.is_empty() { 2 } else { 1 } {
            let with = if keys.is_empty() { String::new() } else { format!(" (always with: {})", keys.join("; ")) };
            let how = format!("all but {name} of the modifiers that matter{with}, rolls at {percent}% or more");
            steps.push(Step {
                how,
                stats: vec![
                    json!({"type": "and", "filters": least(&needed, share)}),
                    json!({"type": "count", "value": {"min": good.len() - missing}, "filters": least(&good, share)}),
                ],
            });
        }
    }
    Ok((steps, unknown))
}
