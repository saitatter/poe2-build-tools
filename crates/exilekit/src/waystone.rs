// SPDX-License-Identifier: AGPL-3.0-only
//! The words to paste in the search box of the stash so that the game lights up the wanted waystones. Nothing is sent to the game.
//!
//! The search takes terms in quotes that all have to be found; a term is a regular expression, | is "or" and a leading ! is "not".
use serde_json::{Map, Value, json};
use std::collections::HashMap;

/// Characters the search box takes.
pub const LIMIT: usize = 250;
/// A shorter piece of a line could also be in the made up name of a rare waystone.
const SHORTEST: usize = 5;

pub struct Total {
    pub key: &'static str,
    pub name: &'static str,
    /// A piece of its line at the top of the item.
    piece: &'static str,
    /// The filter of the trade site; two are named there after what they once were.
    on_site: Option<&'static str>,
}

const fn total(key: &'static str, name: &'static str, piece: &'static str, on_site: Option<&'static str>) -> Total {
    Total { key, name, piece, on_site }
}

pub const TOTALS: [Total; 8] = [
    total("item_rarity", "Item Rarity", "m rar", Some("map_iir")),
    total("pack_size", "Pack Size", "ck size", Some("map_packsize")),
    total("monster_rarity", "Monster Rarity", "r rar", Some("map_rare_monsters")),
    total("monster_effectiveness", "Monster Effectiveness", "r eff", Some("map_magic_monsters")),
    total("magic_monsters", "Magic Monsters", "c mon", None),
    total("rare_monsters", "Rare Monsters", "e mon", None),
    total("drop_chance", "Waystone Drop Chance", "p cha", Some("map_bonus")),
    total("item_quantity", "Item Quantity", "m qua", None),
];
const DELIRIOUS: &str = "enchant.stat_1715784068";
pub const TIERS: (u32, u32) = (1, 16);
pub const REVIVES: (u32, u32) = (0, 6);
pub const RARITIES: [&str; 3] = ["normal", "magic", "rare"];
/// What else is written on a waystone: no piece that stands for a modifier may be in it.
pub const OTHER: [&str; 12] = [
    "Item Class: Waystones",
    "Rarity: Normal",
    "Rarity: Magic",
    "Rarity: Rare",
    "Waystone (Tier #)",
    "Waystone Tier: #",
    "Revives Available: #",
    "Item Level: #",
    "Corrupted",
    "Players in Area are #% Delirious",
    "Can be used in a Map Device to enter a Map",
    "Waystones can only be used once",
];

pub struct Mod {
    pub id: String,
    pub name: String,
    pub lines: Vec<String>,
    /// The least and the highest roll, of those that have one.
    pub range: Option<(f64, f64)>,
    stat: Option<String>,
}

pub struct Pieces {
    /// The shortest piece of the lines of the modifier that is in the line of no other.
    pub alone: String,
    /// What follows its number and is behind the number of no other; None without a number.
    pub behind: Option<String>,
}

pub struct Known {
    pub mods: Vec<Mod>,
    pub yields: Vec<String>,
    pub pieces: HashMap<String, Pieces>,
}

impl Known {
    /// The modifiers that come with the program (tools/waystone_mods.py makes the file).
    pub fn read() -> Self {
        let data: Value = serde_json::from_str(include_str!("waystone_mods.json")).expect("waystone_mods.json is JSON");
        let text = |value: &Value| value.as_str().map(str::to_owned);
        let texts = |value: &Value| value.as_array().into_iter().flatten().filter_map(text).collect::<Vec<_>>();
        let mods: Vec<Mod> = data["mods"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|m| Mod {
                id: text(&m["id"]).unwrap_or_default(),
                name: text(&m["name"]).unwrap_or_default(),
                lines: texts(&m["lines"]),
                range: m["range"][0].as_f64().zip(m["range"][1].as_f64()),
                stat: text(&m["stat"]),
            })
            .collect();
        let yields = texts(&data["yields"]);
        // Only the excluded modifier changes between searches. Normalize the catalog once.
        let mut others = yields
            .iter()
            .map(String::as_str)
            .chain(OTHER)
            .chain(TOTALS.iter().map(|t| t.name))
            .map(str::to_lowercase)
            .chain(mods.iter().map(|m| format!("a {} b", m.name.to_lowercase())))
            .collect::<Vec<_>>()
            .join("\n");
        let shared_len = others.len();
        let lines: Vec<_> = mods.iter().map(|m| m.lines.join("\n").to_lowercase()).collect();
        let pieces = mods
            .iter()
            .map(|own| {
                others.truncate(shared_len);
                for (m, text) in mods.iter().zip(&lines) {
                    if m.id != own.id {
                        others.push('\n');
                        others.push_str(text);
                    }
                }
                (own.id.clone(), pieces(own, &others))
            })
            .collect();
        Known { mods, yields, pieces }
    }
}

