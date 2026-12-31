// SPDX-License-Identifier: AGPL-3.0-only
//! Is a second weapon set worth it? Passives that only count with one weapon set, and a different weapon per skill.
use super::passives::{ComboRow, Tree, best_swaps};
use crate::{
    config::Settings,
    measure::{UPTIME, gains, legend, measure_items, problems},
    pob_engine::Runner,
    store,
    trade::{
        Market,
        find_upgrades::saved_file,
        kinds::KINDS,
        listings::{item_link, pob_text},
        searches::SearchOptions,
    },
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub const POINTS: usize = 24;

pub fn shared(engine: &mut dyn Runner, xml: &[u8], near: usize, conditions: &str, settings: &Settings) -> Result<HashMap<String, f64>, String> {
    let tree = Tree::build(engine, xml, near, conditions, "", UPTIME, &settings.skills, &settings.disabled_skills, settings.ehp_weight)?;
    let swaps = best_swaps(&tree, engine)?;
    Ok(swaps.into_iter().map(|(new, _, _, row)| (new.name, tree.row_score(&row))).collect())
}

pub type WeaponStep = (String, Vec<String>, usize, ComboRow);

pub fn specialise(tree: &Tree, engine: &mut dyn Runner, common: &HashMap<String, f64>, most: usize) -> Result<Vec<WeaponStep>, String> {
    let mut chosen: HashSet<String> = HashSet::new();
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let mut gone: BTreeSet<String> = BTreeSet::new();
    let mut steps = vec![];
    let mut last = 0.0;
    let mut options: Vec<_> =
        best_swaps(tree, engine)?.into_iter().filter(|(new, _, _, row)| tree.row_score(row) >= common.get(&new.name).copied().unwrap_or(0.0) + 1.0).collect();
    while !options.is_empty() {
        let fits: Vec<_> = options
            .iter()
            .filter(|(new, _, ids, _)| {
                new.ids.is_disjoint(&taken)
                    && ids.is_disjoint(&gone)
                    && ids.is_disjoint(&taken)
                    && new.neighbours.iter().any(|n| !gone.contains(n) && !ids.contains(n))
                    && taken.union(&new.ids).count().max(gone.union(ids).count()) <= most
            })
            .take(12)
            .cloned()
            .collect();
        if fits.is_empty() {
            break;
        }
        let changes: Vec<(BTreeSet<String>, BTreeSet<String>)> =
            fits.iter().map(|(new, _, ids, _)| (taken.union(&new.ids).cloned().collect(), gone.union(ids).cloned().collect())).collect();
        let rows = tree.together(engine, &changes)?;
        let best = rows.iter().enumerate().filter(|(_, r)| tree.row_allowed(r)).map(|(n, r)| (tree.row_score(r), n)).max_by(|a, b| a.0.total_cmp(&b.0));
        let Some((score, at)) = best.filter(|&(s, _)| s >= last + 0.5) else { break };
        last = score;
        let (new, removed, ids, _) = fits[at].clone();
        taken = taken.union(&new.ids).cloned().collect();
        gone = gone.union(&ids).cloned().collect();
        let pts = taken.len().max(gone.len());
        steps.push((new.name.clone(), removed.into_iter().map(|r| r.name).collect(), pts, rows[at].clone()));
        chosen.insert(new.name);
        options.retain(|(n, _, _, _)| !chosen.contains(&n.name));
    }
    Ok(steps)
}

pub type WeaponOffer = (f64, f64, Value, String);

pub fn weapons(engine: &mut dyn Runner, xml: &[u8], market: &mut Market, budget: f64, settings: &Settings) -> Result<BTreeMap<String, Vec<WeaponOffer>>, String> {
    let mut best: BTreeMap<String, Vec<(f64, f64, Value, String)>> = settings.skills.iter().map(|s| (s.clone(), vec![])).collect();
    let empty_opts = SearchOptions::default();
    for kind in &KINDS {
        if !kind.slots.first().is_some_and(|s| s.starts_with("Weapon")) {
            continue;
        }
        let path = saved_file(&market.site.data, kind.name, &empty_opts);
        if !store::exists(&path).unwrap_or(false) {
            continue;
        }
        let saved = store::load(&path).map_err(|e| e.to_string())?;
        let mut priced = vec![];
        if let Some(listings) = saved["listings"].as_object() {
            for entry in listings.values() {
                let price = &entry["listing"]["price"];
                let Some(amt) = price["amount"].as_f64() else { continue };
                let curr = price["currency"].as_str().unwrap_or("");
                if let Ok(Some(rate)) = market.rate(curr)
                    && rate != 0.0
                    && amt * rate <= budget
                {
                    priced.push((amt * rate, entry.clone()));
                }
            }
        }
        if priced.is_empty() {
            continue;
        }
        let texts: Vec<String> = priced.iter().map(|(_, e)| pob_text(&e["item"], false)).collect();
        let (results, _) = measure_items(engine, xml, &texts, &kind.slots_csv(), &settings.skills, &settings.disabled_skills)?;
        for (&(index, ref slot), new) in &results {
            if index == 0 {
                continue;
            }
            let old = &results[&(0, slot.clone())];
            let (dps, _, _) = gains(new, old, settings.ehp_weight);
            let attr_broken = problems(new, old).into_iter().any(|p| p.contains("attribute"));
            if attr_broken {
                continue;
            }
            for (skill, change) in settings.skills.iter().zip(dps) {
                if change >= 3.0 {
                    let (cost, entry) = &priced[index - 1];
                    best.entry(skill.clone()).or_default().push((change, *cost, entry.clone(), slot.clone()));
                }
            }
        }
    }
    for rows in best.values_mut() {
        rows.sort_by(|a, b| b.0.total_cmp(&a.0));
        rows.truncate(3);
    }
    Ok(best)
}

pub fn value(engine: &mut dyn Runner, xml: &[u8], market: &mut Market, near: usize, budget: f64, conditions: &str, settings: &Settings) -> Result<String, String> {
    let mut lines = vec!["Passives for one weapon set: what each skill gains if it alone uses set 2 (the other keeps the tree as it is):".to_owned()];
    let common = shared(engine, xml, near, conditions, settings)?;
    for skill in &settings.skills {
        let single = vec![skill.clone()];
        let tree = Tree::build(engine, xml, near, conditions, "", UPTIME, &single, &settings.disabled_skills, settings.ehp_weight)?;
        let steps = specialise(&tree, engine, &common, POINTS)?;
        if steps.is_empty() {
            lines.push(format!("  {skill}: nothing nearby that suits it more than the other skills"));
            continue;
        }
        let end = &steps.last().unwrap().3;
        let pts = steps.last().unwrap().2;
        lines.push(format!("  {skill}: damage {:+.1}%, EHP {:+.1}% with {pts} weapon set points (of {POINTS}):", end.damage[0], end.ehp));
        for (name, removed, points, row) in &steps {
            lines.push(format!("    {points:2} points: take {name} for {} -> damage {:+.1}%, EHP {:+.1}%", removed.join(" and "), row.damage[0], row.ehp));
        }
    }
    if !common.is_empty() {
        lines.push(format!("{} swaps are as good for all skills: make them on the normal tree (passive_swaps)", common.len()));
    }
    lines.push(format!("Weapons and off hands of the last searches (up to {budget} ex) that are better for one skill:"));
    let found = weapons(engine, xml, market, budget, settings)?;
    let mut any_weapon = false;
    for (skill, rows) in &found {
        for (change, price, entry, slot) in rows {
            any_weapon = true;
            let item = &entry["item"];
            let nm = item["name"].as_str().filter(|s| !s.is_empty()).unwrap_or("-");
            let base = item["typeLine"].as_str().unwrap_or("");
            lines.push(format!(
                "  {skill}: damage {change:+.1}% | ~{price:.0} ex | {nm}, {base} in {}\n      {}",
                slot.replace("Weapon", "set 2, hand"),
                item_link(market, entry)
            ));
        }
    }
    if !any_weapon {
        lines.push("  none".into());
    }
    lines.push("Set 2 is empty until it has a weapon the skill can use, plus a quiver or off hand; without one as strong as the worn one, these gains are lost again. Damage is per use of that skill only. Points set to one weapon set count only while it is in use, EHP included.".into());
    lines.push("Before refunding, read what a passive does: PoB gives nothing for pierce, ailment chance and many conditional effects.".into());
    lines.push(legend(conditions, "", 0.0, &settings.disabled_skills, settings.ehp_weight));
    Ok(lines.join("\n"))
}
