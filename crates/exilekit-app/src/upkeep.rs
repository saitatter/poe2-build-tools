// SPDX-License-Identifier: AGPL-3.0-only
//! Background upkeep scheduler:
//! - Resumes interrupted/crashed pricing or import jobs on startup (within 24h)
//! - Imports public tabs every 2 hours when idle (10 min since last search)
//! - Prices newly imported items when <= 200 items
//! - Yields immediately when the user runs a price check, and pauses 2h after Stop.
use exilekit::{stash_jobs, store};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

pub const EVERY: f64 = 2.0 * 3600.0;
pub const QUIET: f64 = 10.0 * 60.0;
pub const LIMIT: usize = 200;
pub const AFTER_FAIL: f64 = 30.0 * 60.0;
pub const STALE: f64 = 24.0 * 3600.0;
pub const BY: &str = "Automatic update";
/// Who starts a job again that the user had started.
pub const AGAIN: &str = "Going on from last time";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpkeepAction {
    Import,
    Price(Vec<String>),
}

#[derive(Debug, Default)]
pub struct Upkeep {
    pub later: f64,
    pub taken_up: bool,
    pub interrupted: Option<(String, Vec<String>)>,
}

impl Upkeep {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record what was running when the window closes so the next start can resume it.
    pub fn save_cut_off(cut_off_path: &Path, board: &Value, now: f64) {
        let _ = store::save(cut_off_path, &json!({"kind": board["kind"], "steps": board["steps"], "by": board["by"], "time": now}));
    }

    /// Check on startup whether a previous job was cut off (graceful close or crash within `STALE`).
    /// Returns what to go on with and for whom. What ran by itself only goes on while that is switched on.
    pub fn check_resume(
        &mut self,
        cut_off_path: &Path,
        last_board: &Value,
        auto_import: bool,
        new_items: impl FnOnce() -> BTreeMap<String, usize>,
        now: f64,
    ) -> Option<(UpkeepAction, &'static str)> {
        if self.taken_up {
            return None;
        }
        self.taken_up = true;
        let saved = store::load(cut_off_path).ok().filter(|v| v.is_object() && v["kind"].is_string());
        if saved.is_some() {
            let _ = store::save(cut_off_path, &json!({}));
        }
        let candidate = saved.or_else(|| {
            let running = last_board["running"].as_bool().unwrap_or(false);
            let beat = last_board["beat"].as_f64().unwrap_or(0.0);
            let kind = last_board["kind"].as_str()?;
            if running && now - beat <= STALE && matches!(kind, "price" | "public" | "import") {
                Some(json!({"kind": kind, "steps": last_board["steps"], "by": last_board["by"], "time": beat}))
            } else {
                None
            }
        })?;
        let when = candidate["time"].as_f64().unwrap_or(0.0);
        if now - when > STALE {
            return None;
        }
        let own = candidate["by"].as_str() == Some(BY);
        if own && !auto_import {
            return None;
        }
        let by = if own { BY } else { AGAIN };
        let kind = candidate["kind"].as_str().unwrap_or("");
        if kind == "import" || kind == "public" {
            return Some((UpkeepAction::Import, by));
        }
        if kind == "price" {
            let new_items = new_items();
            let steps: Vec<String> = candidate["steps"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|name| new_items.get(*name).copied().unwrap_or(0) > 0)
                .map(str::to_owned)
                .collect();
            if !steps.is_empty() {
                return Some((UpkeepAction::Price(steps), by));
            }
        }
        None
    }

    /// Periodic check: should an automatic import or follow-up pricing run now?
    pub fn due(
        &mut self,
        now: f64,
        busy: bool,
        auto_import: bool,
        account: &str,
        last_import: f64,
        last_search: f64,
        new_public: impl FnOnce() -> BTreeMap<String, usize>,
    ) -> Option<UpkeepAction> {
        if busy || !auto_import || account.is_empty() || now < self.later || now - last_search < QUIET {
            return None;
        }
        if let Some((kind, steps)) = self.interrupted.take() {
            if kind == "price" {
                let new_public = new_public();
                let left: Vec<String> = steps.into_iter().filter(|n| new_public.get(n).copied().unwrap_or(0) > 0).collect();
                if !left.is_empty() {
                    return Some(UpkeepAction::Price(left));
                }
                return None; // priced meanwhile
            } else {
                return Some(UpkeepAction::Import);
            }
        }
        if now - last_import >= EVERY {
            return Some(UpkeepAction::Import);
        }
        few(new_public())
    }

    /// User started a price check: stop our automatic job and remember to resume after `QUIET`.
    pub fn give_way(&mut self, board_path: &Path, outside: Option<&Value>, now: f64) -> bool {
        let Some(board) = outside else { return false };
        if board["by"].as_str() != Some(BY) {
            return false;
        }
        let kind = board["kind"].as_str().unwrap_or("price").to_owned();
        let steps: Vec<String> = board["steps"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect();
        self.interrupted = Some((kind, steps));
        self.later = now + QUIET;
        let _ = stash_jobs::ask_to_stop(board_path, now);
        true
    }

    /// User pressed Stop: stay quiet for `EVERY` (2 hours).
    pub fn stopped(&mut self, now: f64) {
        self.interrupted = None;
        self.later = now + EVERY;
    }

    /// Automatic job ended: if it failed without us interrupting it, back off for `AFTER_FAIL`.
    pub fn ended(&mut self, state: &Value, now: f64, new_public: impl FnOnce() -> BTreeMap<String, usize>) -> Option<UpkeepAction> {
        if state["by"].as_str() != Some(BY) {
            return None;
        }
        if state["failed"].as_bool().unwrap_or(false) {
            if self.interrupted.is_none() {
                self.later = self.later.max(now + AFTER_FAIL);
            }
            return None;
        }
        if state["kind"].as_str() == Some("import") { few(new_public()) } else { None }
    }
}

/// Prices what is new, unless it is so much that the user has to start it.
fn few(new: BTreeMap<String, usize>) -> Option<UpkeepAction> {
    (1..=LIMIT).contains(&new.values().sum()).then(|| UpkeepAction::Price(new.into_keys().collect()))
}
