// SPDX-License-Identifier: AGPL-3.0-only
//! Putting items and runes onto a working copy of the build.
use crate::{
    measure::TempTextFile,
    pob_engine::Runner,
    trade::{check_set, listings::pob_text},
};
use std::{collections::BTreeMap, fs, path::Path};

/// "Greater Adept Rune @ Body Armour 2" -> "Body Armour\t2\tGreater Adept Rune"
pub fn augment(text: &str) -> Result<String, String> {
    let Some((name, place)) = text.split_once('@') else {
        return Err("write an augment as: Greater Adept Rune @ Body Armour 1".into());
    };
    let (name, place) = (name.trim(), place.trim());
    let (slot, number) = match place.rsplit_once(' ') {
        Some((s, n)) if !s.is_empty() && n.chars().all(|c| c.is_ascii_digit()) && s != "Ring" && !(place.starts_with("Weapon") && place.matches(' ').count() == 1) => {
            (s, n)
        }
        _ => (place, "1"),
    };
    if name.is_empty() || slot.is_empty() {
        return Err("write an augment as: Greater Adept Rune @ Body Armour 1".into());
    }
    Ok(format!("{slot}\t{number}\t{name}"))
}

pub fn wear(engine: &mut dyn Runner, xml: &[u8], items: &[String], augments: &[String], data_folder: &Path, working_path: &Path) -> Result<String, String> {
    if items.is_empty() && augments.is_empty() {
        return Err("give items or augments to put on".into());
    }
    let mut texts = vec![];
    for item in items {
        let (_, slot, mut body, entry) = check_set::parse(item, data_folder)?;
        if let Some(ref e) = entry
            && body == pob_text(&e["item"], false)
        {
            body = pob_text(&e["item"], true);
        }
        texts.push(format!("{slot}\n{body}"));
    }
    let aug_lines: Vec<String> = augments.iter().map(|a| augment(a)).collect::<Result<_, _>>()?;
    if let Some(parent) = working_path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let first = TempTextFile::write(&texts).map_err(|e| e.to_string())?;
    let second = TempTextFile::write(&aug_lines).map_err(|e| e.to_string())?;
    let mut args = BTreeMap::new();
    if !texts.is_empty() {
        args.insert("items".into(), first.slash());
    }
    if !aug_lines.is_empty() {
        args.insert("augments".into(), second.slash());
    }
    args.insert("out".into(), working_path.to_string_lossy().replace('\\', "/"));
    let out = engine.run("wear.lua", xml, &args)?;
    let mut lines = vec![];
    for line in out.lines() {
        let r: Vec<&str> = line.split('\t').collect();
        if r.first() == Some(&"worn") && r.len() >= 4 {
            lines.push(format!("{}: {}, instead of {}", r[1], r[2], r[3]));
        } else if r.len() >= 5 {
            lines.push(format!("{} socket {}: {}, instead of {}", r[1], r[2], r[3], r[4]));
        }
    }
    lines.push("Saved as a working copy. Pass build=\"working\" to the other tools; the saved build is unchanged.".into());
    Ok(lines.join("\n"))
}