fn pieces(own: &Mod, others: &str) -> Pieces {
    let line = own.lines[0].to_lowercase();
    let behind = line.split_once('#').map(|(_, rest)| match shortest(&[rest.into()], others) {
        Some(piece) => format!(".*{piece}"),
        None => {
            // no piece is its own, but what comes right behind the number is
            let after = rest.strip_prefix('%').unwrap_or(rest);
            let own = (3..=after.len()).filter_map(|size| after.get(..size)).find(|piece| !others.contains(&format!("#%{piece}")));
            format!("[^ ]*{}", regex::escape(own.unwrap_or(after)))
        }
    });
    Pieces { alone: shortest(&own.lines, others).unwrap_or(line), behind }
}

/// Numbers and signs are no part of a piece: they differ or mean something else in a search.
fn shortest(lines: &[String], others: &str) -> Option<String> {
    let lines: Vec<String> = lines.iter().map(|l| l.to_lowercase()).collect();
    let parts: Vec<&str> = lines.iter().flat_map(|l| l.split(|c: char| !(c.is_ascii_lowercase() || " ,'".contains(c)))).collect();
    let fits = (SHORTEST..60).flat_map(|size| parts.iter().flat_map(move |part| (0..(part.len() + 1).saturating_sub(size)).map(move |at| &part[at..at + size])));
    fits.filter(|piece| piece.trim() == *piece).find(|piece| !others.contains(piece)).map(str::to_owned)
}

/// What the user wants; the default is anything.
#[derive(Debug, Clone, Default)]
pub struct Choice {
    pub tier: Option<(u32, u32)>,
    pub revives: Option<(u32, u32)>,
    pub rarity: Vec<String>,
    pub corrupted: Option<bool>,
    pub delirious: bool,
    /// (a key of TOTALS, the least of it)
    pub totals: Vec<(String, u32)>,
    /// (modifier, its least roll or 0 for any)
    pub want: Vec<(String, u32)>,
    pub avoid: Vec<(String, u32)>,
    /// Every wanted modifier is needed, not any.
    pub all: bool,
    /// Round the numbers down to 10, 20, 30..., which takes fewer characters.
    pub tens: bool,
    /// Words of your own.
    pub also: String,
}

impl Choice {
    fn total(&self, key: &str) -> u32 {
        self.totals.iter().find(|(name, _)| name == key).map_or(0, |(_, least)| *least)
    }

    fn rarities(&self) -> Vec<&'static str> {
        RARITIES.into_iter().filter(|name| self.rarity.iter().any(|r| r == name)).collect()
    }
}

/// A range that leaves something out, else None.
fn part_of(range: Option<(u32, u32)>, full: (u32, u32)) -> Option<(u32, u32)> {
    range.filter(|&(low, high)| low <= high && (low, high) != full)
}

/// A regular expression for the whole numbers from this one up.
pub fn at_least(number: u32) -> String {
    let whole = number.to_string();
    let text = if number == 0 { "0" } else { whole.trim_end_matches('0') }; // any last digit will do
    let any = |count: usize| r"\d".repeat(count);
    let (mut found, tail) = (vec![], whole.len() - text.len());
    for (at, digit) in text.bytes().map(|b| b - b'0').enumerate() {
        let after = text.len() - at - 1;
        let low = digit + u8::from(after > 0); // the last digit may be equal
        let digits = match low {
            0 => r"\d".into(),
            1..=8 => format!("[{low}-9]"),
            9 => "9".into(),
            _ => continue,
        };
        found.push(format!("{}{digits}{}", &text[..at], any(after + tail)));
    }
    found.push(any(whole.len() + 1)); // anything with more digits
    format!("({})", found.join("|"))
}

/// A regular expression for exactly the numbers from low to high, 0 to 99.
pub fn among(low: u32, high: u32) -> String {
    let made: Vec<String> = (low / 10..=high / 10)
        .map(|ten| {
            let ones: String = (low.max(ten * 10)..=high.min(ten * 10 + 9)).map(|n| (n % 10).to_string()).collect();
            let ten = if ten > 0 { ten.to_string() } else { String::new() };
            if ones.len() == 1 { ten + &ones } else { format!("{ten}[{ones}]") }
        })
        .collect();
    if made.len() == 1 { made[0].clone() } else { format!("({})", made.join("|")) }
}

