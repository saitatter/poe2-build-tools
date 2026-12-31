// SPDX-License-Identifier: AGPL-3.0-only
//! Waystones search builder page.
mod view;
use crate::overlay;
use exilekit::{
    store,
    waystone::{self, Choice, Known, LIMIT, RARITIES, REVIVES, TIERS, TOTALS},
};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const WAYSTONE_BUTTONS: &[(&str, &str)] = &[
    ("Copy", "Copies the search words for the stash search box in the game."),
    ("Open on trade site", "Opens the same waystone search on the trade site in your browser."),
    ("Save profile", "Saves the current waystone filters under a profile name."),
    ("Delete profile", "Removes the selected waystone profile."),
    ("Reset", "Clears every waystone filter back to default."),
];

#[derive(Debug, Clone, PartialEq)]
pub struct WaystoneProfile {
    pub tier_low: u32,
    pub tier_high: u32,
    pub revives_low: u32,
    pub revives_high: u32,
    pub rarity: Vec<String>,
    pub corrupted: Option<bool>,
    pub delirious: bool,
    pub totals: BTreeMap<String, u32>,
    pub want: Vec<(String, u32)>,
    pub avoid: Vec<(String, u32)>,
    pub all: bool,
    pub tens: bool,
    pub also: String,
}

impl Default for WaystoneProfile {
    fn default() -> Self {
        WaystoneProfile {
            tier_low: TIERS.0,
            tier_high: TIERS.1,
            revives_low: REVIVES.0,
            revives_high: REVIVES.1,
            rarity: vec![],
            corrupted: None,
            delirious: false,
            totals: BTreeMap::new(),
            want: vec![],
            avoid: vec![],
            all: false,
            tens: false,
            also: String::new(),
        }
    }
}

impl WaystoneProfile {
    pub fn to_choice(&self) -> Choice {
        Choice {
            tier: Some((self.tier_low, self.tier_high)),
            revives: Some((self.revives_low, self.revives_high)),
            rarity: self.rarity.clone(),
            corrupted: self.corrupted,
            delirious: self.delirious,
            totals: self.totals.iter().filter(|&(_, &v)| v > 0).map(|(k, &v)| (k.clone(), v)).collect(),
            want: self.want.clone(),
            avoid: self.avoid.clone(),
            all: self.all,
            tens: self.tens,
            also: self.also.clone(),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "tier": [self.tier_low, self.tier_high],
            "revives": [self.revives_low, self.revives_high],
            "rarity": self.rarity,
            "corrupted": self.corrupted,
            "delirious": self.delirious,
            "totals": self.totals,
            "want": self.want,
            "avoid": self.avoid,
            "all": self.all,
            "tens": self.tens,
            "also": self.also,
        })
    }

    pub fn from_json(v: &Value) -> Self {
        let mut p = Self::default();
        if let Some(arr) = v["tier"].as_array()
            && arr.len() == 2
        {
            p.tier_low = arr[0].as_u64().unwrap_or(u64::from(TIERS.0)) as u32;
            p.tier_high = arr[1].as_u64().unwrap_or(u64::from(TIERS.1)) as u32;
        }
        if let Some(arr) = v["revives"].as_array()
            && arr.len() == 2
        {
            p.revives_low = arr[0].as_u64().unwrap_or(u64::from(REVIVES.0)) as u32;
            p.revives_high = arr[1].as_u64().unwrap_or(u64::from(REVIVES.1)) as u32;
        }
        if let Some(arr) = v["rarity"].as_array() {
            p.rarity = arr.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect();
        }
        p.corrupted = v["corrupted"].as_bool();
        p.delirious = v["delirious"].as_bool().unwrap_or(false);
        if let Some(obj) = v["totals"].as_object() {
            for (k, val) in obj {
                if let Some(n) = val.as_u64() {
                    p.totals.insert(k.clone(), n as u32);
                }
            }
        }
        let parse_mods = |key: &str| -> Vec<(String, u32)> {
            v[key].as_array().into_iter().flatten().filter_map(|pair| Some((pair[0].as_str()?.to_owned(), pair[1].as_u64().unwrap_or(0) as u32))).collect()
        };
        p.want = parse_mods("want");
        p.avoid = parse_mods("avoid");
        p.all = v["all"].as_bool().unwrap_or(false);
        p.tens = v["tens"].as_bool().unwrap_or(false);
        p.also = v["also"].as_str().unwrap_or("").to_owned();
        p
    }
}

pub struct WaystonesState {
    pub store_path: PathBuf,
    pub known: Known,
    filter_terms: Vec<Vec<String>>,
    pub current: WaystoneProfile,
    pub profiles: BTreeMap<String, WaystoneProfile>,
    pub selected_profile: Option<String>,
    pub auto_copy: bool,
    pub filter_text: String,
    pub profile_name_input: String,
    pub status: String,
}

impl WaystonesState {
    pub fn load(store_path: PathBuf) -> Self {
        let known = Known::read();
        let saved = store::load(&store_path).unwrap_or_else(|_| json!({}));
        let auto_copy = saved["auto_copy"].as_bool().unwrap_or(false);
        let mut profiles = BTreeMap::new();
        if let Some(obj) = saved["profiles"].as_object() {
            for (name, val) in obj {
                profiles.insert(name.clone(), WaystoneProfile::from_json(val));
            }
        }
        let current = if saved["current"].is_object() { WaystoneProfile::from_json(&saved["current"]) } else { WaystoneProfile::default() };
        WaystonesState {
            store_path,
            filter_terms: known.mods.iter().map(|m| std::iter::once(&m.name).chain(&m.lines).map(|s| s.to_ascii_lowercase()).collect()).collect(),
            known,
            current,
            profiles,
            selected_profile: None,
            auto_copy,
            filter_text: String::new(),
            profile_name_input: String::new(),
            status: String::new(),
        }
    }

