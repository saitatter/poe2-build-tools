// SPDX-License-Identifier: AGPL-3.0-only
//! Equip several items together in PoB and report the total change.
use super::{
    Market,
    find_upgrades::{RUNES, with_rune},
    listings::pob_text,
};
use crate::{
    config::Settings,
    measure::{CAP, Numbers, TempTextFile, boss, cautions, gains, problems},
    pob_engine::Runner,
    store,
};
use regex::Regex;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::Path,
    sync::LazyLock,
};

static SLOT_HEADER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^slot:\s*(.+)\n").unwrap());

pub type ParsedItem = (String, String, String, Option<Value>);

/// The saved listing with this item name.
pub fn saved(name: &str, data_folder: &Path) -> Result<Value, String> {
    let prefix = data_folder.join("upgrades_");
    let docs = store::documents(&prefix).map_err(|e| e.to_string())?;
    let mut found: HashMap<String, Value> = HashMap::new();
    for doc in docs {
        let data = store::load(&doc).map_err(|e| e.to_string())?;
        if let Some(listings) = data["listings"].as_object() {
            for entry in listings.values() {
                if entry["item"]["name"].as_str().unwrap_or("").eq_ignore_ascii_case(name)
                    && let Some(id) = entry["id"].as_str()
                {
                    found.insert(id.to_owned(), entry.clone());
                }
            }
        }
    }
    if found.is_empty() {
        return Err(format!("no saved listing is called {name}: run find_upgrades first, or pass the item text"));
    }
    if found.len() > 1 {
        return Err(format!("{} saved listings are called {name}: pass the item text", found.len()));
    }
    Ok(found.into_values().next().unwrap())
}

/// `(label, slot or "", PoB text, listing or None)` of one item given as a name, file or item text.
pub fn parse(text: &str, data_folder: &Path) -> Result<ParsedItem, String> {
    let trimmed = text.trim();
    if trimmed.contains('\n') {
        let (slot, body) = if let Some(cap) = SLOT_HEADER.captures(trimmed) {
            (cap[1].trim().to_owned(), trimmed[cap.get(0).unwrap().end()..].to_owned())
        } else {
            (String::new(), trimmed.to_owned())
        };
        let named: Vec<&str> = body.lines().filter(|l| !l.trim().is_empty()).collect();
        let at = named.iter().position(|l| l.starts_with("Rarity:")).unwrap_or(0);
        let label = named.get((at + 1).min(named.len().saturating_sub(1))).map_or("", |s| s.trim()).to_owned();
        return Ok((label, slot, body, None));
    }
    let (left, slot) = trimmed.split_once('@').map_or((trimmed, ""), |(a, b)| (a.trim(), b.trim()));
    let (name, rune) = left.split_once('+').map_or((left, ""), |(a, b)| (a.trim(), b.trim()));
    let path = Path::new(name);
    if path.is_file() {
        let raw = fs::read_to_string(path).map_err(|e| e.to_string())?;
        let body = raw.trim_start_matches('\u{feff}').trim().to_owned();
        if !rune.is_empty() {
            return Err(format!("write the rune in the item text of {name}"));
        }
        let label = path.file_name().and_then(|s| s.to_str()).unwrap_or(name).to_owned();
        return Ok((label, slot.to_owned(), body, None));
    }
    let entry = saved(name, data_folder)?;
    let mut body = pob_text(&entry["item"], false);
    let mut label = name.to_owned();
    if !rune.is_empty() {
        let Some(&(canonical, _)) = RUNES.iter().find(|&&(r, _)| r.eq_ignore_ascii_case(rune)) else {
            let names: Vec<&str> = RUNES.iter().map(|&(r, _)| r).collect();
            return Err(format!("unknown rune {rune}: use one of {}", names.join(", ")));
        };
        let (count, filled) = with_rune(&entry["item"], canonical);
        let Some(filled) = filled.filter(|_| count > 0) else {
            return Err(format!("{name} has no empty socket"));
        };
        body = filled;
        label = format!("{name} + {count} x {canonical}");
    }
    Ok((label, slot.to_owned(), body, Some(entry)))
}

