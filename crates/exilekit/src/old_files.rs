// SPDX-License-Identifier: AGPL-3.0-only
//! The JSON files in which versions before the database kept what they remembered. store.rs reads them once, when it makes the database.
//!
//! They are moved to data/backup/json files, not deleted. Files of other names are left alone: they are not ours.
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

const COLLECTIONS: [&str; 7] = ["price_cache", "site_cache", "combos", "sales", "price_history", "wealth", "public_items"];
const DOCUMENTS: [&str; 17] = [
    "flasks",
    "left_public",
    "listings_seen",
    "rate_state",
    "sales_history",
    "sales_history_last",
    "tab_order",
    "stash_job",
    "triage_items",
    "window",
    "upgrades_*",
    "*.prices",
    "tabs/*",
    "expedition/view",
    "expedition/scale",
    "expedition/marks *",
    "removed_tabs/*/*",
];
const LOG: &str = "rate_log";

pub struct Old {
    pub file: PathBuf,
    /// Its name in the database.
    pub name: String,
}

pub enum Kept {
    Document(Value),
    /// (key, value, when it was saved)
    Collection(Vec<(String, Value, f64)>),
}

pub fn find(folder: &Path) -> Vec<Old> {
    let mut found = vec![];
    for pattern in COLLECTIONS.iter().chain(&DOCUMENTS) {
        let pattern = format!("{pattern}.json");
        let mut names = vec![String::new()];
        for part in pattern.split('/') {
            names = names.iter().flat_map(|start| matching(folder, start, part)).collect();
        }
        names.sort();
        found.extend(names.into_iter().map(|name| Old { file: folder.join(&name), name: name[..name.len() - ".json".len()].into() }));
    }
    let log = folder.join(format!("{LOG}.jsonl"));
    if log.exists() {
        found.push(Old { file: log, name: LOG.into() });
    }
    found
}

/// The names in the folder `start` inside `folder` that fit a pattern with one * at most, with `start` before them.
fn matching(folder: &Path, start: &str, pattern: &str) -> Vec<String> {
    let whole = |name: &str| if start.is_empty() { name.to_owned() } else { format!("{start}/{name}") };
    let Some((head, tail)) = pattern.split_once('*') else {
        return Some(whole(pattern)).filter(|name| folder.join(name).exists()).into_iter().collect();
    };
    let names = fs::read_dir(folder.join(start)).into_iter().flatten().flatten().filter_map(|entry| entry.file_name().into_string().ok());
    names.filter(|n| n.len() >= head.len() + tail.len() && n.starts_with(head) && n.ends_with(tail) && !n.starts_with('.')).map(|n| whole(&n)).collect()
}

/// What a file holds and when it was saved; None when it is broken.
pub fn read(old: &Old) -> Option<(Kept, f64)> {
    let saved = fs::metadata(&old.file).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs_f64();
    let text = fs::read_to_string(&old.file).ok()?;
    let text = text.trim_start_matches('\u{feff}');
    if old.name == LOG {
        let lines = text.lines().enumerate().filter(|(_, line)| !line.trim().is_empty());
        let entries = lines.map(|(n, line)| Some((format!("{n:06}"), serde_json::from_str(line).ok()?, saved))).collect::<Option<_>>()?;
        return Some((Kept::Collection(entries), saved));
    }
    let kept: Value = serde_json::from_str(text).ok()?;
    if !COLLECTIONS.contains(&old.name.as_str()) {
        return Some((Kept::Document(kept), saved));
    }
    let mut entries = entries(&old.name, &kept)?;
    for (_, _, at) in entries.iter_mut().filter(|(_, _, at)| *at == 0.0) {
        *at = saved;
    }
    Some((Kept::Collection(entries), saved))
}

/// How the files that are collections now become entries; a time of 0 is that of the file.
fn entries(name: &str, kept: &Value) -> Option<Vec<(String, Value, f64)>> {
    let (kept, mut made) = (kept.as_object()?, vec![]);
    match name {
        "price_cache" | "site_cache" => {
            for (key, value) in kept {
                made.push((key.clone(), value.clone(), value.get("time")?.as_f64()?));
            }
        }
        "public_items" => made.extend(kept.iter().map(|(key, value)| (key.clone(), value.clone(), 0.0))),
        "wealth" => {
            for point in kept.get("points").map_or(Some(&vec![]), Value::as_array)? {
                let time = point.get("time")?.as_f64()?;
                made.push((format!("{time:017.6}|{}", point.get("tab")?.as_str()?), point.clone(), time));
            }
        }
        "combos" => {
            for (league, all) in kept {
                for part in ["prices", "learned"] {
                    for (key, value) in all.as_object()?.get(part).map(Value::as_object).unwrap_or(Some(&Default::default()))? {
                        let time = if value.is_object() { value.get("time")?.as_f64()? } else { 0.0 };
                        made.push((format!("{league}|{part}|{key}"), value.clone(), time));
                    }
                }
            }
        }
        _ => {
            for (league, rows) in kept {
                for (n, row) in rows.as_array()?.iter().enumerate() {
                    let time = |name: &str| row.get(name).and_then(Value::as_f64);
                    made.push(match name {
                        "sales" => (format!("{league}|{n:08}"), row.clone(), time("seen").filter(|&seen| seen != 0.0).or_else(|| time("since"))?),
                        _ => (format!("{league}|{}", row.get("id")?.as_str()?), row.clone(), time("time")?),
                    });
                }
            }
        }
    }
    Some(made)
}

/// A file that cannot be moved is not read again, wherever it lies.
pub fn put_away(folder: &Path, files: &[PathBuf]) {
    for file in files {
        let away = folder.join("backup").join("json files").join(file.strip_prefix(folder).unwrap_or(file));
        let _ = away.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::rename(file, &away));
    }
}
