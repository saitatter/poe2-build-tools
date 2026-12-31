// SPDX-License-Identifier: AGPL-3.0-only
//! Records the sales that the trade site lists in your history: the price each item really brought.
use crate::{
    items::{bare, parse},
    public_tabs::{self, Bases},
    stash_jobs,
    stash_tab::{self, SameKey},
    store,
    trade::{Clock, Result, sales},
};
use chrono::NaiveDateTime;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
};

const APART: f64 = 20.0 * 60.0;
const READINGS: u64 = 2;
const SHOWN: f64 = 7.0 * 86400.0;
const FULL: usize = 100;
const RECENT: f64 = 3.0 * 86400.0;

#[derive(Debug, Clone, Default)]
pub struct Recorded {
    pub new: Vec<String>,
    pub unknown: usize,
    pub back: Vec<String>,
}

pub fn moment(text: &str) -> std::result::Result<f64, String> {
    let part = text.get(..19).ok_or_else(|| format!("invalid timestamp: {text}"))?;
    let dt = NaiveDateTime::parse_from_str(part, "%Y-%m-%dT%H:%M:%S").map_err(|e| e.to_string())?;
    Ok(dt.and_utc().timestamp() as f64)
}

pub fn value_of(price: &Value, rates: &BTreeMap<String, f64>, digest: &HashMap<String, f64>) -> Option<f64> {
    let unit = price["currency"].as_str()?.to_lowercase();
    let amount = price["amount"].as_f64()?;
    let rate = if ["exalted", "exalted orb"].contains(&unit.as_str()) { Some(1.0) } else { rates.get(&unit).or_else(|| digest.get(&unit)).copied() }?;
    Some(amount * rate)
}

type TabCopy = (PathBuf, (usize, usize), String);
type TabMap = HashMap<SameKey, Vec<TabCopy>>;

#[allow(clippy::too_many_arguments)]
pub fn record(
    data: &Path,
    league: &str,
    pob: &Path,
    base: &Path,
    rates: &BTreeMap<String, f64>,
    answer: &Value,
    known: &Bases,
    clock: Arc<dyn Clock>,
) -> Result<Recorded> {
    let now = clock.now();
    let mut ledger = sales::Ledger::new(data, league, pob, clock)?;
    let digest: HashMap<String, f64> = store::entry(data.join("site_cache"), &format!("ninja {league}"))
        .ok()
        .flatten()
        .and_then(|v| v["value"].as_object().cloned())
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k, v.as_f64()?)))
        .collect();
    let mut have: HashSet<String> = ledger.rows.iter().filter_map(|r| r.more.get("sale").and_then(Value::as_str).map(str::to_owned)).collect();

    let mut there: TabMap = HashMap::new();
    let mut worth: HashMap<String, f64> = HashMap::new();
    let default_details = data.join("triage_items");
    for (_, (path, prices)) in stash_jobs::tabs(base) {
        for (r, c, _, _, text) in stash_tab::read_scan(&path).unwrap_or_default() {
            there.entry(stash_tab::same_item(&parse(&text))).or_default().push((path.clone(), (r, c), text));
        }
        let p = prices.unwrap_or_else(|| default_details.clone());
        if let Ok(saved) = store::load(&p) {
            for item in saved["items"].as_array().into_iter().flatten() {
                if let (Some(t), Some(w)) = (item["text"].as_str(), item["worth"].as_f64()) {
                    worth.insert(bare(t), w);
                }
            }
        }
    }

    let (mut new, mut unknown, mut changed) = (vec![], 0usize, 0usize);
    let entries = answer["result"].as_array().cloned().unwrap_or_default();
    for sale in &entries {
        let (Some(item_id), Some(time_str), Some(sale_item)) = (sale["item_id"].as_str(), sale["time"].as_str(), sale.get("item").filter(|v| v.is_object())) else {
            unknown += 1;
            continue;
        };
        let Ok(when) = moment(time_str) else {
            unknown += 1;
            continue;
        };
        if sale_item["league"].as_str().unwrap_or(league) != league {
            continue;
        }
        let key = format!("{item_id}|{time_str}");
        if have.contains(&key) {
            for row in &mut ledger.rows {
                if row.more.get("sale").and_then(Value::as_str) == Some(key.as_str()) && row.more.get("item").is_none_or(Value::is_null) {
                    row.more.insert("item".into(), sale_item.clone());
                    changed += 1;
                }
            }
            continue;
        }
        let text = public_tabs::text_of(&json!({"item": sale_item}), known);
        let item = parse(&text);
        let Some(got) = value_of(&sale["price"], rates, &digest) else {
            unknown += 1;
            continue;
        };
        let same_indices: Vec<usize> = (0..ledger.rows.len())
            .filter(|&i| {
                let r = &ledger.rows[i];
                r.more.get("sale").and_then(Value::as_str).is_none()
                    && r.title == item.title
                    && (r.ilvl == 0 || r.ilvl == item.ilvl)
                    && (r.mods.is_empty() || r.mods == item.mods)
            })
            .collect();
        let chosen = ["listed", "sold", "withdrawn"].iter().find_map(|&st| {
            same_indices.iter().rev().copied().find(|&i| {
                let r = &ledger.rows[i];
                r.state == st && r.since <= when + 86400.0 && (st != "withdrawn" || r.auto)
            })
        });
        let idx = match chosen {
            Some(i) => i,
            None => {
                ledger.rows.push(sales::Row::new(&item, when));
                ledger.rows.len() - 1
            }
        };
        let copies = there.get(&stash_tab::same_item(&item));
        let row = &mut ledger.rows[idx];
        if let Some(first) = copies.and_then(|c| c.first()) {
            if row.asked.is_none() {
                row.asked = stash_tab::noted(&parse(&first.2).note, rates);
            }
            if row.guess.is_none() {
                row.guess = worth.get(&bare(&first.2)).copied();
            }
        }
        row.state = "sold".into();
        row.ended = Some(when);
        row.seen = row.seen.max(when);
        row.got = Some(got);
        row.text = bare(&item.text);
        row.more.insert("sale".into(), json!(key));
        row.more.insert("found".into(), json!(false));
        if row.id.is_empty() {
            row.id = sales::identity(&item);
        }
        if row.ilvl == 0 {
            row.ilvl = item.ilvl;
        }
        if row.mods.is_empty() {
            row.mods = item.mods.clone();
        }
        if row.rarity.is_empty() {
            row.rarity = item.rarity.clone();
        }
        row.since = if row.since > 0.0 { row.since.min(when) } else { when };
        row.auto = false;
        if !sales::tiered(row.more.get("item")) {
            row.more.insert("item".into(), sale_item.clone());
        }
        have.insert(key);
        new.push(item.title);
    }

    if tidy(base, &mut ledger, &mut there, now) {
        changed += 1;
    }
    changed += ledger.remember_estimates()?;
    let reaches = if entries.len() >= FULL { entries.iter().filter_map(|s| moment(s["time"].as_str()?).ok()).fold(f64::INFINITY, f64::min) } else { 0.0 };
    let reaches = if reaches.is_finite() { reaches } else { 0.0 };
    let back = if unknown > 0 { vec![] } else { taken_back(base, &mut ledger, now, reaches) };
    if changed > 0 || !new.is_empty() || !back.is_empty() {
        ledger.save()?;
    }
    Ok(Recorded { new, unknown, back })
}