    pub fn save_state(&self) {
        let mut prof_map = Map::new();
        for (name, prof) in &self.profiles {
            prof_map.insert(name.clone(), prof.to_json());
        }
        let doc = json!({
            "auto_copy": self.auto_copy,
            "current": self.current.to_json(),
            "profiles": prof_map,
        });
        let _ = store::save(&self.store_path, &doc);
    }

    pub fn search_words(&self) -> String {
        waystone::search(&self.current.to_choice(), &self.known)
    }

    pub fn too_long(&self) -> bool {
        self.search_words().len() > LIMIT
    }

    pub fn on_changed(&mut self) {
        self.save_state();
        if self.auto_copy {
            let words = self.search_words();
            if !words.is_empty() && words.len() <= LIMIT {
                overlay::set_clipboard_text(&words);
                self.status = "Copied to clipboard.".into();
            }
        }
    }

    pub fn copy_words(&mut self) -> String {
        let words = self.search_words();
        if words.is_empty() {
            self.status = "Nothing to copy yet.".into();
        } else {
            overlay::set_clipboard_text(&words);
            self.status = format!("Copied ({} / {LIMIT} chars).", words.len());
        }
        words
    }

    pub fn trade_url(&self, league: &str) -> (String, Vec<String>) {
        let (query, missing) = waystone::trade(&self.current.to_choice(), &self.known);
        let q_json = serde_json::to_string(&json!({"query": query, "sort": {"price": "asc"}})).unwrap_or_default();
        let url = format!("https://www.pathofexile.com/trade2/search/poe2/{}?q={}", percent_encode(league), percent_encode(&q_json));
        (url, missing)
    }

    pub fn save_profile(&mut self, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() {
            self.status = "Enter a profile name first.".into();
            return false;
        }
        self.profiles.insert(name.to_owned(), self.current.clone());
        self.selected_profile = Some(name.to_owned());
        self.save_state();
        self.status = format!("Saved profile \"{name}\".");
        true
    }

    pub fn load_profile(&mut self, name: &str) -> bool {
        if let Some(prof) = self.profiles.get(name).cloned() {
            self.current = prof;
            self.selected_profile = Some(name.to_owned());
            self.on_changed();
            self.status = format!("Loaded profile \"{name}\".");
            true
        } else {
            false
        }
    }

    pub fn delete_profile(&mut self, name: &str) -> bool {
        if self.profiles.remove(name).is_some() {
            if self.selected_profile.as_deref() == Some(name) {
                self.selected_profile = None;
            }
            self.save_state();
            self.status = format!("Deleted profile \"{name}\".");
            true
        } else {
            false
        }
    }

    pub fn reset(&mut self) {
        self.current = WaystoneProfile::default();
        self.selected_profile = None;
        self.on_changed();
        self.status = "Cleared filters.".into();
    }

    pub fn toggle_rarity(&mut self, name: &str) {
        if !RARITIES.contains(&name) {
            return;
        }
        if let Some(pos) = self.current.rarity.iter().position(|r| r == name) {
            self.current.rarity.remove(pos);
        } else {
            self.current.rarity.push(name.to_owned());
        }
        self.on_changed();
    }

    pub fn set_total(&mut self, key: &str, value: u32) {
        if !TOTALS.iter().any(|t| t.key == key) {
            return;
        }
        if value == 0 {
            self.current.totals.remove(key);
        } else {
            self.current.totals.insert(key.to_owned(), value);
        }
        self.on_changed();
    }

    pub fn toggle_want(&mut self, id: &str, roll: u32) {
        self.current.avoid.retain(|(m, _)| m != id);
        if let Some(pos) = self.current.want.iter().position(|(m, _)| m == id) {
            self.current.want.remove(pos);
        } else {
            self.current.want.push((id.to_owned(), roll));
        }
        self.on_changed();
    }

    pub fn toggle_avoid(&mut self, id: &str, roll: u32) {
        self.current.want.retain(|(m, _)| m != id);
        if let Some(pos) = self.current.avoid.iter().position(|(m, _)| m == id) {
            self.current.avoid.remove(pos);
        } else {
            self.current.avoid.push((id.to_owned(), roll));
        }
        self.on_changed();
    }

    pub fn set_mod_roll(&mut self, id: &str, roll: u32) {
        for (m, r) in self.current.want.iter_mut().chain(self.current.avoid.iter_mut()) {
            if m == id {
                *r = roll;
            }
        }
        self.on_changed();
    }

    pub fn filtered_mods(&self) -> Vec<usize> {
        let needle = self.filter_text.trim().to_ascii_lowercase();
        self.filter_terms.iter().enumerate().filter(|(_, terms)| needle.is_empty() || terms.iter().any(|s| s.contains(&needle))).map(|(i, _)| i).collect()
    }
}

pub fn profile_path(data_dir: &Path) -> PathBuf {
    data_dir.join("waystone")
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[test]
fn filter_matches_names_and_individual_lines_in_catalog_order() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = WaystonesState::load(profile_path(dir.path()));
    for query in ["", " DaMaGe ", "monsters", "  ", "absent term", "fire\ncold"] {
        state.filter_text = query.to_string();
        let needle = query.trim().to_ascii_lowercase();
        let expected: Vec<_> = state
            .known
            .mods
            .iter()
            .enumerate()
            .filter(|(_, m)| m.name.to_ascii_lowercase().contains(&needle) || m.lines.iter().any(|l| l.to_ascii_lowercase().contains(&needle)))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(state.filtered_mods(), expected);
    }
}
