// SPDX-License-Identifier: AGPL-3.0-only
//! Uniques for find_upgrades: Path of Building knows them all, so they are measured first and only the good ones are searched for.
use super::{kinds::by_name, searches::SearchQuery};
use crate::{
    measure::{FIELDS, Numbers, after_hit, boss, gains, problems, tables},
    pob_engine::Runner,
};
use regex::Regex;
use serde_json::json;
use std::{collections::HashMap, sync::LazyLock};

/// Uniques looked up on the trade site per search.
pub const SEARCHED: usize = 2;
/// Variants worth this share of the best one are searched too.
pub const CLOSE: f64 = 0.8;
/// A jewel that allocates a passive: this and the number of the passive.
pub const ALLOCATES: &str = "enchant.stat_2954116742|";
/// Passives in one search: without a login the site refuses more than about 14.
pub const ASKED: usize = 10;

static ROLL_MIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\((\d+(?:\.\d+)?)-\d+(?:\.\d+)?\)").unwrap());

#[derive(Debug, Clone)]
pub struct UniqueRow {
    pub title: String,
    pub base: String,
    pub variant: String,
    pub own: Vec<String>,
    pub slot: String,
    pub score: f64,
    pub damage: f64,
    pub ehp: f64,
    pub broken: Vec<String>,
    pub unread: usize,
    pub stats: Vec<String>,
    pub choices: Vec<String>,
}

/// The row of `shortlist()` for Megalomaniac: notables are measured one by one and the best ones are searched for.
pub fn megalomaniac(
    engine: &mut dyn Runner,
    xml: &[u8],
    skills: &[String],
    disabled: &str,
    ehp_weight: f64,
    mut has_stat: impl FnMut(&str) -> bool,
) -> Result<Option<UniqueRow>, String> {
    let first: Vec<String> = skills.iter().take(1).cloned().collect();
    let found = tables(engine, xml, "notables.lua", &first, disabled, "", "", &[])?;
    let Some(lines) = found.first().and_then(|s| s.first()) else { return Ok(None) };
    if lines.len() < 2 {
        return Ok(None);
    }
    let base = &lines[0];
    let share = |line: &[String], old: &[String], at: usize| -> f64 {
        let o: f64 = old.get(at).and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let n: f64 = line.get(at + 2).and_then(|s| s.parse().ok()).unwrap_or(0.0);
        if o != 0.0 { (n / o - 1.0) * 100.0 } else { 0.0 }
    };
    let mut rows: Vec<(String, String, f64, f64)> = lines[1..]
        .iter()
        .filter(|l| l.len() >= 5 && has_stat(&format!("{ALLOCATES}{}", l[1])))
        .map(|l| (l[1].clone(), l[2].clone(), share(l, base, 1), share(l, base, 2)))
        .collect();
    rows.sort_by(|a, b| (b.2 + ehp_weight * b.3).total_cmp(&(a.2 + ehp_weight * a.3)));
    rows.truncate(3 * ASKED);
    if rows.is_empty() {
        return Ok(None);
    }
    let only = rows.iter().map(|r| r.0.as_str()).collect::<Vec<_>>().join(",");
    let hit = after_hit(engine, xml, "notables.lua", skills, disabled, "", &[("only", &only)])?;
    if hit.is_empty() {
        return Ok(None);
    }
    let hit_base = &hit[0];
    let lasts: HashMap<String, f64> = hit[1..].iter().filter(|l| l.len() >= 5).map(|l| (l[1].clone(), share(l, hit_base, 2))).collect();
    let mut top: Vec<(f64, String, String, f64, f64)> = rows
        .into_iter()
        .map(|(num, name, dmg, ehp)| {
            let e = ehp.min(*lasts.get(&num).unwrap_or(&ehp));
            (dmg + ehp_weight * e, num, name, dmg, e)
        })
        .collect();
    top.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (score, _, ref name, damage, ehp) = top[0];
    let good: Vec<_> = top.iter().filter(|r| r.0 >= (score / 2.0).max(2.0)).take(ASKED).cloned().collect();
    if good.is_empty() {
        return Ok(None);
    }
    Ok(Some(UniqueRow {
        title: "Megalomaniac".into(),
        base: "Diamond".into(),
        variant: format!("Allocates {name}"),
        own: vec![],
        slot: "a jewel socket".into(),
        score,
        damage,
        ehp,
        broken: vec![],
        unread: 0,
        stats: good.iter().map(|r| format!("{ALLOCATES}{}", r.1)).collect(),
        choices: good.iter().map(|r| format!("Allocates {}", r.2)).collect(),
    }))
}

