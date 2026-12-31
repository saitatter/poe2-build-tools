// SPDX-License-Identifier: AGPL-3.0-only
//! Selection of tabs to price and new-item counts for background jobs.
use crate::{
    stash_jobs,
    stash_tab::{self, StashItem},
};
use std::{collections::BTreeMap, path::Path};

pub fn waiting(items: &[StashItem]) -> usize {
    items.iter().filter(|i| !i.state.is_empty() && i.state != "done").count()
}

/// The names of the tabs to price: those given, else every one with something not priced yet.
pub fn to_price(base: &Path, first_details: &Path, names: &[String]) -> Result<Vec<String>, String> {
    let found = stash_jobs::tabs(base);
    let found_map: std::collections::HashMap<_, _> = found.iter().map(|(n, f)| (n.as_str(), f)).collect();
    for name in names {
        if !found_map.contains_key(name.as_str()) {
            let all: Vec<&str> = found.iter().map(|(n, _)| n.as_str()).collect();
            return Err(format!("no tab \"{name}\"; there are: {}", all.join(", ")));
        }
    }
    let mut chosen = vec![];
    for (name, (path, prices)) in &found {
        if !names.is_empty() && !names.contains(name) {
            continue;
        }
        let items = stash_tab::load(path, prices.as_deref().unwrap_or(first_details)).map(|r| r.0).unwrap_or_default();
        if !items.is_empty() && (!names.is_empty() || waiting(&items) > 0) {
            chosen.push(name.clone());
        }
    }
    if chosen.is_empty() {
        return Err(if names.is_empty() {
            "nothing to price: every item has been priced; name a tab to price it again".into()
        } else {
            "nothing to price: the tab is empty".into()
        });
    }
    Ok(chosen)
}

/// {tab: how many of its items were never priced}, of the public tabs or of all.
pub fn new_items(base: &Path, first_details: &Path, public_only: bool) -> BTreeMap<String, usize> {
    let mut count = BTreeMap::new();
    for (name, (path, prices)) in stash_jobs::tabs(base) {
        if public_only && !name.starts_with("public ") {
            continue;
        }
        let items = stash_tab::load(&path, prices.as_deref().unwrap_or(first_details)).map(|r| r.0).unwrap_or_default();
        let n = items.iter().filter(|i| matches!(i.state.as_str(), "waiting" | "working")).count();
        if n > 0 {
            count.insert(name, n);
        }
    }
    count
}