/// What the set breaks, and resistances it leaves under the cap.
pub fn faults(new: &Numbers, old: &Numbers) -> Vec<String> {
    let mut known = problems(new, old);
    for (r, o, n) in [("fire", old.fire, new.fire), ("cold", old.cold, new.cold), ("lightning", old.lightning, new.lightning)] {
        if o <= n && n < CAP {
            known.push(format!("{r} res still {n:.0}"));
        }
    }
    known
}

#[derive(Debug, Clone)]
pub struct PlacedSet {
    pub worn: HashMap<String, String>,
    pub old: Numbers,
    pub ways: Vec<(Vec<String>, Numbers)>,
    pub tree: (u32, u32),
    pub unread: BTreeMap<String, Vec<String>>,
}

/// Wear the items (from `parse()`) in every way they fit.
pub fn place(engine: &mut dyn Runner, xml: &[u8], items: &[ParsedItem], skills: &[String], disabled: &str, extra: &[(&str, &str)]) -> Result<PlacedSet, String> {
    let mut worn = HashMap::new();
    let mut tree = (0u32, 0u32);
    let mut unread: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut results: BTreeMap<usize, (Vec<String>, Numbers)> = BTreeMap::new();
    let joined: Vec<String> = items.iter().map(|(_, slot, body, _)| format!("{slot}\n{body}")).collect();
    let temp = TempTextFile::write(&joined).map_err(|e| e.to_string())?;
    let slash = temp.slash();
    for skill in skills {
        let mut all_extra = vec![("items", slash.as_str())];
        all_extra.extend_from_slice(extra);
        let out = engine.run("set.lua", xml, &boss(skill, disabled, &all_extra))?;
        for line in out.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            match parts.first().copied() {
                Some("worn") if parts.len() >= 3 => {
                    worn.insert(parts[1].to_owned(), parts[2].to_owned());
                }
                Some("tree") if parts.len() >= 3 => {
                    tree = (parts[1].parse().unwrap_or(0), parts[2].parse().unwrap_or(0));
                }
                Some("unread") if parts.len() >= 3 => {
                    let list = unread.entry(parts[1].to_owned()).or_default();
                    if !list.iter().any(|m| m == parts[2]) {
                        list.push(parts[2].to_owned());
                    }
                }
                Some(_) if parts.len() > 3 => {
                    let idx: usize = parts[1].parse().unwrap_or(0);
                    let row = Numbers::from_str_fields(&parts[3..]);
                    let dps_val = row.dps.first().copied().unwrap_or(0.0);
                    let entry = results.entry(idx).or_insert_with(|| {
                        let slots = if parts[2].is_empty() { vec![] } else { parts[2].split('|').map(str::to_owned).collect() };
                        let mut base_row = row.clone();
                        base_row.dps.clear();
                        (slots, base_row)
                    });
                    entry.1.dps.push(dps_val);
                }
                _ => {}
            }
        }
    }
    let old = results.remove(&0).map(|(_, n)| n).ok_or_else(|| "set.lua returned no baseline".to_owned())?;
    let ways = results.into_values().collect();
    Ok(PlacedSet { worn, old, ways, tree, unread })
}

pub fn price_lines(items: &[ParsedItem], slots: &[String], worn: &HashMap<String, String>, mut market: Option<&mut Market>) -> Vec<String> {
    let mut lines = vec![];
    let mut total = 0.0;
    for ((label, _, _, entry), slot) in items.iter().zip(slots) {
        let price = entry.as_ref().and_then(|e| e["listing"]["price"].as_object());
        let mut price_str = String::new();
        if let Some(p) = price
            && let (Some(amt), Some(curr)) = (p.get("amount").and_then(Value::as_f64), p.get("currency").and_then(Value::as_str))
        {
            price_str = format!(" | {amt} {curr}");
            if let Some(m) = market.as_deref_mut()
                && let Ok(Some(rate)) = m.rate(curr)
            {
                total += amt * rate;
            }
        }
        let old_name = worn.get(slot).map_or("", String::as_str);
        lines.push(format!("  {slot:<12} {label}, instead of {old_name}{price_str}"));
    }
    if total > 0.0 {
        lines.push(format!("  listed prices together: ~{total:.0} ex (runes and items without a listing not counted)"));
    }
    lines
}

