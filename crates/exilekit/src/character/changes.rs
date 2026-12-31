// SPDX-License-Identifier: AGPL-3.0-only
//! Any changes of the build measured together: items, runes, passives, instilled notable, supports, skills, levels, quality.
use super::wear::augment;
use crate::{store, trade::listings::pob_text};
use regex::Regex;
use serde_json::Value;
use std::{path::Path, sync::LazyLock};

const ORDER: [&str; 4] = ["item", "rune", "refund", "take"];
const KINDS: [&str; 13] = ["item", "rune", "refund", "take", "instill", "supports", "skill", "off", "on", "gem level", "gem quality", "quality", "catalyst"];

static PLACED_ITEM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)^(.*\n.*?)\s*@\s*([A-Z][\w ]+)$").unwrap());
static SLOT_LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^slot:\s*(.+)\n").unwrap());
static SKILL_LVL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(.*?)(?:\s+(\d+))?$").unwrap());

#[derive(Debug, Clone)]
pub struct ChangeRow {
    pub kind: String,
    pub name: String,
    pub step: (String, String, String),
    pub entry: Option<Value>,
}

fn find_saved(name: &str, folder: Option<&Path>) -> Result<Value, String> {
    let Some(dir) = folder else {
        return Err(format!("no saved listing is called {name}: run find_upgrades first, or pass the item text"));
    };
    let mut found: Vec<Value> = vec![];
    for doc in store::documents(dir.join("upgrades_")).unwrap_or_default() {
        if let Ok(saved) = store::load(doc)
            && let Some(listings) = saved["listings"].as_object()
        {
            for entry in listings.values() {
                if entry["item"]["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name)) {
                    found.push(entry.clone());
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
    Ok(found.remove(0))
}

fn parse_item_arg(text: &str, folder: Option<&Path>) -> Result<(String, String, String, Option<Value>), String> {
    let text = text.trim();
    if text.contains('\n') {
        let (slot, body) = if let Some(cap) = SLOT_LINE.captures(text) { (cap[1].trim().to_owned(), &text[cap.get(0).unwrap().end()..]) } else { (String::new(), text) };
        let named: Vec<&str> = body.lines().filter(|l| !l.trim().is_empty()).collect();
        let at = named.iter().position(|l| l.starts_with("Rarity:")).unwrap_or(0);
        let label = named.get((at + 1).min(named.len().saturating_sub(1))).copied().unwrap_or("").trim().to_owned();
        return Ok((label, slot, body.to_owned(), None));
    }
    let (name_part, slot) = text.split_once('@').map_or((text, ""), |(a, b)| (a.trim(), b.trim()));
    let (name, _rune) = name_part.split_once('+').map_or((name_part, ""), |(a, b)| (a.trim(), b.trim()));
    if Path::new(name).is_file() {
        let body = std::fs::read_to_string(name).map_err(|e| e.to_string())?.trim().to_owned();
        let label = Path::new(name).file_name().unwrap_or_default().to_string_lossy().into_owned();
        return Ok((label, slot.to_owned(), body, None));
    }
    let entry = find_saved(name, folder)?;
    let body = pob_text(&entry["item"], true);
    Ok((name.to_owned(), slot.to_owned(), body, Some(entry)))
}

pub fn read(text: &str, folder: Option<&Path>) -> Result<ChangeRow, String> {
    let trimmed = text.trim();
    let Some((raw_kind, raw_rest)) = trimmed.split_once(':') else {
        return Err(format!("not a change: {}. Write one of {}, then a colon and what it is about", &trimmed[..trimmed.len().min(60)], KINDS.join(", ")));
    };
    let kind = raw_kind.trim().to_lowercase();
    let rest = raw_rest.trim();
    if !KINDS.contains(&kind.as_str()) || rest.is_empty() {
        return Err(format!("not a change: {}. Write one of {}, then a colon and what it is about", &trimmed[..trimmed.len().min(60)], KINDS.join(", ")));
    }
    match kind.as_str() {
        "item" => {
            let (raw_body, explicit_slot) =
                if let Some(cap) = PLACED_ITEM.captures(rest) { (cap[1].to_owned(), Some(cap[2].trim().to_owned())) } else { (rest.to_owned(), None) };
            let (label, parsed_slot, body, entry) = parse_item_arg(&raw_body, folder)?;
            let slot = explicit_slot.unwrap_or(parsed_slot);
            Ok(ChangeRow { kind, name: label, step: ("item".into(), slot, body), entry })
        }
        "rune" => {
            let tab = augment(rest)?;
            let mut parts = tab.split('\t');
            let slot = parts.next().unwrap_or("").to_owned();
            let num = parts.next().unwrap_or("1");
            let name = parts.next().unwrap_or("").to_owned();
            Ok(ChangeRow { kind, name: name.clone(), step: ("augment".into(), slot, format!("{num} {name}")), entry: None })
        }
        "catalyst" => {
            let (name, slot) = rest.split_once('@').map_or((rest, ""), |(a, b)| (a.trim(), b.trim()));
            Ok(ChangeRow { kind, name: rest.into(), step: ("catalyst".into(), slot.into(), name.into()), entry: None })
        }
        "supports" | "gem level" => {
            let Some((gem, value)) = rest.split_once('=') else {
                let ex = if kind == "supports" { "supports: Lightning Arrow = Rapid Attacks II, Fork" } else { "gem level: Lightning Arrow = 21" };
                return Err(format!("write it as: {ex}"));
            };
            let (gem, value) = (gem.trim(), value.trim());
            if gem.is_empty() || value.is_empty() || (kind == "gem level" && !value.chars().all(|c| c.is_ascii_digit())) {
                let ex = if kind == "supports" { "supports: Lightning Arrow = Rapid Attacks II, Fork" } else { "gem level: Lightning Arrow = 21" };
                return Err(format!("write it as: {ex}"));
            }
            let step_kind = if kind == "supports" { "supports" } else { "level" };
            Ok(ChangeRow { kind, name: rest.into(), step: (step_kind.into(), gem.into(), value.into()), entry: None })
        }
        "skill" => {
            let cap = SKILL_LVL.captures(rest).unwrap();
            let name = cap[1].trim().to_owned();
            let lvl = cap.get(2).map_or(String::new(), |m| m.as_str().to_owned());
            Ok(ChangeRow { kind, name: rest.into(), step: ("skill".into(), name, lvl), entry: None })
        }
        other => {
            let step_kind = match other {
                "gem quality" => "quality".to_owned(),
                "quality" => "gear quality".to_owned(),
                x => x.to_owned(),
            };
            Ok(ChangeRow { kind, name: rest.into(), step: (step_kind, rest.into(), String::new()), entry: None })
        }
    }
}

pub fn in_order(mut rows: Vec<ChangeRow>) -> Vec<ChangeRow> {
    rows.sort_by_key(|r| ORDER.iter().position(|&k| k == r.kind).unwrap_or(ORDER.len()));
    rows
}

pub type SplitResult = (Vec<Vec<String>>, std::collections::HashMap<usize, Vec<(String, String)>>);

pub fn split(text: &str) -> SplitResult {
    let mut lines = vec![];
    let mut notes: std::collections::HashMap<usize, Vec<(String, String)>> = std::collections::HashMap::new();
    for line in text.lines() {
        let parts: Vec<String> = line.split('\t').map(str::to_owned).collect();
        if parts.first().map(String::as_str) == Some("note") && parts.len() >= 4 {
            let idx: usize = parts[1].parse().unwrap_or(0);
            notes.entry(idx).or_default().push((parts[2].clone(), parts[3].clone()));
        } else {
            lines.push(parts);
        }
    }
    (lines, notes)
}

#[allow(clippy::too_many_arguments)]
pub fn value(
    engine: &mut dyn crate::pob_engine::Runner,
    xml: &[u8],
    market: &mut crate::trade::Market,
    texts: &[String],
    conditions: &str,
    sometimes: &str,
    uptime: f64,
    save: bool,
    settings: &crate::config::Settings,
    working_path: &Path,
) -> Result<String, String> {
    use crate::measure::{HIT, TempTextFile, boss, cautions, change, combined, gains, legend, percent, states};
    use crate::trade::check_set;
    let folder = Some(market.site.data.as_path());
    let rows = in_order(texts.iter().map(|t| read(t, folder)).collect::<Result<Vec<_>, _>>()?);
    if rows.is_empty() {
        return Err("no changes given".into());
    }
    let step_lines: Vec<String> = rows.iter().map(|r| format!("{}\t{}\t{}", r.step.0, r.step.1, r.step.2)).collect();
    let temp = TempTextFile::write(&step_lines).map_err(|e| e.to_string())?;
    let slash = temp.slash();
    let mut found = vec![];
    for state in states(conditions, sometimes) {
        let mut per_skill = vec![];
        for skill in &settings.skills {
            let out = engine
                .run("together.lua", xml, &boss(skill, &settings.disabled_skills, &[("steps", &slash), ("conditions", &state)]))
                .map_err(|e| Regex::new(r"^.*?\.lua:\d+: ").unwrap().replace(&e, "").into_owned())?;
            per_skill.push(split(&out));
        }
        found.push(per_skill);
    }
    let hit_cond = if conditions.is_empty() { HIT.to_owned() } else { format!("{conditions},{HIT}") };
    let first_skill = settings.skills.first().map(String::as_str).unwrap_or("");
    let (hit_lines, _) = split(&engine.run("together.lua", xml, &boss(first_skill, &settings.disabled_skills, &[("steps", &slash), ("conditions", &hit_cond)]))?);
    let step_count = rows.len() + 1;
    let numbers: Vec<_> = (0..step_count).map(|n| combined(&found[0].iter().map(|(l, _)| l[n].clone()).collect::<Vec<_>>(), 1)).collect();
    let damage: Vec<Vec<Vec<f64>>> =
        found.iter().map(|state| (0..step_count).map(|n| state.iter().map(|(l, _)| l[n][1].parse().unwrap_or(0.0)).collect()).collect()).collect();
    let hit: Vec<_> = hit_lines.iter().map(|l| combined(std::slice::from_ref(l), 1)).collect();
    let notes = &found[0][0].1;
    let (known, problem): (std::collections::HashMap<String, f64>, String) = match market.ninja() {
        Ok(m) => (m.iter().map(|(k, &v)| (k.clone(), v)).collect(), String::new()),
        Err(e) => (std::collections::HashMap::new(), format!("\nNo prices: {e}")),
    };
    let tough: Vec<f64> = (0..step_count).map(|n| gains(&numbers[n], &numbers[0], settings.ehp_weight).1.min(gains(&hit[n], &hit[0], settings.ehp_weight).1)).collect();
    let base_dmg: Vec<Vec<f64>> = damage.iter().map(|st| st[0].clone()).collect();
    let total: Vec<Vec<f64>> = (0..step_count)
        .map(|n| {
            let now_d: Vec<Vec<f64>> = damage.iter().map(|st| st[n].clone()).collect();
            change(&now_d, &base_dmg)
        })
        .collect();
    let mut lines = vec!["One after another (total change after each step):".to_owned()];
    let mut spent = 0.0;
    let mut unknown = vec![];
    let mut points = 0i32;
    let disabled_list: Vec<&str> = settings.disabled_skills.split(',').collect();
    for (idx, row) in rows.iter().enumerate() {
        let n = idx + 1;
        let said = notes.get(&n).map(Vec::as_slice).unwrap_or(&[]);
        let cost = match row.kind.as_str() {
            "take" | "refund" | "off" | "on" => Some(0.0),
            _ if row.entry.is_some() => {
                let p = &row.entry.as_ref().unwrap()["listing"]["price"];
                p["amount"].as_f64().and_then(|amt| market.rate(p["currency"].as_str().unwrap_or("")).ok().flatten().map(|r| amt * r))
            }
            "rune" => known.get(&row.name.to_lowercase()).copied(),
            "instill" => said.iter().find(|(k, _)| k == "recipe").and_then(|(_, w)| super::instills::cost(&w.split('+').map(str::to_owned).collect::<Vec<_>>(), &known)),
            _ => None,
        };
        if let Some(c) = cost {
            spent += c;
        } else {
            unknown.push(row.name.clone());
        }
        for (k, w) in said {
            if k == "points" {
                points += w.parse::<i32>().unwrap_or(0);
            }
        }
        let own_d = total[n][0] - total[n - 1][0];
        let own_e = tough[n] - tough[n - 1];
        let cost_s = cost.filter(|&c| c != 0.0).map_or(String::new(), |c| format!(" | ~{c:.0} ex"));
        lines.push(format!("  {}: {} | damage {}, EHP {:+.1}% | this step {own_d:+.1} and {own_e:+.1}{cost_s}", row.kind, row.name, percent(&total[n]), tough[n]));
        for (k, w) in said {
            if k == "says" {
                lines.push(format!("      {w}"));
            }
        }
        if row.kind == "on" && disabled_list.contains(&row.name.as_str()) {
            lines.push("      CAREFUL: it is among the disabled skills of config.json because it does not work all the time; this counts it as if it did".into());
        }
        if own_d <= -1.0 && own_e <= 1.0 && !matches!(row.kind.as_str(), "off" | "refund") {
            lines.push("      CAREFUL: this one makes the rest worse".into());
        }
    }
    let (old, new) = (&numbers[0], numbers.last().unwrap());
    let un_s = if unknown.is_empty() { String::new() } else { format!(", without a price: {}", unknown.join(", ")) };
    let pt_s = if points != 0 { format!("; {points:+} passive points") } else { String::new() };
    lines.push(format!("All of it: ~{spent:.0} ex{un_s}{pt_s}"));
    for (s, d) in settings.skills.iter().zip(new.dps.iter().zip(&old.dps).map(|(&n, &o)| if o != 0.0 { (n / o - 1.0) * 100.0 } else { 0.0 })) {
        lines.push(format!("  {s:<16} {d:+.1}%"));
    }
    for row_line in check_set::change_lines(new, old, &settings.skills, settings.ehp_weight).into_iter().skip(settings.skills.len() + 1) {
        lines.push(format!("  {row_line}"));
    }
    let mut broken = check_set::faults(new, old);
    if points > 0 {
        broken.push(format!("{points} more passive points than now"));
    }
    if broken.is_empty() {
        lines.push("Resistances, attributes, spirit, speed, charm slots and jewel limits are all fine.".into());
    } else {
        lines.push(format!("PROBLEMS: {}", broken.join(", ")));
    }
    for c in cautions(new, old) {
        lines.push(format!("CAREFUL: {c}"));
    }
    lines.push(legend(conditions, sometimes, uptime, &settings.disabled_skills, settings.ehp_weight));
    let mut text = format!("{}{problem}", lines.join("\n"));
    if save {
        if let Some(parent) = working_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut args = std::collections::BTreeMap::new();
        args.insert("steps".into(), slash);
        args.insert("out".into(), working_path.to_string_lossy().replace('\\', "/"));
        engine.run("apply.lua", xml, &args)?;
        text.push_str("\nSaved as the working copy: pass build=\"working\" to the other tools. The saved build is unchanged.");
    }
    Ok(text)
}
