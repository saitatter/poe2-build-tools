// SPDX-License-Identifier: AGPL-3.0-only
//! Support gems for a skill, also for one that sits inside another skill (Mirage Deadeye and other gems that hold skills).
use crate::{config::Settings, pob_engine::Runner};
use regex::Regex;
use std::{
    collections::{BTreeMap, HashMap},
    sync::LazyLock,
};

pub const CONDITIONAL: &str = "Hit and Run,Ambrosia";

static ACTIVE_SKILLS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<Skills[^>]*\bactiveSkillSet="([^"]+)""#).unwrap());
static SKILL_SET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?s)<SkillSet\b([^>]*)>(.*?)</SkillSet>"#).unwrap());
static SKILL_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?s)<Skill\b[^>]*>(.*?)</Skill>"#).unwrap());
static GEM_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<Gem\b[^>]*\bnameSpec="([^"]*)""#).unwrap());
static ATTR_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\bid="([^"]+)""#).unwrap());

fn colour(code: &str) -> &'static str {
    match code {
        "1" => "R",
        "2" => "G",
        "3" => "B",
        "4" => "W",
        _ => "?",
    }
}

/// The first gem of the group that holds this skill: itself, or for example Mirage Deadeye.
pub fn holder(xml: &[u8], skill: &str) -> String {
    let text = String::from_utf8_lossy(xml);
    let active_id = ACTIVE_SKILLS.captures(&text).map(|c| c[1].to_owned());
    let sets: Vec<(Option<String>, &str)> =
        SKILL_SET.captures_iter(&text).map(|c| (ATTR_ID.captures(&c[1]).map(|m| m[1].to_owned()), c.get(2).unwrap().as_str())).collect();
    let body = active_id.as_ref().and_then(|aid| sets.iter().find(|(id, _)| id.as_ref() == Some(aid))).or_else(|| sets.first()).map_or(text.as_ref(), |(_, b)| *b);
    let mut inside: Option<String> = None;
    for cap in SKILL_TAG.captures_iter(body) {
        let names: Vec<&str> = GEM_NAME.captures_iter(&cap[1]).map(|g| g.get(1).unwrap().as_str()).collect();
        if names.first() == Some(&skill) {
            return skill.to_owned();
        }
        if inside.is_none() && names.len() > 1 && names[1..].contains(&skill) {
            inside = Some(names[0].to_owned());
        }
    }
    inside.unwrap_or_else(|| skill.to_owned())
}

#[derive(Debug, Clone)]
pub struct MetaRow {
    pub kind: String,
    pub name: String,
    pub colour: String,
    pub lineage: bool,
    pub hidden: bool,
    pub damage: f64,
    pub own: f64,
    pub active: f64,
    pub cooldown: f64,
    pub text: String,
}

#[derive(Debug, Clone, Default)]
pub struct MetaInfo {
    pub inner: String,
    pub gems: Vec<(String, String, String)>,
    pub room: HashMap<String, (i32, i32)>,
    pub alone: Option<f64>,
    pub rows: Vec<MetaRow>,
}

pub fn meta(engine: &mut dyn Runner, xml: &[u8], skill: &str, mut asked: BTreeMap<String, String>) -> Result<MetaInfo, String> {
    asked.insert("skill".into(), skill.into());
    let out = engine.run("meta.lua", xml, &asked)?;
    let mut found = MetaInfo::default();
    for line in out.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        match parts.first().copied() {
            Some("inner") => found.inner = parts.get(1).copied().unwrap_or("").to_owned(),
            Some("gem") if parts.len() >= 4 => found.gems.insert(0, (parts[1].into(), parts[2].into(), parts[3].into())),
            Some("room") if parts.len() >= 4 => {
                found.room.insert(parts[1].into(), (parts[2].parse().unwrap_or(0), parts[3].parse().unwrap_or(0)));
            }
            Some("alone") if parts.len() >= 2 => found.alone = parts[1].parse().ok(),
            Some("row") if parts.len() >= 11 => found.rows.push(MetaRow {
                kind: parts[1].into(),
                name: parts[2].into(),
                colour: parts[3].into(),
                lineage: !parts[4].is_empty(),
                hidden: !parts[5].is_empty(),
                damage: parts[6].parse().unwrap_or(0.0),
                own: parts[7].parse().unwrap_or(0.0),
                active: parts[8].parse().unwrap_or(0.0),
                cooldown: parts[9].parse().unwrap_or(0.0),
                text: parts[10].into(),
            }),
            _ => {}
        }
    }
    Ok(found)
}

