// SPDX-License-Identifier: AGPL-3.0-only
//! Which version this is, and whether a newer one was released on GitHub. Asked at most once a day; nothing about the user is sent.
use crate::store;
use regex::Regex;
use serde_json::json;
use std::path::Path;

const DAY: f64 = 24.0 * 3600.0;
pub const LATEST: &str = "https://api.github.com/repos/saitatter/poe2-tools/releases/latest";

/// Asks GitHub for the latest release; 404 (no release yet) returns an empty Release.
pub fn ask_github() -> Result<Release, String> {
    let agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(15))).build().new_agent();
    let reply = agent
        .get(LATEST)
        .header("User-Agent", "poe2-tools")
        .header("Accept", "application/vnd.github+json")
        .config()
        .http_status_as_error(false)
        .build()
        .call()
        .map_err(|e| e.to_string())?;
    let status = reply.status().as_u16();
    if status == 404 {
        return Ok(Release { version: String::new(), page: String::new() });
    }
    if status >= 400 {
        return Err(format!("GitHub returned HTTP {status}"));
    }
    let body = reply.into_body().read_to_string().map_err(|e| e.to_string())?;
    let data: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    Ok(Release { version: data["tag_name"].as_str().unwrap_or("").to_owned(), page: data["html_url"].as_str().unwrap_or("").to_owned() })
}

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub page: String,
}

/// From pyproject.toml, which every release changes; "" when it is missing there.
pub fn current() -> &'static str {
    let line = include_str!("../../../../pyproject.toml").lines().find_map(|line| line.strip_prefix("version = \""));
    line.and_then(|rest| rest.split('"').next()).unwrap_or("")
}

/// [1, 2, 3] of "v1.2.3"; None for anything else, such as a version for testers.
pub fn numbers(version: &str) -> Option<[u64; 3]> {
    let found = Regex::new(r"^v?([0-9]+)\.([0-9]+)\.([0-9]+)$").unwrap().captures(version)?;
    Some([found[1].parse().ok()?, found[2].parse().ok()?, found[3].parse().ok()?])
}

/// A released version newer than `current`. kept: the document with the last answer. Without an answer it is asked again at the next start.
pub fn newer(kept: &Path, current: &str, ask: impl FnOnce() -> Result<Release, String>, now: f64) -> Option<Release> {
    let mut last = store::load(kept).ok()?;
    if !(0.0..DAY).contains(&(now - last["time"].as_f64().unwrap_or(0.0))) {
        let Release { version, page } = ask().ok()?;
        last = json!({"version": version, "page": page, "time": now});
        store::save(kept, &last).ok()?;
    }
    let (version, page) = (last["version"].as_str()?, last["page"].as_str()?);
    let good = numbers(version)? > numbers(current)? && page.starts_with("https://github.com/"); // it is opened in the browser
    good.then(|| Release { version: version.trim_start_matches('v').into(), page: page.into() })
}