pub fn search(choice: &Choice, known: &Known) -> String {
    let least = |value: u32| if choice.tens { value / 10 * 10 } else { value };
    let found = |wish: &[(String, u32)]| -> Vec<String> {
        wish.iter()
            .filter_map(|(id, roll)| Some((known.pieces.get(id)?, least(*roll))))
            .map(|(piece, roll)| match &piece.behind {
                // the game also searches the range behind a roll, "17(15-19)%": the number has to be the roll itself
                Some(behind) if roll > 0 => format!("{}[(%]{behind}", at_least(roll)),
                _ => piece.alone.clone(),
            })
            .collect()
    };
    let mut terms = vec![];
    let rarity: Vec<&str> = choice.rarities().iter().map(|name| &name[..1]).collect();
    match rarity.len() {
        1 => terms.push(format!("\"y: {}\"", rarity[0])),
        2 => terms.push(format!("\"y: ({})\"", rarity.join("|"))),
        _ => {}
    }
    terms.extend(part_of(choice.tier, TIERS).map(|(low, high)| format!(r#""er {}\)""#, among(low, high))));
    terms.extend(part_of(choice.revives, REVIVES).map(|(low, high)| format!("\"le: {}\"", among(low, high))));
    for total in &TOTALS {
        let least = least(choice.total(total.key));
        if least > 0 {
            terms.push(format!("\"{}.*{}%\"", total.piece, at_least(least)));
        }
    }
    let (want, avoid) = (found(&choice.want), found(&choice.avoid));
    if choice.all {
        terms.extend(want.iter().map(|piece| format!("\"{piece}\"")));
    } else if !want.is_empty() {
        terms.push(format!("\"{}\"", want.join("|")));
    }
    if !avoid.is_empty() {
        terms.push(format!("\"!{}\"", avoid.join("|")));
    }
    terms.extend(choice.corrupted.map(|yes| if yes { "corr" } else { "!corr" }.into()));
    terms.extend(choice.delirious.then(|| "delir".into()));
    terms.extend(Some(choice.also.trim().to_owned()).filter(|also| !also.is_empty()));
    terms.join(" ")
}

/// (the same as a search of the trade site, what it cannot search for)
pub fn trade(choice: &Choice, known: &Known) -> (Value, Vec<String>) {
    let (mut stats, mut missing) = (vec![], vec![]);
    let mut filters = |wish: &[(String, u32)]| {
        let mut made = vec![];
        for (own, roll) in wish.iter().filter_map(|(id, roll)| Some((known.mods.iter().find(|m| m.id == *id)?, *roll))) {
            let Some(stat) = &own.stat else {
                missing.push(own.lines[0].clone());
                continue;
            };
            let value = match roll {
                0 => json!({}),
                _ if own.lines[0].starts_with('-') => json!({"max": -i64::from(roll)}), // -10% is more of it than -5%
                _ => json!({"min": roll}),
            };
            made.push(json!({"id": stat, "value": value}));
        }
        made
    };
    let (want, avoid) = (filters(&choice.want), filters(&choice.avoid));
    if !want.is_empty() {
        stats.push(if choice.all { json!({"type": "and", "filters": want}) } else { json!({"type": "count", "filters": want, "value": {"min": 1}}) });
    }
    if !avoid.is_empty() {
        stats.push(json!({"type": "not", "filters": avoid}));
    }
    if choice.delirious {
        stats.push(json!({"type": "and", "filters": [{"id": DELIRIOUS, "value": {"min": 1}}]}));
    }
    if stats.is_empty() {
        stats.push(json!({"type": "and", "filters": []}));
    }
    let mut totals = Map::new();
    for (range, full, name) in [(choice.tier, TIERS, "map_tier"), (choice.revives, REVIVES, "map_revives")] {
        totals.extend(part_of(range, full).map(|(low, high)| (name.into(), json!({"min": low, "max": high}))));
    }
    for (total, least) in TOTALS.iter().map(|t| (t, choice.total(t.key))).filter(|(_, least)| *least > 0) {
        match total.on_site {
            Some(name) => drop(totals.insert(name.into(), json!({"min": least}))),
            None => missing.push(total.name.into()),
        }
    }
    let mut kind = json!({"category": {"option": "map.waystone"}});
    match choice.rarities()[..] {
        [one] => kind["rarity"] = json!({"option": one}),
        [_, _] => missing.push("two rarities at once".into()),
        _ => {}
    }
    if !choice.also.trim().is_empty() {
        missing.push("your own words".into());
    }
    let mut query = json!({"status": {"option": "securable"}, "stats": stats, "filters": {"type_filters": {"filters": kind}}});
    if !totals.is_empty() {
        query["filters"]["map_filters"] = json!({"filters": totals});
    }
    if let Some(yes) = choice.corrupted {
        query["filters"]["misc_filters"] = json!({"filters": {"corrupted": {"option": yes.to_string()}}});
    }
    (query, missing)
}
