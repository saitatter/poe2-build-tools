// SPDX-License-Identifier: AGPL-3.0-only
//! Everything that can be improved now in one list: passives, jewel sockets nearby, the instilled notable, runes, gem levels,
//! quality, runeforging, catalysts, bones and reforging on the worn items, and the upgrades found by the last searches.
use super::{augments, gems, instills, passives, polish, sockets};
use crate::{
    config::Settings,
    crafting::worn::{self, WornRow},
    measure::{TempTextFile, after_hit, average, change, combined, gains, legend, percent, problems, tables, unless_hit},
    pob_engine::Runner,
    store,
    trade::{Market, report as pages},
};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

pub const FOUND_FOR: f64 = 24.0 * 3600.0;

#[derive(Debug, Clone)]
pub struct NextRow {
    pub kind: String,
    pub name: String,
    pub place: String,
    pub score: f64,
    pub damage: f64,
    pub ehp: f64,
    pub calm: f64,
    pub price: f64,
    pub cost: String,
    pub how: String,
    pub step: Option<(String, String, String)>,
}

pub fn worth(row: &NextRow, damage_first: bool) -> f64 {
    if damage_first { row.damage + 0.1 * row.ehp } else { row.score }
}

/// The steps to take together, one per kind and place.
pub fn choose(rows: &[NextRow], mut budget: f64, damage_first: bool) -> Vec<NextRow> {
    let net = |r: &NextRow| worth(r, damage_first) - r.price / 60.0;
    let place = |r: &NextRow| match r.kind.as_str() {
        "augment" => {
            if let Some((_, ref slot, ref arg)) = r.step {
                format!("{slot}{}", arg.chars().next().unwrap_or(' '))
            } else {
                r.kind.clone()
            }
        }
        "quality" => r.name.clone(),
        _ if !r.place.is_empty() => r.place.clone(),
        _ => r.kind.clone(),
    };
    let mut cand: Vec<&NextRow> = rows.iter().filter(|r| r.step.is_some() && worth(r, damage_first) >= 1.0 && net(r) > 0.0).collect();
    cand.sort_by(|a, b| net(b).total_cmp(&net(a)));
    let mut taken = vec![];
    let mut used = HashSet::new();
    let mut named = HashSet::new();
    for row in cand {
        let p = place(row);
        let plain = row.name.split(" #").next().unwrap_or(&row.name).to_owned();
        if used.contains(&p) || named.contains(&plain) || row.price > budget {
            continue;
        }
        used.insert(p);
        named.insert(plain);
        budget -= row.price;
        taken.push(row.clone());
    }
    taken.sort_by(|a, b| (worth(b, damage_first) / (b.price + 20.0)).total_cmp(&(worth(a, damage_first) / (a.price + 20.0))));
    taken
}

pub type TogetherRow = (Vec<f64>, f64, Vec<String>);

pub fn together(engine: &mut dyn Runner, xml: &[u8], steps: &[NextRow], conditions: &str, sometimes: &str, settings: &Settings) -> Result<Vec<TogetherRow>, String> {
    let lines: Vec<String> = steps.iter().filter_map(|s| s.step.as_ref().map(|(a, b, c)| format!("{a}\t{b}\t{c}"))).collect();
    let temp = TempTextFile::write(&lines).map_err(|e| e.to_string())?;
    let slash = temp.slash();
    let found = tables(engine, xml, "together.lua", &settings.skills, &settings.disabled_skills, conditions, sometimes, &[("steps", &slash)])?;
    let hit_lines = after_hit(engine, xml, "together.lua", &settings.skills, &settings.disabled_skills, conditions, &[("steps", &slash)])?;
    let hit: Vec<_> = hit_lines.iter().map(|l| combined(std::slice::from_ref(l), 1)).collect();
    let damage: Vec<Vec<Vec<f64>>> =
        (0..=steps.len()).map(|n| found.iter().map(|state| state.iter().map(|ls| ls[n][1].parse().unwrap_or(0.0)).collect()).collect()).collect();
    let rows: Vec<_> = (0..=steps.len()).map(|n| combined(&found[0].iter().map(|ls| ls[n].clone()).collect::<Vec<_>>(), 1)).collect();
    let mut out = vec![];
    for n in 1..rows.len() {
        let dmg = change(&damage[n], &damage[0]);
        let ehp = gains(&rows[n], &rows[0], settings.ehp_weight).1.min(gains(&hit[n], &hit[0], settings.ehp_weight).1);
        out.push((dmg, ehp, problems(&rows[n], &rows[0])));
    }
    Ok(out)
}