/// `rows` from `shortlist()` with the passives of Megalomaniac looked at one by one; unchanged when it is not among them.
pub fn with_megalomaniac(
    rows: Vec<UniqueRow>,
    engine: &mut dyn Runner,
    xml: &[u8],
    skills: &[String],
    disabled: &str,
    ehp_weight: f64,
    has_stat: impl FnMut(&str) -> bool,
) -> Result<Vec<UniqueRow>, String> {
    if !rows.iter().any(|r| r.title == "Megalomaniac") {
        return Ok(rows);
    }
    let better = megalomaniac(engine, xml, skills, disabled, ehp_weight, has_stat)?;
    let mut out: Vec<UniqueRow> = rows.into_iter().filter(|r| r.title != "Megalomaniac").collect();
    if let Some(m) = better {
        out.push(m);
    }
    out.sort_by(|a, b| b.score.total_cmp(&a.score));
    Ok(out)
}

/// Every unique of the kind at a middle roll, best first, each in its best variant and slot.
pub fn shortlist(engine: &mut dyn Runner, xml: &[u8], name: &str, level: u32, skills: &[String], disabled: &str, ehp_weight: f64) -> Result<Vec<UniqueRow>, String> {
    let kind = by_name(name).ok_or_else(|| format!("unknown kind {name}"))?;
    let slots = kind.slots_csv();
    let lvl = level.to_string();
    let first_skill = skills.first().map(String::as_str).unwrap_or("");
    let out = engine.run("uniques.lua", xml, &boss(first_skill, disabled, &[("slots", &slots), ("type", kind.item), ("level", &lvl)]))?;
    let lines: Vec<Vec<String>> = out.lines().map(|l| l.split('\t').map(str::to_owned).collect()).collect();
    if lines.is_empty() {
        return Ok(vec![]);
    }
    let at = |line: &[String]| -> Numbers {
        let start = line.len().saturating_sub(FIELDS.len());
        let slice: Vec<&str> = line[start..].iter().map(String::as_str).collect();
        Numbers::from_str_fields(&slice)
    };
    let after = after_hit(engine, xml, "uniques.lua", skills, disabled, "", &[("slots", slots.as_str()), ("type", kind.item), ("level", lvl.as_str())])?;
    let hit_old = after.first().map(|l| at(l)).unwrap_or_else(|| at(&lines[0]));
    let hit: HashMap<Vec<String>, Numbers> = after.iter().skip(1).filter(|l| l.len() >= 6).map(|l| (l[1..6].to_vec(), at(l))).collect();
    let old = at(&lines[0]);
    let mut best: HashMap<String, UniqueRow> = HashMap::new();
    let mut choices: HashMap<String, HashMap<String, f64>> = HashMap::new();
    for line in &lines[1..] {
        if line.len() < 7 + FIELDS.len() {
            continue;
        }
        let (slot, title, base, variant, own_raw, unread) = (&line[1], &line[2], &line[3], &line[4], &line[5], line[6].parse::<usize>().unwrap_or(0));
        let new = at(line);
        let (dps, ehp_raw, score_raw) = gains(&new, &old, ehp_weight);
        let key = line[1..6].to_vec();
        let after_ehp = hit.get(&key).map_or(ehp_raw, |h| gains(h, &hit_old, ehp_weight).1);
        let lasts = ehp_raw.min(after_ehp);
        let score = score_raw - ehp_weight * (ehp_raw - lasts);
        let own: Vec<String> = own_raw.split('\x1f').filter(|s| !s.is_empty()).map(str::to_owned).collect();
        let broken = problems(&new, &old);
        let row = UniqueRow {
            title: title.clone(),
            base: base.clone(),
            variant: variant.clone(),
            own: own.clone(),
            slot: slot.clone(),
            score,
            damage: dps.first().copied().unwrap_or(0.0),
            ehp: lasts,
            broken,
            unread,
            stats: vec![],
            choices: vec![],
        };
        if row.own.len() == 1 && row.broken.is_empty() && score >= 2.0 && lasts > -10.0 {
            let kept = choices.entry(title.clone()).or_default();
            let entry = kept.entry(row.own[0].clone()).or_insert(score);
            if score > *entry {
                *entry = score;
            }
        }
        let better = match best.get(title) {
            None => true,
            Some(prev) => (!row.broken.is_empty(), prev.score) < (!prev.broken.is_empty(), row.score),
        };
        if better {
            best.insert(title.clone(), row);
        }
    }
    let mut out: Vec<UniqueRow> = best
        .into_values()
        .map(|mut row| {
            if let Some(kept) = choices.get(&row.title)
                && let Some(&top) = kept.values().max_by(|a, b| a.total_cmp(b))
            {
                let mut sorted: Vec<(&String, &f64)> = kept.iter().filter(|&(_, &v)| v >= CLOSE * top).collect();
                sorted.sort_by(|a, b| b.1.total_cmp(a.1).then_with(|| a.0.cmp(b.0)));
                row.choices = sorted.into_iter().map(|(m, _)| m.clone()).collect();
            }
            row
        })
        .collect();
    out.sort_by(|a, b| b.score.total_cmp(&a.score));
    Ok(out)
}