fn taken_back(base: &Path, ledger: &mut sales::Ledger, now: f64, reaches: f64) -> Vec<String> {
    let file = stash_tab::left_file(base);
    let left = store::load(&file).ok().and_then(|v| v["items"].as_array().cloned()).unwrap_or_default();
    let mut kept: Vec<Value> = left.iter().filter(|e| now - e["withdrawn"].as_f64().unwrap_or(now) < SHOWN).cloned().collect();
    let mut back = vec![];
    for entry in &mut kept {
        let text = entry["text"].as_str().unwrap_or("");
        let item = parse(text);
        let time = entry["time"].as_f64().unwrap_or(0.0);
        let checked = entry["checked"].as_f64().unwrap_or(time);
        if entry.get("withdrawn").and_then(Value::as_f64).is_some() || item.mods.is_empty() || now - checked < APART || reaches > time - 86400.0 {
            continue;
        }
        let readings = entry["readings"].as_u64().unwrap_or(0) + 1;
        entry["checked"] = json!(now);
        entry["readings"] = json!(readings);
        if readings < READINGS {
            continue;
        }
        entry["withdrawn"] = json!(now);
        let idx = ledger.rows.iter().rposition(|r| r.id == sales::identity(&item)).filter(|&i| ledger.rows[i].state == "listed");
        let idx = match idx {
            Some(i) => i,
            None => {
                ledger.rows.push(sales::Row::new(&item, time));
                ledger.rows.len() - 1
            }
        };
        let row = &mut ledger.rows[idx];
        row.state = "withdrawn".into();
        row.ended = Some(now);
        row.seen = now;
        if row.asked.is_none() {
            row.asked = entry["asked"].as_f64();
        }
        row.auto = true;
        if let Some(title) = entry["title"].as_str() {
            back.push(title.to_owned());
        }
    }
    if !left.is_empty() {
        let _ = store::save(&file, &json!({"items": kept}));
    }
    back
}

fn tidy(base: &Path, ledger: &mut sales::Ledger, there: &mut TabMap, now: f64) -> bool {
    let file = stash_tab::left_file(base);
    let mut left = store::load(&file).ok().and_then(|v| v["items"].as_array().cloned()).unwrap_or_default();
    let before = left.len();
    let mut changed = false;
    for row in &mut ledger.rows {
        if row.more.get("found").and_then(Value::as_bool) != Some(false) || row.more.get("sale").and_then(Value::as_str).is_none() {
            continue;
        }
        if row.mods.is_empty() && now - row.ended.unwrap_or(0.0) > RECENT {
            continue;
        }
        let key: SameKey = (row.title.clone(), row.ilvl, row.mods.clone());
        let left_pos = left.iter().position(|e| {
            let t = e["text"].as_str().unwrap_or("");
            if !row.mods.is_empty() { stash_tab::same_item(&parse(t)) == key } else { bare(t) == row.text }
        });
        if let Some(pos) = left_pos {
            left.remove(pos);
        } else if !row.mods.is_empty() {
            let taken = there
                .get_mut(&key)
                .and_then(|copies| {
                    let first = copies.first()?.clone();
                    if stash_tab::take_out(&first.0, first.1, "sold").ok()? {
                        copies.remove(0);
                        Some(())
                    } else {
                        None
                    }
                })
                .is_some();
            if !taken {
                continue;
            }
        } else {
            continue;
        }
        row.more.insert("found".into(), json!(true));
        changed = true;
    }
    if left.len() != before {
        let _ = store::save(&file, &json!({"items": left}));
    }
    changed
}