/// Drop steps that make the combined total worse.
pub fn settle(
    mut steps: Vec<NextRow>,
    ehp_weight: f64,
    damage_first: bool,
    mut measure: impl FnMut(&[NextRow]) -> Result<Vec<TogetherRow>, String>,
) -> Result<(Vec<NextRow>, Vec<TogetherRow>), String> {
    while !steps.is_empty() {
        let found = measure(&steps)?;
        let mut before = 0.0;
        let mut worst: Option<(f64, usize)> = None;
        for (idx, (damage, ehp, _)) in found.iter().enumerate() {
            let dmg0 = damage.first().copied().unwrap_or(0.0);
            let total = if damage_first { dmg0 + 0.1 * ehp } else { dmg0 + ehp_weight * ehp };
            if total < before - 0.1 && worst.is_none_or(|(w, _)| total - before < w) {
                worst = Some((total - before, idx));
            }
            before = total;
        }
        let Some((_, idx)) = worst else {
            return Ok((steps, found));
        };
        steps.remove(idx);
    }
    Ok((steps, vec![]))
}

/// Upgrades of the last searches for this build that the budget allows.
pub fn listed(data_folder: &Path, name: &str, budget: f64, now: Option<f64>, xml: Option<&[u8]>, ehp_weight: f64) -> Vec<NextRow> {
    let now = now.unwrap_or_else(|| SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64());
    let doc = pages::rows_doc(data_folder);
    let saved = store::load(&doc).unwrap_or_default();
    let xml_str = xml.map(|b| String::from_utf8_lossy(b).into_owned());
    let mut found = vec![];
    for kept in saved.as_object().into_iter().flat_map(|m| m.values()) {
        let ts = kept["time"].as_f64().unwrap_or(0.0);
        let bname = kept["build"].as_str().unwrap_or("");
        if now - ts > FOUND_FOR || (bname != name && bname != "working") {
            continue;
        }
        for row in kept["rows"].as_array().into_iter().flatten() {
            let broken = row["broken"].as_str().unwrap_or("");
            let ex = row["ex"].as_f64().unwrap_or(f64::INFINITY);
            let old_first = row["old"].as_str().unwrap_or("").split(',').next().unwrap_or("");
            let item_name = row["name"].as_str().unwrap_or("");
            let replaced = xml_str.as_ref().is_some_and(|x| !x.contains(old_first) || x.contains(item_name));
            if broken.is_empty() && !replaced && ex <= budget {
                let dps: Vec<f64> = row["dps"].as_array().into_iter().flatten().filter_map(serde_json::Value::as_f64).collect();
                let dmg = if dps.is_empty() { 0.0 } else { dps.iter().sum::<f64>() / dps.len() as f64 };
                let ehp = row["ehp"].as_f64().unwrap_or(0.0);
                let runes = row["runes"].as_str().unwrap_or("");
                let with_r = if runes.is_empty() { String::new() } else { format!(", with {runes}") };
                found.push(NextRow {
                    kind: "item".into(),
                    name: format!("{item_name}, {}", row["base"].as_str().unwrap_or("")),
                    place: String::new(),
                    score: dmg + ehp_weight * ehp,
                    damage: dmg,
                    ehp,
                    calm: ehp,
                    price: ex,
                    cost: String::new(),
                    how: format!(
                        "{}, in place of {}{with_r} | {}",
                        row["slot"].as_str().unwrap_or(""),
                        row["old"].as_str().unwrap_or(""),
                        row["link"].as_str().unwrap_or("")
                    ),
                    step: None,
                });
            }
        }
    }
    found
}

#[allow(clippy::too_many_arguments)]
pub fn report(
    rows: &[NextRow],
    steps: &[NextRow],
    measured: &[TogetherRow],
    conditions: &str,
    sometimes: &str,
    uptime: f64,
    budget: f64,
    damage_first: bool,
    crafts: &[WornRow],
    craft_notes: &[String],
    settings: &Settings,
) -> String {
    let mut lines = vec![format!("Up to {budget:.0} ex, best first, each measured alone:")];
    let mut ordered: Vec<&NextRow> = rows.iter().collect();
    ordered.sort_by(|a, b| worth(b, damage_first).total_cmp(&worth(a, damage_first)));
    if ordered.is_empty() {
        lines.push("  nothing".into());
    } else {
        for r in ordered.into_iter().take(20) {
            let cost_s = if r.price > 0.0 {
                format!("~{:.0} ex", r.price)
            } else if !r.cost.is_empty() {
                r.cost.clone()
            } else {
                "gold".into()
            };
            lines.push(format!("  {:+5.1} | damage {:+.1}%, EHP {:+.1}% | {cost_s} | {} | {}{}", r.score, r.damage, r.ehp, r.name, r.how, unless_hit(r.ehp, r.calm)));
        }
    }
    if !steps.is_empty() {
        lines.push("One after another, measured together (total change after each step):".into());
        let mut spent = 0.0;
        for (step, (damage, ehp, broken)) in steps.iter().zip(measured) {
            spent += step.price;
            let brk = if broken.is_empty() { String::new() } else { format!(" | BREAKS: {}", broken.join(", ")) };
            lines.push(format!("  {} | ~{spent:.0} ex in total | damage {}, EHP {ehp:+.1}%{brk}", step.name, percent(damage)));
        }
    }
    if rows.iter().any(|r| r.kind == "socket") {
        lines.push("Jewel sockets are not in the total: they need a new point or a jewel you do not have, and the jewel is an example, not a listing.".into());
    }
    if rows.iter().any(|r| r.kind == "item") {
        lines.push("Items are not in the total: check them with check_set. A new amulet loses the instilled notable and a new armour piece or weapon its runes, so buy those first.".into());
    } else {
        lines.push("No upgrades from the last day: run find_upgrades for the slots to include items.".into());
    }
    if !crafts.is_empty() || !craft_notes.is_empty() {
        lines.extend(worn::lines(crafts, craft_notes));
    }
    lines.push("PoB counts nothing for many triggers and buffs: see the notes of stats and gem_quality.".into());
    lines.push(legend(conditions, sometimes, uptime, &settings.disabled_skills, settings.ehp_weight));
    lines.join("\n")
}

