// SPDX-License-Identifier: AGPL-3.0-only
//! The game's own pictures: of the orbs that prices are given in, and of the pages in the menu.
use crate::trade::{Market, Result, TRADE};
use sha1::{Digest, Sha1};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};

pub const ORBS: [(&str, &str); 3] = [("ex", "exalted"), ("chaos", "chaos"), ("div", "divine")];
pub const PAGES: [(&str, &str); 6] = [
    ("page_waystones", "waystone-15"),
    ("page_expedition", "expedition-logbook"),
    ("page_todo", "wisdom"),
    ("page_wealth", "mirror"),
    ("page_sales", "eternal-gold"),
    ("page_temple", "vaal"),
];
/// The trade site has no picture of the stash.
const STASH: &str = "https://cdn.poe2db.tw/image/Art/2DItems/Hideout/Stash.webp";
pub const IMAGES: &str = "https://web.poecdn.com";
const MOST_ITEM: usize = 2_000_000;

/// The bytes of one picture of GGG's image server, or None when the address is not one or it is not a PNG.
pub fn download(address: &str) -> Option<Vec<u8>> {
    if !address.starts_with(&format!("{IMAGES}/")) {
        return None;
    }
    let agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(30))).build().new_agent();
    let response = agent.get(address).header("User-Agent", "stash-window").call().ok()?;
    let mut data = vec![];
    response.into_body().into_reader().take(MOST_ITEM as u64).read_to_end(&mut data).ok()?;
    (data.starts_with(b"\x89PNG") && data.len() < MOST_ITEM).then_some(data)
}

/// The file that keeps the picture of an item, fetched when it is not there yet; None when there is none to have.
pub fn item_picture(address: &str, folder: &Path, get: &dyn Fn(&str) -> Option<Vec<u8>>) -> Option<PathBuf> {
    if address.is_empty() {
        return None;
    }
    let hash: String = Sha1::digest(address.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let path = folder.join(format!("{}.png", &hash[..20]));
    if !path.exists() {
        let data = get(address)?;
        let _ = fs::create_dir_all(folder);
        fs::write(&path, data).ok()?;
    }
    Some(path)
}

/// The file names, without the ending, of all pictures of orbs and pages.
pub fn names() -> impl Iterator<Item = &'static str> {
    ORBS.iter().chain(&PAGES).map(|(word, _)| *word).chain(["page_stash"])
}

pub fn missing(folder: &Path) -> Vec<&'static str> {
    names().filter(|word| !folder.join(format!("{word}.png")).exists()).collect()
}

fn fetch_stash(path: &Path) -> Option<()> {
    let agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(30))).build().new_agent();
    let mut data = vec![];
    agent.get(STASH).header("User-Agent", "stash-window").call().ok()?.into_body().into_reader().take(MOST_ITEM as u64).read_to_end(&mut data).ok()?;
    image::load_from_memory(&data).ok()?.to_rgba8().save(path).ok()
}

/// Downloads the pictures that are not there yet.
pub fn fetch(folder: &Path, market: &mut Market) -> Result<()> {
    let gone = missing(folder);
    if gone.is_empty() {
        return Ok(());
    }
    let _ = fs::create_dir_all(folder);
    if gone.contains(&"page_stash") {
        let _ = fetch_stash(&folder.join("page_stash.png")); // the others do not depend on it
    }
    let wanted: std::collections::HashMap<&str, &str> = ORBS.iter().chain(PAGES.iter()).filter(|(word, _)| gone.contains(word)).map(|(word, id)| (*id, *word)).collect();
    if wanted.is_empty() {
        return Ok(());
    }
    let data = market.site.get(&format!("{TRADE}/data/static"), None, Some("data"))?;
    for group in data["result"].as_array().into_iter().flatten() {
        for entry in group["entries"].as_array().into_iter().flatten() {
            if let (Some(id), Some(img)) = (entry["id"].as_str(), entry["image"].as_str())
                && let Some(&word) = wanted.get(id)
                && img.starts_with('/')
                && let Some(bytes) = download(&format!("{IMAGES}{img}"))
            {
                let _ = fs::write(folder.join(format!("{word}.png")), bytes);
            }
        }
    }
    Ok(())
}
