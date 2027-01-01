// SPDX-License-Identifier: AGPL-3.0-only
//! Saved Path of Building files: finding, reading and combining them.
use crate::pob_engine;
use regex::Regex;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::LazyLock,
};

macro_rules! pat {
    ($name:ident, $re:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($re).unwrap());
    };
}
pat!(ACTIVE_SET, r#"<Items[^>]*\bactiveItemSet="([^"]+)""#);
pat!(ITEM_TAG, r#"(?s)<Item\b[^>]*\bid="([^"]+)"[^>]*>(.*?)</Item>"#);
pat!(ITEM_SET, r#"(?s)<ItemSet\b([^>]*)>(.*?)</ItemSet>"#);
pat!(SLOT_TAG, r#"<Slot\b([^>]*)/?>"#);
pat!(ATTR_ID, r#"\bid="([^"]+)""#);
pat!(ATTR_TITLE, r#"\btitle="([^"]+)""#);
pat!(ATTR_NAME, r#"\bname="([^"]+)""#);
pat!(ATTR_ITEM_ID, r#"\bitemId="([^"]+)""#);
pat!(CONFIG_BLOCK, r#"(?s)<Config\b[^>]*>.*?</Config>"#);

pub fn build_path(builds_dir: &Path, working: &Path, name: &str) -> Result<PathBuf, String> {
    if name == "working" {
        if !working.is_file() {
            return Err("there is no working copy: make one with wear_items".into());
        }
        return Ok(working.to_path_buf());
    }
    for cand in [PathBuf::from(name), builds_dir.join(name), builds_dir.join(format!("{name}.xml"))] {
        if cand.is_absolute() && cand.is_file() {
            return Ok(cand);
        }
    }
    Err(format!("build not found: {name} (see list_builds)"))
}

pub fn load(builds_dir: &Path, working: &Path, name: &str) -> Result<Vec<u8>, String> {
    pob_engine::load_build(&build_path(builds_dir, working, name)?)
}

/// The build named in the settings, from the folder of Path of Building.
pub fn chosen(settings: &crate::config::Settings) -> Result<Vec<u8>, String> {
    if settings.build.is_empty() {
        return Err("name your build in the Settings first".into());
    }
    load(&crate::character::pob_sync::user_dir().join("Builds"), &settings.home.join("data").join("working.xml"), &settings.build)
}

fn items_map(xml: &str) -> HashMap<String, String> {
    ITEM_TAG.captures_iter(xml).map(|c| (c[1].to_owned(), c[2].trim().to_owned())).collect()
}

fn slots_from(body: &str, texts: &HashMap<String, String>) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for cap in SLOT_TAG.captures_iter(body) {
        let attrs = &cap[1];
        if let (Some(name), Some(item_id)) = (ATTR_NAME.captures(attrs).map(|c| c[1].to_owned()), ATTR_ITEM_ID.captures(attrs).map(|c| c[1].to_owned()))
            && let Some(text) = texts.get(&item_id)
            && !text.is_empty()
        {
            out.insert(name, text.clone());
        }
    }
    out
}

/// {slot: item text} of the active item set.
pub fn worn(xml: &str) -> HashMap<String, String> {
    let texts = items_map(xml);
    let active_id = ACTIVE_SET.captures(xml).map(|c| c[1].to_owned());
    let sets: Vec<(Option<String>, String)> = ITEM_SET.captures_iter(xml).map(|c| (ATTR_ID.captures(&c[1]).map(|m| m[1].to_owned()), c[2].to_owned())).collect();
    let chosen = active_id.as_ref().and_then(|aid| sets.iter().find(|(id, _)| id.as_ref() == Some(aid))).or_else(|| sets.first());
    chosen.map_or_else(HashMap::new, |(_, body)| slots_from(body, &texts))
}

/// {slot: item text} of a named item set (by title).
pub fn worn_set(xml: &str, title: &str) -> HashMap<String, String> {
    let texts = items_map(xml);
    for cap in ITEM_SET.captures_iter(xml) {
        let t = ATTR_TITLE.captures(&cap[1]).map(|c| c[1].to_owned()).unwrap_or_else(|| "Default".into());
        if t == title {
            return slots_from(&cap[2], &texts);
        }
    }
    HashMap::new()
}

/// target_xml with the equipment, charms, flasks and settings of source_xml in the item set of a loadout.
/// Jewels stay as they are, because their sockets belong to the tree.
pub fn dress(target_xml: &str, source_xml: &str, loadout: &str) -> Result<String, String> {
    let mut titles = vec![];
    let mut chosen_span = None;
    for cap in ITEM_SET.captures_iter(target_xml) {
        let t = ATTR_TITLE.captures(&cap[1]).map(|c| c[1].to_owned()).unwrap_or_else(|| "Default".into());
        if t == loadout && chosen_span.is_none() {
            chosen_span = Some((cap.get(0).unwrap().start(), cap.get(0).unwrap().end(), cap[1].to_owned(), cap[2].to_owned()));
        }
        titles.push(t);
    }
    let Some((set_start, set_end, set_attrs, set_body)) = chosen_span else {
        return Err(format!("no loadout {loadout}: use one of {}", titles.join(", ")));
    };
    let mut max_id: u32 = ITEM_TAG.captures_iter(target_xml).filter_map(|c| c[1].parse::<u32>().ok()).max().unwrap_or(0);
    let source_worn = worn(source_xml);
    let mut new_items_xml = String::new();
    let mut slot_ids: HashMap<String, String> = HashMap::new();
    for (name, text) in &source_worn {
        if name.starts_with("Jewel") {
            continue;
        }
        max_id += 1;
        let id = max_id.to_string();
        new_items_xml.push_str(&format!("<Item id=\"{id}\">\n{text}\n</Item>"));
        slot_ids.insert(name.clone(), id);
    }
    let mut seen_slots = std::collections::HashSet::new();
    let mut new_body = SLOT_TAG
        .replace_all(&set_body, |cap: &regex::Captures| {
            let attrs = &cap[1];
            let Some(name) = ATTR_NAME.captures(attrs).map(|c| c[1].to_owned()) else { return cap[0].to_owned() };
            seen_slots.insert(name.clone());
            if name.starts_with("Jewel") {
                return cap[0].to_owned();
            }
            let new_id = slot_ids.get(&name).map_or("0", String::as_str);
            if ATTR_ITEM_ID.is_match(attrs) {
                format!("<Slot{}/>", ATTR_ITEM_ID.replace(attrs, format!("itemId=\"{new_id}\"")))
            } else {
                format!("<Slot name=\"{name}\" itemId=\"{new_id}\"/>")
            }
        })
        .into_owned();
    for (name, id) in &slot_ids {
        if !seen_slots.contains(name) {
            new_body.push_str(&format!("<Slot name=\"{name}\" itemId=\"{id}\"/>"));
        }
    }
    let mut out = format!("{}<ItemSet{set_attrs}>{new_body}</ItemSet>{}", &target_xml[..set_start], &target_xml[set_end..]);
    if let Some(items_open) = out.find("<Items")
        && let Some(gt) = out[items_open..].find('>')
    {
        let pos = items_open + gt + 1;
        out.insert_str(pos, &new_items_xml);
    }
    if let Some(src_cfg) = CONFIG_BLOCK.find(source_xml) {
        if CONFIG_BLOCK.is_match(&out) {
            out = CONFIG_BLOCK.replace(&out, src_cfg.as_str()).into_owned();
        } else if let Some(end) = out.rfind("</PathOfBuilding2>") {
            out.insert_str(end, src_cfg.as_str());
        }
    }
    Ok(out)
}