#[allow(clippy::too_many_arguments)]
pub fn value(
    engine: &mut dyn Runner,
    xml: &[u8],
    build_name: &str,
    market: &mut Market,
    budget: Option<f64>,
    conditions: &str,
    sometimes: &str,
    uptime: f64,
    damage_first: bool,
    settings: &Settings,
) -> Result<String, String> {
    let budget = budget.unwrap_or_else(|| settings.budgets.iter().copied().fold(0.0_f64, f64::max));
    let known: HashMap<String, f64> = market.ninja().map_err(|e| format!("no prices, so nothing can be compared: {e}"))?.iter().map(|(k, &v)| (k.clone(), v)).collect();
    let mut rows: Vec<NextRow> = vec![];
    // 1. Polish
    let v_costs = polish::verisium(market);
    for r in polish::best(&polish::rank(engine, xml, &known, conditions, &v_costs, settings)?) {
        if r.price.is_some_and(|p| p <= budget) && r.score > 0.3 {
            let mut how = vec![r.how];
            how.extend(r.cautions.into_iter().map(|c| format!("CAREFUL: {c}")));
            rows.push(NextRow {
                kind: r.kind,
                name: r.name,
                place: r.place,
                score: r.score,
                damage: r.damage,
                ehp: r.ehp,
                calm: r.ehp,
                price: r.price.unwrap_or(0.0),
                cost: r.cost,
                how: how.join("; "),
                step: Some(r.step),
            });
        }
    }
    // 2. Passives
    let tree = passives::Tree::build(engine, xml, 5, conditions, sometimes, uptime, &settings.skills, &settings.disabled_skills, settings.ehp_weight)?;
    let found_swaps = passives::best_swaps(&tree, engine)?;
    let max_ehp4 = found_swaps.iter().take(4).map(|f| f.3.ehp).fold(f64::NEG_INFINITY, f64::max);
    let mut pick_swaps: Vec<_> = found_swaps.iter().take(4).cloned().collect();
    if let Some(t) = found_swaps.iter().skip(4).max_by(|a, b| a.3.ehp.total_cmp(&b.3.ehp))
        && t.3.ehp > max_ehp4
    {
        pick_swaps.push(t.clone());
    }
    for (new, removed, ids, row) in pick_swaps {
        let sc = tree.row_score(&row);
        if sc > 0.3 {
            rows.push(NextRow {
                kind: "passives".into(),
                name: new.name,
                place: String::new(),
                score: sc,
                damage: average(&row.damage, uptime),
                ehp: row.ehp,
                calm: row.calm,
                price: 0.0,
                cost: String::new(),
                how: format!("refund {}", removed.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(" and ")),
                step: Some(("passives".into(), new.ids.into_iter().collect::<Vec<_>>().join(","), ids.into_iter().collect::<Vec<_>>().join(","))),
            });
        }
    }
    // 3. Sockets
    for s in sockets::rank(engine, xml, conditions, sometimes, uptime, settings)?.into_iter().take(3) {
        if s.score > 0.3 {
            let pts = if s.points > 0 { format!("{} new passive point{}", s.points, if s.points == 1 { "" } else { "s" }) } else { "no new point".into() };
            rows.push(NextRow {
                kind: "socket".into(),
                name: format!("{} in {} jewel socket #{}", s.base, if s.points > 0 { "a new" } else { "the empty" }, s.socket),
                place: String::new(),
                score: s.score,
                damage: s.damage,
                ehp: s.ehp,
                calm: s.calm,
                price: 0.0,
                cost: format!("{pts} and a jewel"),
                how: format!("middle rolls of: {}; find one with search_item", s.mods.join("; ")),
                step: None,
            });
        }
    }
    // 4. Instills
    let (worn_instill, inst_rows) = instills::rank(engine, xml, conditions, sometimes, Some(&known), Some(budget), settings)?;
    let inst_score = |r: &instills::InstillRow| average(&r.damage, uptime) + settings.ehp_weight * r.ehp;
    let now_inst = inst_rows.iter().find(|r| r.name == worn_instill);
    let (old_s, old_d, old_e) = now_inst.map_or((0.0, 0.0, 0.0), |n| (inst_score(n), average(&n.damage, uptime), n.ehp));
    let mut inst_cand: Vec<NextRow> = vec![];
    for r in &inst_rows {
        if r.name == worn_instill || r.short > 0 {
            continue;
        }
        let Some(p) = instills::cost(&r.recipe, &known).filter(|&p| p <= budget) else { continue };
        let sc = inst_score(r) - old_s;
        if sc > 0.3 {
            let rec = r.recipe.iter().map(|e| instills::emotion_item(e)).collect::<Vec<_>>().join(", ");
            inst_cand.push(NextRow {
                kind: "instill".into(),
                name: r.name.clone(),
                place: String::new(),
                score: sc,
                damage: average(&r.damage, uptime) - old_d,
                ehp: r.ehp - old_e,
                calm: r.calm - old_e,
                price: p,
                cost: String::new(),
                how: format!("{rec} on the amulet, in place of {}", if worn_instill.is_empty() { "nothing" } else { &worn_instill }),
                step: Some(("instill".into(), r.name.clone(), String::new())),
            });
        }
    }
    inst_cand.sort_by(|a, b| b.score.total_cmp(&a.score));
    rows.extend(inst_cand.into_iter().take(4));
    // 5. Gems
    let prism = known.get("gemcutter's prism").copied().unwrap_or(0.0);
    for g in gems::rank(engine, xml, conditions, settings)? {
        let sc = g.damage + settings.ehp_weight * g.ehp;
        if sc > 0.3 {
            let count = gems::prisms(&g);
            rows.push(NextRow {
                kind: "quality".into(),
                name: format!("{} to 20% quality", g.gem),
                place: String::new(),
                score: sc,
                damage: g.damage,
                ehp: g.ehp,
                calm: g.ehp,
                price: f64::from(count) * prism,
                cost: String::new(),
                how: format!("{count} Gemcutter's Prisms"),
                step: Some(("quality".into(), g.gem, String::new())),
            });
        }
    }
    // 6. Augments
    for (slot, pob_slot) in augments::SLOTS {
        let Ok((filled, aug_rows)) = augments::rank(engine, xml, slot, conditions, settings) else { continue };
        let sock_nums: std::collections::BTreeSet<usize> = aug_rows.iter().map(|r| r.socket).collect();
        for sock in sock_nums {
            let cur = filled.get(sock.saturating_sub(1)).map_or("None", String::as_str);
            if cur.contains(augments::EXTRA) {
                continue;
            }
            let fits: Vec<augments::Row> =
                aug_rows.iter().filter(|r| r.socket == sock && r.broken.is_empty() && known.get(&r.name.to_lowercase()).is_some_and(|&p| p <= budget)).cloned().collect();
            if let Some(best) = augments::best_value(&fits, |r| known.get(&r.name.to_lowercase()).copied())
                && best.score > 0.3
            {
                let p = known[&best.name.to_lowercase()];
                let mean_dps = if best.dps.is_empty() { 0.0 } else { best.dps.iter().sum::<f64>() / best.dps.len() as f64 };
                rows.push(NextRow {
                    kind: "augment".into(),
                    name: best.name.clone(),
                    place: String::new(),
                    score: best.score,
                    damage: mean_dps,
                    ehp: best.ehp,
                    calm: best.ehp,
                    price: p,
                    cost: String::new(),
                    how: format!("{pob_slot} socket {sock}, in place of {cur}"),
                    step: Some(("augment".into(), pob_slot.into(), format!("{sock} {}", best.name))),
                });
            }
        }
    }
    // 7. Worn crafts
    let (craft_rows, craft_notes) = worn::rank(engine, xml, market, &known, None, (0, 1), settings)?;
    let craft_rows: Vec<WornRow> = craft_rows.into_iter().filter(|r| r.price.unwrap_or(0.0) <= budget).collect();

    let chosen = choose(&rows, budget, damage_first);
    let (steps, measured) = settle(chosen, settings.ehp_weight, damage_first, |some| together(engine, xml, some, conditions, sometimes, settings))?;
    let mut all_rows = rows;
    all_rows.extend(listed(&market.site.data, build_name, budget, None, Some(xml), settings.ehp_weight));
    Ok(report(&all_rows, &steps, &measured, conditions, sometimes, uptime, budget, damage_first, &craft_rows, &craft_notes, settings))
}
