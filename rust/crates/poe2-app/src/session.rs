// SPDX-License-Identifier: AGPL-3.0-only
//! Sales history session state and rate-limit controller matching `poe2/app/session.py`.
use poe2::{stash_jobs, store};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub const SITE: &str = "https://www.pathofexile.com";
pub const EVERY: f64 = 30.0 * 60.0;
pub const MOST: usize = 8;
pub const SPAN: f64 = 3.0 * 3600.0;
pub const LOCKED: f64 = 3600.0;
pub const HOSTS: &[&str] = &[
    "pathofexile.com",
    "steamcommunity.com",
    "steampowered.com",
    "epicgames.com",
    "sonyentertainmentnetwork.com",
    "playstation.com",
    "live.com",
    "xbox.com",
    "microsoftonline.com",
];

pub fn allowed(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    HOSTS.iter().any(|&name| lower == name || lower.ends_with(&format!(".{name}")))
}

#[derive(Debug, Clone)]
pub struct HistoryAnswer {
    pub status: u16,
    pub body: String,
    pub wait: Option<String>,
}

pub struct Session {
    pub state_path: PathBuf,
    pub last_path: PathBuf,
    pub state: Value,
    pub words: String,
    pub busy: bool,
    pub window_open: bool,
}

impl Session {
    pub fn open(state_path: PathBuf, last_path: PathBuf) -> Self {
        let state = store::load(&state_path).unwrap_or_else(|_| json!({}));
        Session { state_path, last_path, state, words: String::new(), busy: false, window_open: false }
    }

    pub fn logged_in(&self) -> bool {
        self.state["login"].as_bool().unwrap_or(false)
    }

    pub fn last(&self) -> Option<f64> {
        self.state["last"].as_f64().filter(|&t| t > 0.0)
    }

    pub fn keep(&mut self, patch: Value) {
        if let (Some(dst), Some(src)) = (self.state.as_object_mut(), patch.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        } else {
            self.state = patch;
        }
        let _ = store::save(&self.state_path, &self.state);
    }

    pub fn wait(&self, now: f64) -> f64 {
        let asked: Vec<f64> = self.state["asked"].as_array().into_iter().flatten().filter_map(Value::as_f64).filter(|&t| t > now - SPAN).collect();
        let until = self.state["until"].as_f64().unwrap_or(0.0);
        let rate_wait = if asked.len() >= MOST { asked[asked.len() - MOST] + SPAN - now } else { 0.0 };
        0.0_f64.max(until - now).max(rate_wait)
    }

    pub fn is_due(&self, now: f64) -> bool {
        if !self.logged_in() || self.busy || self.window_open || self.wait(now) > 0.0 {
            return false;
        }
        let last_asked = self.state["asked"].as_array().into_iter().flatten().filter_map(Value::as_f64).fold(0.0_f64, f64::max);
        now - last_asked >= EVERY
    }

    pub fn note_asked(&mut self, now: f64) {
        let mut asked: Vec<f64> = self.state["asked"].as_array().into_iter().flatten().filter_map(Value::as_f64).filter(|&t| t > now - SPAN).collect();
        asked.push(now);
        self.keep(json!({"asked": asked}));
    }

    pub fn logout(&mut self, session_folder: &Path) {
        self.keep(json!({"login": false}));
        let _ = std::fs::remove_dir_all(session_folder);
        self.words = "logged out; the recorded sales stay".into();
    }

    /// Process a fetched history response. Returns `Some(parsed_json)` when new history arrived.
    pub fn take(&mut self, answer: &HistoryAnswer, now: f64) -> Option<Value> {
        let status = answer.status;
        let body = answer.body.as_str();
        if status == 429 {
            let secs = answer.wait.as_deref().and_then(|w| w.trim().parse::<f64>().ok()).unwrap_or(LOCKED);
            self.keep(json!({"until": now + secs}));
            self.words = format!("the site locked the history for {}", stash_jobs::clock(self.wait(now)));
            return None;
        }
        if status == 401 || status == 403 {
            let head: String = body.chars().take(500).collect();
            let blocked = head.to_ascii_lowercase().contains("<html");
            if !blocked {
                self.keep(json!({"login": false}));
            }
            self.words =
                if blocked { "the site wants to check the browser: press Log in and let its page load".into() } else { "not logged in to pathofexile.com".into() };
            return None;
        }
        let found: Option<Value> = if status == 200 { serde_json::from_str(body).ok() } else { None };
        let Some(found) = found.filter(|v| v.is_object() && v["result"].is_array()) else {
            let code = if status == 0 { "no connection".into() } else { status.to_string() };
            let snippet: String = body.chars().take(120).collect();
            self.words = format!("the history could not be read ({code}): {snippet}");
            return None;
        };
        self.keep(json!({"login": true, "last": now}));
        self.words.clear();
        let _ = store::save(&self.last_path, &found);
        Some(found)
    }
}
