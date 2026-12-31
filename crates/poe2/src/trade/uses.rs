// SPDX-License-Identifier: AGPL-3.0-only
//! What a unique is good for besides being sold as it is, so that a cheap one is not thrown away.
use super::Market;
use crate::items::Item;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashMap},
    env, fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};

const RINGS: f64 = 60.0;
const WIDE: [&str; 9] = ["Body Armours", "Bows", "Crossbows", "Quarterstaves", "Staves", "Talismans", "Traps", "Two Hand Maces", "Two Hand Swords"];
const NARROW: [&str; 14] = [
    "Boots",
    "Bucklers",
    "Crest Shields",
    "Daggers",
    "Foci",
    "Gloves",
    "Helmets",
    "One Hand Maces",
    "One Hand Swords",
    "Sceptres",
    "Spears",
    "Targes",
    "Tower Shields",
    "Wands",
];
const TIERS: [(&str, &str); 5] = [
    ("t1", "tier 1, the best paid"),
    ("t2", "tier 2"),
    ("multispecialhigh", "a base with a very expensive unique"),
    ("multispecial", "a base with several uniques, one of them good"),
    ("t3boss", "tier 3, a boss drop"),
];

macro_rules! pat {
    ($name:ident, $re:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($re).unwrap());
    };
}
pat!(RECIPE_BLOCK, r#"(?ms)^\t\["(.+?)"\] = \{(.*?)^\t\},"#);
pat!(RUNE_NAME, r#"\["name"\] = "(Rune[^"]+)""#);
pat!(FILTER_TIER, r#"^Show[^\n]*\$type->uniques \$tier->(\w+)"#);
pat!(BASE_LINE, r#"(?m)^\s*BaseType == (.+)$"#);
pat!(QUOTED, r#""([^"]+)""#);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UseInfo {
    pub tag: String,
    pub says: String,
    pub value: Option<f64>,
    pub warning: bool,
}

/// {base: [the bases the anvil can make of it]} from PoB's VerisiumCrafts.lua.
pub fn read_recipes(text: &str) -> HashMap<String, Vec<String>> {
    let mut found = HashMap::new();
    for cap in RECIPE_BLOCK.captures_iter(text) {
        let names: BTreeSet<String> = RUNE_NAME.captures_iter(&cap[2]).map(|m| m[1].to_owned()).collect();
        found.insert(cap[1].to_owned(), names.into_iter().collect());
    }
    found
}

/// {base: tier} of the unique sections of a NeverSink filter; only the tiers worth a word.
pub fn read_tiers(text: &str) -> HashMap<String, String> {
    let mut found = HashMap::new();
    let mut starts: Vec<usize> = vec![];
    for (idx, line) in text.match_indices('\n').map(|(i, _)| (i + 1, &text[i + 1..])).chain([(0, text)]) {
        if line.starts_with("Show") || line.starts_with("Hide") || line.starts_with("#Show") {
            starts.push(idx);
        }
    }
    starts.sort_unstable();
    starts.dedup();
    for (n, &start) in starts.iter().enumerate() {
        let end = starts.get(n + 1).copied().unwrap_or(text.len());
        let block = &text[start..end];
        let Some(tier) = FILTER_TIER.captures(block).and_then(|c| c.get(1)).map(|m| m.as_str()) else { continue };
        if !TIERS.iter().any(|(k, _)| *k == tier) {
            continue;
        }
        for line in BASE_LINE.captures_iter(block) {
            for base in QUOTED.captures_iter(&line[1]) {
                found.entry(base[1].to_owned()).or_insert_with(|| tier.to_owned());
            }
        }
    }
    found
}

fn filters_dir() -> PathBuf {
    let home = env::var_os("USERPROFILE").or_else(|| env::var_os("HOME")).map(PathBuf::from).unwrap_or_default();
    home.join("Documents").join("My Games").join("Path of Exile 2")
}

pub struct Uses {
    recipes: Option<HashMap<String, Vec<String>>>,
    tiers: Option<HashMap<String, String>>,
    costs: Option<HashMap<String, u32>>,
}

impl Default for Uses {
    fn default() -> Self {
        Self::new()
    }
}

impl Uses {
    pub fn new() -> Self {
        Uses { recipes: None, tiers: None, costs: None }
    }

    pub fn with_data(recipes: HashMap<String, Vec<String>>, tiers: HashMap<String, String>, costs: HashMap<String, u32>) -> Self {
        Uses { recipes: Some(recipes), tiers: Some(tiers), costs: Some(costs) }
    }

    fn recipes(&mut self, pob: &Path) -> &HashMap<String, Vec<String>> {
        self.recipes.get_or_insert_with(|| {
            let text = fs::read_to_string(pob.join("Data").join("VerisiumCrafts.lua")).unwrap_or_default();
            read_recipes(&text)
        })
    }

    fn tiers(&mut self) -> &HashMap<String, String> {
        self.tiers.get_or_insert_with(|| {
            let dir = filters_dir();
            let mut files = vec![];
            for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
                if entry.path().extension().is_some_and(|e| e == "filter") && entry.path().is_file() {
                    files.push(entry.path());
                }
            }
            for entry in fs::read_dir(dir.join("OnlineFilters")).into_iter().flatten().flatten() {
                if entry.path().is_file() {
                    files.push(entry.path());
                }
            }
            files.sort_by_key(|p| std::cmp::Reverse(fs::metadata(p).and_then(|m| m.modified()).ok()));
            for path in files {
                if let Ok(text) = fs::read_to_string(path) {
                    let parsed = read_tiers(&text);
                    if !parsed.is_empty() {
                        return parsed;
                    }
                }
            }
            HashMap::new()
        })
    }

    fn cost(&self, base: &str) -> Option<u32> {
        self.costs.as_ref()?.get(base).copied()
    }

    pub fn of(&mut self, market: &mut Market, item: &Item, worth: Option<f64>, search: bool) -> Vec<UseInfo> {
        if item.rarity != "Unique" {
            return vec![];
        }
        if item.unidentified {
            if let Some(tier) = self.tiers().get(&item.base).cloned()
                && let Some((_, desc)) = TIERS.iter().find(|(k, _)| *k == tier)
            {
                return vec![UseInfo {
                    tag: "good base".into(),
                    says: format!("Unidentified on a base the NeverSink filter ranks as {desc}: identify it before judging."),
                    value: None,
                    warning: true,
                }];
            }
            return vec![];
        }
        let mut found = vec![];
        if item.class == "Rings" {
            found.push(self.loreweave(market, item));
        }
        found.extend(self.forged(market, item, worth, search));
        let mut special = vec![];
        if item.twice {
            special.push("twice corrupted".to_owned());
        }
        if item.quality > 20 {
            special.push(format!("{}% quality", item.quality));
        }
        let limit = if WIDE.contains(&item.class.as_str()) {
            3
        } else if NARROW.contains(&item.class.as_str()) {
            2
        } else {
            99
        };
        if item.sockets >= limit {
            special.push(format!("{} sockets", item.sockets));
        }
        if !special.is_empty() {
            found.push(UseInfo {
                tag: "check price".into(),
                says: format!("It has {}: the price shown is for ordinary copies and is probably far too low. Price it by hand.", special.join(" and ")),
                value: None,
                warning: true,
            });
        }
        found
    }

    fn loreweave(&self, market: &mut Market, item: &Item) -> UseInfo {
        let probe = Item { name: "Loreweave".into(), base: "Ornate Ringmail".into(), rarity: "Unique".into(), ..Item::default() };
        let each = market.unique(&probe).ok().flatten().and_then(|p| p.typical).map(|v| v / RINGS);
        let mut says = format!("A Loreweave takes {} unique rings (a quest of the Expedition opens the recipe)", RINGS as u32);
        if let Some(each) = each {
            says.push_str(&format!(": as one of them it is worth at most ~{each:.1} ex"));
        }
        if item.corrupted {
            says.push_str(". Whether it takes a corrupted ring is not known");
        }
        says.push('.');
        UseInfo { tag: "Loreweave".into(), says, value: each, warning: false }
    }

    fn forged(&mut self, market: &mut Market, item: &Item, worth: Option<f64>, search: bool) -> Vec<UseInfo> {
        let pob = market.pob.clone();
        let bases = self.recipes(&pob).get(&item.base).cloned().unwrap_or_default();
        let mut found = vec![];
        for base in bases {
            let mut variant = item.clone();
            variant.base = base.clone();
            variant.text = format!("{} {base}", item.name);
            let price = market.unique(&variant).ok().flatten().or_else(|| if search { market.gear(&variant).ok().flatten() } else { None });
            let value = price.as_ref().and_then(|p| p.typical);
            let cost = self.cost(&base);
            let cost_str = cost.map_or_else(|| "costs Verisium, see the anvil".to_owned(), |c| format!("{c} Verisium"));
            let mut says = format!("Verisium Anvil: it can become {base} ({cost_str})");
            if let (Some(v), Some(p)) = (value, &price) {
                says.push_str(&format!(", listed for ~{v:.0} ex ({} listings)", p.matches.unwrap_or(0)));
            } else if price.is_none() {
                says.push_str(", its price was not checked");
            }
            says.push('.');
            let better = value.is_some_and(|v| v >= 2.0 * worth.unwrap_or(0.0) + 2.0);
            let tag = if let (true, Some(v)) = (better, value) { format!("forge {v:.0}") } else { "can forge".into() };
            found.push(UseInfo { tag, says, value: better.then_some(value).flatten(), warning: false });
        }
        found
    }
}
