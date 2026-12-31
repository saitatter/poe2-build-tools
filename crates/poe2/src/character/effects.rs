// SPDX-License-Identifier: AGPL-3.0-only
//! What the changes between two saves of a build did to its damage and defence, and which change did it.
use crate::{
    builds,
    config::Settings,
    measure::{Numbers, boss, gains},
    pob_engine::Runner,
};
use regex::Regex;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::LazyLock,
};

pub const MOST: usize = 14;

macro_rules! pat {
    ($name:ident, $re:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($re).unwrap());
    };
}
pat!(ITEM_TAG, r#"(?s)<Item\b[^>]*\bid="([^"]+)"[^>]*>(.*?)</Item>"#);
pat!(ACTIVE_ITEMS, r#"<Items[^>]*\bactiveItemSet="([^"]+)""#);
pat!(ITEM_SET, r#"(?s)<ItemSet\b([^>]*)>(.*?)</ItemSet>"#);
pat!(SLOT_TAG, r#"<Slot\b([^>]*)/?>"#);
pat!(ACTIVE_SKILLS, r#"<Skills[^>]*\bactiveSkillSet="([^"]+)""#);
pat!(SKILL_SET, r#"(?s)<SkillSet\b([^>]*)>(.*?)</SkillSet>"#);
pat!(SKILL_TAG, r#"(?s)<Skill\b[^>]*>.*?</Skill>"#);
pat!(GEM_TAG, r#"<Gem\b([^>]*)/?>"#);
pat!(TREE_ACTIVE, r#"<Tree[^>]*\bactiveSpec="(\d+)""#);
pat!(SPEC_TAG, r#"(?s)<Spec\b([^>]*)>(.*?)</Spec>"#);
pat!(SOCKET_TAG, r#"<Socket\b([^>]*)/?>"#);
pat!(ATTR_ID, r#"\bid="([^"]+)""#);
pat!(ATTR_NAME, r#"\bname="([^"]+)""#);
pat!(ATTR_ITEM_ID, r#"\bitemId="([^"]+)""#);
pat!(ATTR_NODE_ID, r#"\bnodeId="([^"]+)""#);
pat!(ATTR_NODES, r#"\bnodes="([^"]*)""#);
pat!(ATTR_NAMESPEC, r#"\bnameSpec="([^"]*)""#);
pat!(ATTR_LEVEL, r#"\blevel="([^"]*)""#);
pat!(ATTR_QUALITY, r#"\bquality="([^"]*)""#);
pat!(ATTR_ENABLED, r#"\benabled="([^"]*)""#);

fn attr(s: &str, re: &Regex) -> Option<String> {
    re.captures(s).map(|c| c[1].to_owned())
}

fn active_skill_body(xml: &str) -> Option<(usize, usize, String)> {
    let active_id = attr(xml, &ACTIVE_SKILLS);
    let sets: Vec<_> = SKILL_SET.captures_iter(xml).map(|c| (attr(&c[1], &ATTR_ID), c.get(2).unwrap().start(), c.get(2).unwrap().end(), c[2].to_owned())).collect();
    let chosen = active_id.as_ref().and_then(|aid| sets.iter().find(|(id, ..)| id.as_ref() == Some(aid))).or_else(|| sets.first())?;
    Some((chosen.1, chosen.2, chosen.3.clone()))
}

fn skill_groups(xml: &str) -> BTreeMap<(String, usize), String> {
    let mut found = BTreeMap::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let body = active_skill_body(xml).map_or_else(|| xml.to_owned(), |(_, _, b)| b);
    for m in SKILL_TAG.find_iter(&body) {
        if let Some(gem) = GEM_TAG.captures(m.as_str())
            && let Some(name) = attr(&gem[1], &ATTR_NAMESPEC).filter(|s| !s.is_empty())
        {
            let idx = *seen.entry(name.clone()).or_insert(0);
            *seen.get_mut(&name).unwrap() += 1;
            found.insert((name, idx), m.as_str().to_owned());
        }
    }
    found
}

fn gems_of(group_xml: &str) -> Vec<(String, String, String, String)> {
    GEM_TAG
        .captures_iter(group_xml)
        .map(|c| {
            (
                attr(&c[1], &ATTR_NAMESPEC).unwrap_or_default(),
                attr(&c[1], &ATTR_LEVEL).unwrap_or_default(),
                attr(&c[1], &ATTR_QUALITY).unwrap_or_default(),
                attr(&c[1], &ATTR_ENABLED).unwrap_or_default(),
            )
        })
        .collect()
}

fn active_spec(xml: &str) -> Option<(usize, usize, String, String)> {
    let at: usize = attr(xml, &TREE_ACTIVE).and_then(|s| s.parse().ok()).unwrap_or(1);
    let specs: Vec<_> = SPEC_TAG.captures_iter(xml).map(|c| (c.get(0).unwrap().start(), c.get(0).unwrap().end(), c[1].to_owned(), c[2].to_owned())).collect();
    specs.get(at.saturating_sub(1)).or_else(|| specs.first()).cloned()
}

fn add_item(xml: &mut String, text: &str) -> String {
    let next_id = ITEM_TAG.captures_iter(xml).filter_map(|c| c[1].parse::<u32>().ok()).max().unwrap_or(0) + 1;
    let id = next_id.to_string();
    let elem = format!("<Item id=\"{id}\">\n{text}\n</Item>");
    if let Some(pos) = xml.find("<Items")
        && let Some(gt) = xml[pos..].find('>')
    {
        xml.insert_str(pos + gt + 1, &elem);
    }
    id
}

fn jewels_of(xml: &str) -> BTreeMap<String, String> {
    let texts: HashMap<String, String> = ITEM_TAG.captures_iter(xml).map(|c| (c[1].to_owned(), c[2].trim().to_owned())).collect();
    let mut out = BTreeMap::new();
    if let Some((_, _, _, body)) = active_spec(xml) {
        for cap in SOCKET_TAG.captures_iter(&body) {
            if let (Some(nid), Some(iid)) = (attr(&cap[1], &ATTR_NODE_ID), attr(&cap[1], &ATTR_ITEM_ID))
                && iid != "0"
            {
                out.insert(nid, texts.get(&iid).cloned().unwrap_or_default());
            }
        }
    }
    out
}

/// `[(what changed, the new build with that one thing as it was before)]`
pub fn variants(old_xml: &[u8], new_xml: &[u8]) -> Vec<(String, Vec<u8>)> {
    let old_s = String::from_utf8_lossy(old_xml);
    let new_s = String::from_utf8_lossy(new_xml);
    let mut found = vec![];
    let before = builds::worn(&old_s);
    let after = builds::worn(&new_s);
    let title = |text: Option<&String>| text.and_then(|t| t.lines().nth(1)).map_or("nothing", str::trim).to_owned();
    let slots: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    for slot in slots {
        if before.get(slot) != after.get(slot) && !slot.starts_with("Jewel") {
            let mut copy = new_s.to_string();
            let item_id = before.get(slot).map_or_else(|| "0".to_owned(), |t| add_item(&mut copy, t));
            let active_id = attr(&copy, &ACTIVE_ITEMS);
            let sets: Vec<_> =
                ITEM_SET.captures_iter(&copy).map(|c| (attr(&c[1], &ATTR_ID), c.get(2).unwrap().start(), c.get(2).unwrap().end(), c[2].to_owned())).collect();
            if let Some((_, s, e, body)) = active_id.as_ref().and_then(|aid| sets.iter().find(|(id, ..)| id.as_ref() == Some(aid))).or_else(|| sets.first()) {
                let mut replaced = false;
                let mut new_body = SLOT_TAG
                    .replace_all(body, |cap: &regex::Captures| {
                        if attr(&cap[1], &ATTR_NAME).as_deref() == Some(slot.as_str()) {
                            replaced = true;
                            if ATTR_ITEM_ID.is_match(&cap[1]) {
                                format!("<Slot{}/>", ATTR_ITEM_ID.replace(&cap[1], format!("itemId=\"{item_id}\"")))
                            } else {
                                format!("<Slot name=\"{slot}\" itemId=\"{item_id}\"/>")
                            }
                        } else {
                            cap[0].to_owned()
                        }
                    })
                    .into_owned();
                if !replaced {
                    new_body.push_str(&format!("<Slot name=\"{slot}\" itemId=\"{item_id}\"/>"));
                }
                copy.replace_range(*s..*e, &new_body);
            }
            found.push((format!("{slot}: {} -> {}", title(before.get(slot)), title(after.get(slot))), copy.into_bytes()));
        }
    }
    let was = skill_groups(&old_s);
    let now = skill_groups(&new_s);
    let keys: BTreeSet<&(String, usize)> = was.keys().chain(now.keys()).collect();
    let show_gems = |gems: &[(String, String, String, String)]| {
        if gems.is_empty() {
            return "nothing".to_owned();
        }
        gems.iter()
            .map(|(n, lvl, qual, _)| {
                let q = if qual.is_empty() || qual == "0" { String::new() } else { format!("/{qual}%") };
                format!("{n} {lvl}{q}")
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    for key in keys {
        let gone = was.get(key).map(|g| gems_of(g)).unwrap_or_default();
        let come = now.get(key).map(|g| gems_of(g)).unwrap_or_default();
        if gone != come {
            let mut copy = new_s.to_string();
            if let Some((s, e, body)) = active_skill_body(&copy) {
                let mut new_body = body.clone();
                if let Some(cur) = now.get(key) {
                    let repl = was.get(key).map_or("", String::as_str);
                    new_body = new_body.replacen(cur, repl, 1);
                } else if let Some(prev) = was.get(key) {
                    new_body.push_str(prev);
                }
                copy.replace_range(s..e, &new_body);
            }
            let lost: Vec<_> = gone.iter().filter(|g| !come.contains(g)).cloned().collect();
            let got: Vec<_> = come.iter().filter(|g| !gone.contains(g)).cloned().collect();
            found.push((format!("{}: {} -> {}", key.0, show_gems(&lost), show_gems(&got)), copy.into_bytes()));
        }
    }
    let old_spec = active_spec(&old_s);
    let new_spec = active_spec(&new_s);
    let old_nodes = old_spec.as_ref().and_then(|(_, _, a, _)| attr(a, &ATTR_NODES));
    let new_nodes = new_spec.as_ref().and_then(|(_, _, a, _)| attr(a, &ATTR_NODES));
    let old_jewels = jewels_of(&old_s);
    let new_jewels = jewels_of(&new_s);
    if (old_nodes != new_nodes || old_jewels != new_jewels)
        && let (Some((os, oe, _, _)), Some((ns, ne, _, _))) = (old_spec, new_spec)
    {
        let mut copy = new_s.to_string();
        let mut theirs = old_s[os..oe].to_owned();
        let mut mapped: HashMap<String, String> = HashMap::new();
        for (nid, jtext) in &old_jewels {
            mapped.insert(nid.clone(), add_item(&mut copy, jtext));
        }
        theirs = SOCKET_TAG
            .replace_all(&theirs, |cap: &regex::Captures| {
                if let Some(nid) = attr(&cap[1], &ATTR_NODE_ID)
                    && let Some(new_id) = mapped.get(&nid)
                {
                    format!("<Socket{}/>", ATTR_ITEM_ID.replace(&cap[1], format!("itemId=\"{new_id}\"")))
                } else {
                    cap[0].to_owned()
                }
            })
            .into_owned();
        if let Some((ns2, ne2, _, _)) = active_spec(&copy) {
            let _ = (ns, ne);
            copy.replace_range(ns2..ne2, &theirs);
        }
        found.push(("passive tree and jewels".into(), copy.into_bytes()));
    }
    found
}

pub struct MeasuredBuild {
    pub row: Numbers,
    pub dps: BTreeMap<String, f64>,
}

pub fn measured(engine: &mut dyn Runner, xml: &[u8], settings: &Settings) -> Result<Option<MeasuredBuild>, String> {
    let mut row: Option<Numbers> = None;
    let mut dps = BTreeMap::new();
    for skill in &settings.skills {
        match engine.run("numbers.lua", xml, &boss(skill, &settings.disabled_skills, &[])) {
            Ok(out) => {
                let parts: Vec<&str> = out.trim().split('\t').collect();
                let found = Numbers::from_str_fields(&parts);
                dps.insert(skill.clone(), found.dps.first().copied().unwrap_or(0.0));
                if row.is_none() {
                    row = Some(found);
                }
            }
            Err(e) if e.contains("skill not found") => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(row.map(|r| MeasuredBuild { row: r, dps }))
}

pub fn against(new: &MeasuredBuild, old: &MeasuredBuild, ehp_weight: f64) -> (Vec<(String, f64)>, f64) {
    let shared: Vec<String> = new.dps.keys().filter(|s| old.dps.contains_key(*s)).cloned().collect();
    if shared.is_empty() {
        return (vec![], 0.0);
    }
    let mut nr = new.row.clone();
    nr.dps = shared.iter().map(|s| new.dps[s]).collect();
    let mut or = old.row.clone();
    or.dps = shared.iter().map(|s| old.dps[s]).collect();
    let (dps, ehp, _) = gains(&nr, &or, ehp_weight);
    (shared.into_iter().zip(dps).collect(), ehp)
}

pub fn report(engine: &mut dyn Runner, old_xml: &[u8], new_xml: &[u8], settings: &Settings) -> Result<String, String> {
    let changes = variants(old_xml, new_xml);
    if changes.is_empty() {
        return Ok(String::new());
    }
    let (Some(old), Some(new)) = (measured(engine, old_xml, settings)?, measured(engine, new_xml, settings)?) else {
        return Ok("The skills in config.json are not in both builds, so the change was not measured.".into());
    };
    let (dps, ehp) = against(&new, &old, settings.ehp_weight);
    let mut lines = vec!["What the changes did (against a Pinnacle boss):".to_owned()];
    for (s, d) in &dps {
        lines.push(format!("  {s}: DPS {:.0} -> {:.0} ({d:+.1}%)", old.dps[s], new.dps[s]));
    }
    lines.push(format!("  EHP {:.0} -> {:.0} ({ehp:+.1}%)", old.row.ehp, new.row.ehp));
    let mut rows: Vec<(f64, String)> = vec![];
    for (name, xml) in changes.iter().take(MOST) {
        let without = measured(engine, xml, settings).ok().flatten();
        let Some(without) = without else {
            rows.push((0.0, format!("  not measured: {name}")));
            continue;
        };
        let (gain, tougher) = against(&new, &without, settings.ehp_weight);
        let size = if gain.is_empty() { 0.0 } else { gain.iter().map(|(_, v)| *v).sum::<f64>() / gain.len() as f64 + settings.ehp_weight * tougher };
        let mut parts: Vec<String> = gain.iter().filter(|(_, v)| v.abs() >= 0.1).map(|(s, v)| format!("{s} {v:+.1}%")).collect();
        if tougher.abs() >= 0.1 {
            parts.push(format!("EHP {tougher:+.1}%"));
        }
        let desc = if parts.is_empty() { "nothing PoB can measure".into() } else { parts.join(", ") };
        rows.push((size, format!("  {desc} | {name}")));
    }
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    lines.push("Each change alone:".into());
    lines.extend(rows.iter().map(|(_, t)| t.clone()));
    if changes.len() > MOST {
        lines.push(format!("  {} more changes were not measured", changes.len() - MOST));
    }
    if let Some((worst_size, worst_text)) = rows.first()
        && *worst_size <= -2.0
    {
        let label = worst_text.split_once('|').map_or("", |(_, r)| r);
        lines.push(format!("WARNING: this one made the build worse; undo it unless it was meant:{label}"));
    }
    Ok(lines.join("\n"))
}
