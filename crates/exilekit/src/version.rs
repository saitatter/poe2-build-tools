// SPDX-License-Identifier: AGPL-3.0-only
//! Which version this is, and whether a newer one was released on GitHub. Asked at most once a day; nothing about the user is sent.
use crate::{store, update};
use regex::Regex;
use serde_json::{Value, json};
use std::path::Path;

const DAY: f64 = 24.0 * 3600.0;
pub const LATEST: &str = "https://api.github.com/repos/saitatter/ExileKit/releases/latest";

/// Asks GitHub for the latest release; 404 (no release yet) returns an empty Release.
pub fn ask_github() -> Result<Release, String> {
    let agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(15))).build().new_agent();
    let reply = agent
        .get(LATEST)
        .header("User-Agent", "exilekit")
        .header("Accept", "application/vnd.github+json")
        .config()
        .http_status_as_error(false)
        .build()
        .call()
        .map_err(|e| e.to_string())?;
    let status = reply.status().as_u16();
    if status == 404 {
        return Ok(Release { version: String::new(), page: String::new(), installer: None });
    }
    if status >= 400 {
        return Err(format!("GitHub returned HTTP {status}"));
    }
    let body = reply.into_body().read_to_string().map_err(|e| e.to_string())?;
    Ok(release_of(&serde_json::from_str(&body).map_err(|e| e.to_string())?))
}

/// A release as GitHub describes it.
pub fn release_of(data: &Value) -> Release {
    let text = |key: &str| data[key].as_str().unwrap_or("").to_owned();
    let file = data["assets"].as_array().into_iter().flatten().find(|file| file["name"] == update::INSTALLER);
    let installer = file
        .and_then(|file| installer_of(&json!({"url": file["browser_download_url"], "size": file["size"], "sha256": file["digest"].as_str()?.strip_prefix("sha256:")?})));
    Release { version: text("tag_name"), page: text("html_url"), installer }
}

/// The installer of a release, if it is a file of this project with a checksum: it is going to be started.
fn installer_of(kept: &Value) -> Option<Installer> {
    let (url, size, sha256) = (kept["url"].as_str()?, kept["size"].as_u64()?, kept["sha256"].as_str()?.to_lowercase());
    let ours = url.get(..update::FILES.len()).is_some_and(|start| start.eq_ignore_ascii_case(update::FILES)); // GitHub minds no capitals
    let good = ours && size > 0 && sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit());
    good.then(|| Installer { url: url.into(), size, sha256 })
}

#[derive(Debug, Clone, PartialEq)]
pub struct Installer {
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub page: String,
    /// None when the release has none that can be checked.
    pub installer: Option<Installer>,
}

/// From pyproject.toml, which every release changes; "" when it is missing there.
pub fn current() -> &'static str {
    let line = include_str!("../../../pyproject.toml").lines().find_map(|line| line.strip_prefix("version = \""));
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
        let Release { version, page, installer } = ask().ok()?;
        let installer = installer.map(|i| json!({"url": i.url, "size": i.size, "sha256": i.sha256}));
        last = json!({"version": version, "page": page, "installer": installer, "time": now});
        store::save(kept, &last).ok()?;
    }
    let (version, page) = (last["version"].as_str()?, last["page"].as_str()?);
    let good = numbers(version)? > numbers(current)? && page.starts_with("https://github.com/"); // it is opened in the browser
    good.then(|| Release { version: version.trim_start_matches('v').into(), page: page.into(), installer: installer_of(&last["installer"]) })
}
