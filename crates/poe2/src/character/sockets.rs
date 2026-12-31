// SPDX-License-Identifier: AGPL-3.0-only
//! Jewel sockets one to a few points away (or allocated and empty) and the plain jewel worth putting in them.
use crate::{
    config::Settings,
    measure::{TempTextFile, after_hit, average, change, combined, gains, lasting, problems, tables},
    pob_engine::Runner,
};
use std::collections::{BTreeMap, HashMap};

pub const NEAR: usize = 3;
pub const MODIFIERS: usize = 3;
pub const BASES: &[&str] = &["Emerald", "Ruby", "Sapphire"];

#[derive(Debug, Clone)]
pub struct SocketMeasure {
    pub damage: f64,
    pub ehp: f64,
    pub calm: f64,
    pub score: f64,
    pub broken: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct SocketRow {
    pub socket: String,
    pub points: usize,
    pub base: String,
    pub mods: Vec<String>,
    pub damage: f64,
    pub ehp: f64,
    pub calm: f64,
    pub score: f64,
}

fn key_size(kind: &str) -> usize {
    match kind {
        "base" => 1,
        "socket" | "jewel" => 3,
        "mod" => 5,
        _ => 1,
    }
}

#[allow(clippy::too_many_arguments)]
fn measure_rows(
    engine: &mut dyn Runner,
    xml: &[u8],
    conditions: &str,
    sometimes: &str,
    uptime: f64,
    settings: &Settings,
    extra: &[(&str, &str)],
) -> Result<BTreeMap<Vec<String>, SocketMeasure>, String> {
    let near_str = NEAR.to_string();
    let mut args = vec![("near", near_str.as_str())];
    args.extend_from_slice(extra);
    let found = tables(engine, xml, "sockets.lua", &settings.skills, &settings.disabled_skills, conditions, sometimes, &args)?;
    let hit = after_hit(engine, xml, "sockets.lua", &settings.skills, &settings.disabled_skills, conditions, &args)?;
    let keyed: Vec<Vec<BTreeMap<Vec<String>, Vec<String>>>> = found
        .iter()
        .map(|state| {
            state
                .iter()
                .map(|lines| {
                    lines
                        .iter()
                        .filter(|l| !l.is_empty() && l.len() >= key_size(&l[0]))
                        .map(|l| {
                            let sz = key_size(&l[0]);
                            (l[..sz].to_vec(), l[sz..].to_vec())
                        })
                        .collect()
                })
                .collect()
        })
        .collect();
    let after: HashMap<Vec<String>, _> = hit
        .iter()
        .filter(|l| !l.is_empty() && l.len() >= key_size(&l[0]))
        .map(|l| {
            let sz = key_size(&l[0]);
            (l[..sz].to_vec(), combined(&[l[sz..].to_vec()], 0))
        })
        .collect();
    let base_key = vec!["base".to_owned()];
    let old = combined(&keyed[0].iter().filter_map(|m| m.get(&base_key).cloned()).collect::<Vec<_>>(), 0);
    let after_base = after.get(&base_key).cloned().unwrap_or_else(|| old.clone());
    let base_dps: Vec<Vec<f64>> =
        keyed.iter().map(|st| st.iter().map(|m| m.get(&base_key).and_then(|v| v.first()).and_then(|s| s.parse().ok()).unwrap_or(0.0)).collect()).collect();
    let mut rows = BTreeMap::new();
    for key in keyed[0][0].keys() {
        let new = combined(&keyed[0].iter().filter_map(|m| m.get(key).cloned()).collect::<Vec<_>>(), 0);
        let now_dps: Vec<Vec<f64>> =
            keyed.iter().map(|st| st.iter().map(|m| m.get(key).and_then(|v| v.first()).and_then(|s| s.parse().ok()).unwrap_or(0.0)).collect()).collect();
        let dmg = average(&change(&now_dps, &base_dps), uptime);
        let calm_ehp = gains(&new, &old, settings.ehp_weight).1;
        let hit_ehp = after.get(key).map_or(calm_ehp, |h| gains(h, &after_base, settings.ehp_weight).1);
        let (ehp, calm) = lasting(calm_ehp, hit_ehp);
        let score = dmg + settings.ehp_weight * ehp;
        rows.insert(key.clone(), SocketMeasure { damage: dmg, ehp, calm, score, broken: problems(&new, &old) });
    }
    Ok(rows)
}

/// `[(base, modifier texts)]`: for every base the modifiers that gain most over the empty socket.
pub fn jewels(rows: &BTreeMap<Vec<String>, SocketMeasure>, empty: f64) -> Vec<(String, Vec<String>)> {
    let mut found = vec![];
    for &base in BASES {
        let mut mods: Vec<(f64, &Vec<String>)> =
            rows.iter().filter(|(k, r)| k.len() == 5 && k[0] == "mod" && k[1] == base && r.broken.is_empty()).map(|(k, r)| (r.score - empty, k)).collect();
        mods.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        let mut chosen: Vec<(&str, &str, &str)> = vec![];
        for (gain, key) in mods {
            let (kind, group, text) = (key[2].as_str(), key[3].as_str(), key[4].as_str());
            if gain > 0.2 && chosen.len() < MODIFIERS && !chosen.iter().any(|c| c.1 == group) && chosen.iter().filter(|c| c.0 == kind).count() < 2 {
                chosen.push((kind, group, text));
            }
        }
        if !chosen.is_empty() {
            found.push((base.to_owned(), chosen.into_iter().map(|(_, _, t)| t.to_owned()).collect()));
        }
    }
    found
}

pub fn rank(engine: &mut dyn Runner, xml: &[u8], conditions: &str, sometimes: &str, uptime: f64, settings: &Settings) -> Result<Vec<SocketRow>, String> {
    let rows = measure_rows(engine, xml, conditions, sometimes, uptime, settings, &[])?;
    let near: Vec<(usize, String)> = rows.keys().filter(|k| k.len() == 3 && k[0] == "socket").map(|k| (k[2].parse().unwrap_or(0), k[1].clone())).collect();
    if near.is_empty() {
        return Ok(vec![]);
    }
    let nearest = rows.iter().find(|(k, _)| k.first().map(String::as_str) == Some("socket")).map(|(_, r)| r.score).unwrap_or(0.0);
    let options = jewels(&rows, nearest);
    if options.is_empty() {
        return Ok(vec![]);
    }
    let texts: Vec<String> =
        options.iter().map(|(base, mods)| format!("Rarity: RARE\nNew\n{base}\nItem Level: 80\nImplicits: 0\n{}", mods.join("\n").replace(" / ", "\n"))).collect();
    let temp = TempTextFile::write(&texts).map_err(|e| e.to_string())?;
    let slash = temp.slash();
    let whole = measure_rows(engine, xml, conditions, sometimes, uptime, settings, &[("items", &slash)])?;
    let mut found = vec![];
    for (points, socket) in near {
        let best = whole
            .iter()
            .filter(|(k, r)| k.len() == 3 && k[0] == "jewel" && k[2] == socket && r.broken.is_empty())
            .filter_map(|(k, r)| Some((r.score, k[1].parse::<usize>().ok()?, r)))
            .max_by(|a, b| a.0.total_cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
        if let Some((_, idx, row)) = best
            && let Some((base, mods)) = options.get(idx.saturating_sub(1))
        {
            found.push(SocketRow { socket, points, base: base.clone(), mods: mods.clone(), damage: row.damage, ehp: row.ehp, calm: row.calm, score: row.score });
        }
    }
    found.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.points.cmp(&b.points)));
    Ok(found)
}