/// Those that beat the worn item: first the ones that break nothing.
pub fn worth_it(rows: &[UniqueRow]) -> Vec<UniqueRow> {
    let mut good: Vec<UniqueRow> = rows.iter().filter(|r| r.score >= 2.0 && r.ehp > -10.0).cloned().collect();
    good.sort_by(|a, b| (!a.broken.is_empty()).cmp(&!b.broken.is_empty()).then_with(|| b.score.total_cmp(&a.score)));
    good
}

/// `[(label, query, sort)]` for the best ones that break nothing, with the modifier that makes the variant.
pub fn queries(
    mut filter_fn: impl FnMut(&str, &[String]) -> Result<(Vec<(String, Option<f64>)>, Vec<String>), String>,
    rows: &[UniqueRow],
    level: u32,
    budget: i64,
) -> Result<Vec<SearchQuery>, String> {
    let mut found = vec![];
    for row in rows.iter().filter(|r| r.broken.is_empty()).take(SEARCHED) {
        let mut several = row.choices.len() > 1;
        let wanted: Vec<String> = if several { row.choices.clone() } else { row.own.iter().take(2).cloned().collect() };
        let cleaned: Vec<String> = wanted.iter().map(|m| ROLL_MIN.replace_all(m, "$1").into_owned()).collect();
        let (ids, _) = if cleaned.is_empty() { (vec![], vec![]) } else { filter_fn("", &cleaned)? };
        let stat_ids: Vec<String> = if !row.stats.is_empty() { row.stats.clone() } else { ids.into_iter().map(|(i, _)| i).collect() };
        let stats: Vec<_> = stat_ids.iter().map(|id| json!({"id": id})).collect();
        several = several || !row.stats.is_empty();
        let group = if several { json!({"type": "count", "value": {"min": 1}, "filters": stats}) } else { json!({"type": "and", "filters": stats}) };
        let detail = if several {
            format!(" (any of {} good variants)", stats.len())
        } else if !stats.is_empty() {
            format!(" ({})", row.variant)
        } else {
            String::new()
        };
        found.push((
            format!("unique {}{detail} up to {budget} ex", row.title),
            json!({
                "status": {"option": "securable"},
                "name": row.title,
                "type": row.base,
                "stats": [group],
                "filters": {
                    "req_filters": {"filters": {"lvl": {"max": level}}},
                    "trade_filters": {"filters": {"price": {"max": budget}}},
                }
            }),
            json!({"price": "asc"}),
        ));
    }
    Ok(found)
}

pub fn report(rows: &[UniqueRow], first_skill: &str) -> Vec<String> {
    if rows.is_empty() {
        return vec!["Uniques: none beats the worn item in PoB".into()];
    }
    let mut lines = vec![format!("Uniques that beat the worn item in PoB (middle rolls, {first_skill}; without a price here, the search below has them):")];
    for r in rows.iter().take(6) {
        let var = if !r.variant.is_empty() && r.variant != "Current" { format!(" ({})", r.variant) } else { String::new() };
        let brk = if !r.broken.is_empty() { format!(" | BREAKS: {}", r.broken.join(", ")) } else { String::new() };
        let unr = if r.unread > 0 { format!(" | PoB does not count {} of its modifiers", r.unread) } else { String::new() };
        lines.push(format!("  score {:+.1} | damage {:+.1}%, EHP {:+.1}% | {}, {}{var} | {}{brk}{unr}", r.score, r.damage, r.ehp, r.title, r.base, r.slot));
    }
    lines
}