pub fn change_lines(new: &Numbers, old: &Numbers, skills: &[String], ehp_weight: f64) -> Vec<String> {
    let (dps, ehp, _) = gains(new, old, ehp_weight);
    let mut lines: Vec<String> = skills.iter().zip(&dps).map(|(s, c)| format!("{s:<16} {c:+.1}%")).collect();
    lines.push(format!("{:<16} {ehp:+.1}%", "EHP"));
    let rows: [(&str, f64, f64); 18] = [
        ("Life", old.life, new.life),
        ("Energy shield", old.es, new.es),
        ("Mana", old.mana, new.mana),
        ("Fire res", old.fire, new.fire),
        ("Cold res", old.cold, new.cold),
        ("Lightning res", old.lightning, new.lightning),
        ("Chaos res", old.chaos, new.chaos),
        ("Free spirit", old.spirit, new.spirit),
        ("Str", old.str_stat, new.str_stat),
        ("Dex", old.dex, new.dex),
        ("Int", old.int_stat, new.int_stat),
        ("Move speed %", old.move_speed, new.move_speed),
        ("Charm slots", old.charmslots, new.charmslots),
        ("Mana cost/s", old.manacost, new.manacost),
        ("Mana regen/s", old.manaregen, new.manaregen),
        ("Physical hit", old.physhit, new.physhit),
        ("Chaos hit", old.chaoshit, new.chaoshit),
        ("Elemental hit", old.elementhit, new.elementhit),
    ];
    for (label, o, n) in rows {
        if (n - o).abs() >= 1.0 {
            lines.push(format!("{label:<16} {o:.0} -> {n:.0}"));
        }
    }
    lines
}

pub fn check(engine: &mut dyn Runner, xml: &[u8], texts: &[String], market: Option<&mut Market>, settings: &Settings, data_folder: &Path) -> Result<String, String> {
    let items: Vec<ParsedItem> = texts.iter().map(|t| parse(t, data_folder)).collect::<Result<_, _>>()?;
    if items.is_empty() {
        return Err("no items given".into());
    }
    let found = place(engine, xml, &items, &settings.skills, &settings.disabled_skills, &[])?;
    let old = &found.old;
    let (slots, new) = found
        .ways
        .iter()
        .min_by(|a, b| {
            faults(&a.1, old)
                .len()
                .cmp(&faults(&b.1, old).len())
                .then_with(|| gains(&b.1, old, settings.ehp_weight).2.total_cmp(&gains(&a.1, old, settings.ehp_weight).2))
        })
        .ok_or_else(|| "no valid placement for those items".to_owned())?;
    let mut lines = vec!["Worn together:".into()];
    lines.extend(price_lines(&items, slots, &found.worn, market));
    lines.extend(change_lines(new, old, &settings.skills, settings.ehp_weight));
    let broken = faults(new, old);
    if broken.is_empty() {
        lines.push("Resistances, attributes, spirit, speed and charm slots and jewel limits are all fine.".into());
    } else {
        lines.push(format!("PROBLEMS: {}", broken.join(", ")));
    }
    for c in cautions(new, old) {
        lines.push(format!("CAREFUL: {c}"));
    }
    for (key, ms) in &found.unread {
        if let Ok(idx) = key.parse::<usize>()
            && let Some(item) = items.get(idx.saturating_sub(1))
        {
            lines.push(format!("Not counted by PoB on {}: {}", item.0, ms.join(" / ")));
        }
    }
    let off = if settings.disabled_skills.is_empty() { "nothing" } else { &settings.disabled_skills };
    lines.push(format!("PoB numbers against a Pinnacle boss with {off} off."));
    Ok(lines.join("\n"))
}