pub fn meta_report(skill: &str, own: &str, found: &MetaInfo, exclude: &str, most: usize) -> String {
    if found.inner.is_empty() {
        return format!("PoB has no damage for the skills inside {skill}.");
    }
    let Some(now) = found.rows.iter().find(|r| r.kind == "now") else {
        return format!("PoB has no damage for the skills inside {skill}.");
    };
    let pct = |new: f64, old: f64| if old != 0.0 { (new / old - 1.0) * 100.0 } else { 0.0 };
    let left_out: Vec<&str> = exclude.split(',').filter(|s| !s.is_empty()).collect();
    let fits = |r: &MetaRow| {
        let (used, room) = found.room.get(&r.colour).copied().unwrap_or((0, 1));
        used < room
    };
    let show = |r: &MetaRow, back: bool| {
        let (damage, mine, active, cooldown) = if back {
            (pct(now.damage, r.damage), pct(now.own, r.own), now.active - r.active, now.cooldown - r.cooldown)
        } else {
            (pct(r.damage, now.damage), pct(r.own, now.own), r.active - now.active, r.cooldown - now.cooldown)
        };
        let mut parts = vec![format!("{damage:+.1}% {}", found.inner)];
        if mine.abs() >= 0.05 {
            parts.push(format!("{mine:+.1}% your {own}"));
        }
        if active.abs() >= 0.05 {
            parts.push(format!("active {active:+.1} s"));
        }
        if cooldown.abs() >= 0.05 {
            parts.push(format!("cooldown {cooldown:+.1} s"));
        }
        let lin = if r.lineage { " {lineage}" } else { "" };
        let hid = if r.hidden { " | partly NOT CALCULATED by PoB" } else { "" };
        let full = if back || fits(r) { "" } else { " | NO ROOM: needs more of its attribute" };
        format!("  {} [{}]{lin}: {}{hid}{full}", r.name, colour(&r.colour), parts.join(", "))
    };
    let changes = |r: &MetaRow| pct(r.damage, now.damage).abs() + pct(r.own, now.own).abs() >= 0.05;
    let total = |r: &MetaRow| pct(r.damage, now.damage) * now.damage + pct(r.own, now.own) * now.own;
    let held: Vec<String> = found.gems.iter().map(|(n, kind, _)| format!("{n}{}", if kind == "support" { "" } else { " (skill)" })).collect();
    let timing_hdr = if now.active != 0.0 { format!(": {:.1} s, cooldown {:.1} s", now.active, now.cooldown) } else { String::new() };
    let mut lines =
        vec![format!("{skill} holds {}", held.join(", ")), format!("Damage of {} inside it: {:.0} DPS while it is active{timing_hdr}", found.inner, now.damage)];
    if now.own != 0.0 {
        let bonus = found
            .alone
            .filter(|&a| a != 0.0 && now.own - a > 1.0)
            .map_or(String::new(), |a| format!(", of which {:.0} because of {} (a debuff or buff it gives; assumed always on)", now.own - a, found.inner));
        lines.push(format!("Your own {own}: {:.0} DPS{bonus}", now.own));
    }
    lines.push("Supports in it now, what each one gives:".into());
    let without: Vec<String> = found.rows.iter().filter(|r| r.kind == "without").map(|r| show(r, true)).collect();
    if without.is_empty() {
        lines.push("  none".into());
    } else {
        lines.extend(without);
    }
    let more: Vec<&MetaRow> = found.rows.iter().filter(|r| r.kind == "add" && !left_out.iter().any(|name| r.name.starts_with(name))).collect();
    let mut good: Vec<&MetaRow> = more.iter().copied().filter(|r| changes(r) && total(r) > 0.0).collect();
    good.sort_by(|a, b| (!fits(a)).cmp(&!fits(b)).then_with(|| total(b).total_cmp(&total(a))).then_with(|| a.name.cmp(&b.name)));
    lines.push("For a free socket:".into());
    for r in good.into_iter().take(most) {
        lines.push(show(r, false));
        lines.push(format!("      {}", r.text));
    }
    let timing: Vec<&MetaRow> = more.iter().copied().filter(|r| !changes(r) && (r.active > now.active + 0.05 || r.cooldown < now.cooldown - 0.05)).collect();
    if !timing.is_empty() {
        lines.push("Longer or more often active:".into());
        lines.extend(timing.into_iter().map(|r| show(r, false)));
    }
    let mut quiet: Vec<&str> = more.iter().filter(|r| r.hidden && !changes(r)).map(|r| r.name.as_str()).collect();
    quiet.sort();
    if !quiet.is_empty() {
        lines.push(format!("Not calculated by PoB; read their text before calling them useless: {}", quiet.join(", ")));
    }
    let ex = if exclude.is_empty() { "nothing" } else { exclude };
    lines.push(format!("The two damage numbers do not add up to one: they are different skills. Excluded: {ex}."));
    lines.join("\n")
}

pub fn value(engine: &mut dyn Runner, xml: &[u8], arguments: BTreeMap<String, String>, settings: &Settings) -> Result<String, String> {
    let keys = ["skill", "sockets", "lineage", "off", "exclude", "top", "loadout", "boss", "conditions"];
    let mut asked: BTreeMap<String, String> = arguments.into_iter().filter(|(k, v)| keys.contains(&k.as_str()) && !v.is_empty()).collect();
    asked.entry("exclude".into()).or_insert_with(|| CONDITIONAL.into());
    let skill_arg = asked.get("skill").cloned().unwrap_or_default();
    let held = holder(xml, &skill_arg);
    asked.insert("skill".into(), held.clone());
    let text = engine.run("supports.lua", xml, &asked)?;
    if text.lines().last().map(str::trim) != Some("META") {
        let off = asked.get("off").map_or("nothing", String::as_str);
        let ex = asked.get("exclude").map_or("nothing", String::as_str);
        return Ok(format!(
            "{text}\nDisabled for the comparison: {off}. Excluded: {ex}. Extra projectiles or Lightning Rods are counted as one, so judge Multishot yourself. Support capacity is shared by all skills: two results cannot both use the last free slot of a colour."
        ));
    }
    let own = settings.skills.iter().find(|s| s.as_str() != held.as_str()).cloned().unwrap_or_default();
    let mut meta_args = BTreeMap::new();
    meta_args.insert("boss".into(), "Pinnacle".into());
    meta_args.insert("own".into(), own.clone());
    for (k, v) in &asked {
        if !matches!(k.as_str(), "skill" | "sockets" | "top" | "exclude") {
            meta_args.insert(k.clone(), v.clone());
        }
    }
    let found = meta(engine, xml, &held, meta_args)?;
    let ex = asked.get("exclude").map_or(CONDITIONAL, String::as_str);
    Ok(meta_report(&held, &own, &found, ex, 12))
}
