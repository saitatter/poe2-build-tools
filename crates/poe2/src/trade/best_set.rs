// SPDX-License-Identifier: AGPL-3.0-only
//! The best set of items for a budget, out of the listings find_upgrades has saved.
use super::{
    Market,
    find_upgrades::{saved_file, variants, worn_runes},
    kinds::{KINDS, by_name, is_flask},
    listings::{drawbacks, item_link},
    searches::SearchOptions,
};
use crate::{
    config::Settings,
    measure::{Numbers, TempTextFile, cautions, combined, gains, measure_items, problems, tables},
    pob_engine::Runner,
    store,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

pub const HOURS: f64 = 48.0;
pub const PER_SLOT: usize = 14;
pub const WIDTH: usize = 30;
pub const PRICE_STEPS: usize = 12;
pub const MEASURED: usize = 40;
pub const SUMS_LEN: usize = 8; // fire, cold, lightning, str, dex, int, spirit, move

#[derive(Debug, Clone)]
pub struct Candidate {
    pub price: f64,
    pub entry: Value,
    pub runes: String,
    pub text: usize,
    pub score: f64,
    pub change: Vec<f64>,
    pub short: i32,
}

impl Candidate {
    pub fn id(&self) -> &str {
        self.entry["id"].as_str().unwrap_or("")
    }
}

pub fn saved_listings(market: &Market, names: &[String], hours: f64, now: Option<f64>) -> (HashMap<String, Vec<Value>>, Vec<String>) {
    let mut found = HashMap::new();
    let mut notes = vec![];
    let now = now.unwrap_or_else(|| market.site.clock.now());
    let empty_opts = SearchOptions::default();
    for name in names {
        let path = saved_file(&market.site.data, name, &empty_opts);
        let saved = store::load(&path).unwrap_or(Value::Null);
        let listings: Vec<Value> = saved["listings"].as_object().map(|m| m.values().cloned().collect()).unwrap_or_default();
        if listings.is_empty() || saved["league"].as_str() != Some(market.league.as_str()) {
            notes.push(format!("{name}: no saved search"));
            continue;
        }
        let stamp = store::stamp(&path).unwrap_or(0.0);
        let age = (now - stamp) / 3600.0;
        if age > hours {
            notes.push(format!("{name}: the search is {age:.0} h old, left out"));
            continue;
        }
        found.insert(name.clone(), listings);
        if age > 6.0 {
            notes.push(format!("{name}: the search is {age:.0} h old, some items may be sold"));
        }
    }
    (found, notes)
}

/// Items that are the best for their price, by score or by score with resistances counted too.
pub fn shortlist(rows: &[Candidate], most: usize) -> Vec<Candidate> {
    fn helps(r: &Candidate) -> f64 {
        let start = r.change.len().saturating_sub(SUMS_LEN);
        0.15 * r.change[start..start + 3].iter().sum::<f64>()
    }
    let metrics: [fn(&Candidate) -> f64; 3] = [|r| r.score, |r| r.score + helps(r), |r| 0.3 * r.score + helps(r)];
    let mut kept: BTreeMap<usize, Candidate> = BTreeMap::new();
    for metric in &metrics {
        let mut ordered: Vec<&Candidate> = rows.iter().collect();
        ordered.sort_by(|a, b| a.price.total_cmp(&b.price).then_with(|| metric(b).total_cmp(&metric(a))));
        let mut best = -1e9;
        let mut front = vec![];
        for row in ordered {
            let v = metric(row);
            if v > best + 0.3 {
                best = v;
                front.push(row);
            }
        }
        let keep_n = most / 3 + 1;
        let start = front.len().saturating_sub(keep_n);
        for row in &front[start..] {
            kept.insert(row.text, (*row).clone());
        }
    }
    kept.into_values().collect()
}

pub type CandidatesResult = (BTreeMap<String, Vec<Candidate>>, Vec<String>, Option<Numbers>);

pub fn candidates(
    engine: &mut dyn Runner,
    xml: &[u8],
    market: &mut Market,
    listings: &HashMap<String, Vec<Value>>,
    budget: f64,
    settings: &Settings,
) -> Result<CandidatesResult, String> {
    let mut slots: BTreeMap<String, Vec<Candidate>> = BTreeMap::new();
    let mut texts: Vec<String> = vec![];
    let mut old: Option<Numbers> = None;
    for (name, entries) in listings {
        let Some(kind) = by_name(name) else { continue };
        let mut owners = vec![];
        let mut own = vec![];
        let mine = worn_runes(xml, name);
        for entry in entries {
            let price = &entry["listing"]["price"];
            let Some(amt) = price["amount"].as_f64() else { continue };
            let curr = price["currency"].as_str().unwrap_or("");
            let Some(rate) = market.rate(curr).map_err(|e| e.to_string())?.filter(|&r| r != 0.0) else { continue };
            if amt * rate <= budget && drawbacks(&entry["item"]).is_empty() {
                for (runes, text) in variants(&entry["item"], name, &mine) {
                    owners.push((entry.clone(), amt * rate, runes));
                    own.push(text);
                }
            }
        }
        let (results, _) = measure_items(engine, xml, &own, &kind.slots_csv(), &settings.skills, &settings.disabled_skills)?;
        for (&(index, ref slot), new) in &results {
            if index == 0 {
                if old.is_none() {
                    old = Some(new.clone());
                }
                continue;
            }
            let now = &results[&(0, slot.clone())];
            if new.dps.contains(&0.0) || new.ehp == 0.0 {
                continue;
            }
            let (entry, price, runes) = &owners[index - 1];
            let mut change: Vec<f64> = new.dps.iter().zip(&now.dps).map(|(&n, &o)| (n / o).ln()).collect();
            change.push((new.ehp / now.ehp).ln());
            change.extend([
                new.fire - now.fire,
                new.cold - now.cold,
                new.lightning - now.lightning,
                new.str_stat - now.str_stat,
                new.dex - now.dex,
                new.int_stat - now.int_stat,
                new.spirit - now.spirit,
                new.move_speed - now.move_speed,
            ]);
            slots.entry(slot.clone()).or_default().push(Candidate {
                price: *price,
                entry: entry.clone(),
                runes: runes.clone(),
                text: texts.len() + index,
                score: gains(new, now, settings.ehp_weight).2,
                change,
                short: (new.short - now.short) as i32,
            });
        }
        texts.extend(own);
    }
    let shortened = slots.into_iter().map(|(s, rows)| (s, shortlist(&rows, PER_SLOT))).collect();
    Ok((shortened, texts, old))
}

/// `(score, what is missing in points)` of a set from the sum of its changes.
pub fn estimate(change: &[f64], old_spirit: f64, skills_count: usize, ehp_weight: f64, damage_first: bool) -> (f64, f64) {
    let damage = if skills_count == 0 { 0.0 } else { change[..skills_count].iter().map(|&c| c.exp() - 1.0).sum::<f64>() / skills_count as f64 * 100.0 };
    let ehp = (change[skills_count].exp() - 1.0) * 100.0;
    let sums = &change[skills_count + 1..];
    let lost = (-sums[0]).max(0.0) + (-sums[1]).max(0.0) + (-sums[2]).max(0.0) + (-(old_spirit + sums[6])).max(0.0) + (-sums[7]).max(0.0);
    let weight = if damage_first { 0.1 } else { ehp_weight };
    (damage + weight * ehp, lost)
}

/// Sets `[(score, missing, price, {slot: candidate})]` put together slot by slot.
pub fn assemble(
    slots: &BTreeMap<String, Vec<Candidate>>,
    old_spirit: f64,
    budget: f64,
    skills_count: usize,
    ehp_weight: f64,
    damage_first: bool,
) -> Vec<(f64, f64, f64, BTreeMap<String, Candidate>)> {
    type BeamState = (f64, Vec<f64>, Vec<(String, Candidate)>);
    let size = skills_count + 1 + SUMS_LEN;
    let mut states: Vec<BeamState> = vec![(0.0, vec![0.0; size], vec![])];
    let mut order: Vec<&String> = slots.keys().collect();
    order.sort_by(|a, b| {
        let max_s = |k: &String| slots[k].iter().map(|r| r.score).fold(-1e9_f64, f64::max);
        max_s(b).total_cmp(&max_s(a))
    });
    let rate = |change: &[f64]| {
        let (sc, lost) = estimate(change, old_spirit, skills_count, ehp_weight, damage_first);
        sc - 0.7 * lost
    };
    for slot in order {
        let mut grown = states.clone();
        for (price, change, picks) in &states {
            let taken: HashSet<&str> = picks.iter().map(|(_, c)| c.id()).collect();
            for row in &slots[slot] {
                if price + row.price <= budget && !taken.contains(row.id()) {
                    let sum: Vec<f64> = change.iter().zip(&row.change).map(|(a, b)| a + b).collect();
                    let mut next = picks.clone();
                    next.push((slot.clone(), row.clone()));
                    grown.push((price + row.price, sum, next));
                }
            }
        }
        let mut steps: BTreeMap<i64, Vec<BeamState>> = BTreeMap::new();
        for st in grown {
            let bucket = (st.0 / budget * PRICE_STEPS as f64) as i64;
            steps.entry(bucket).or_default().push(st);
        }
        states = vec![];
        for (_, mut group) in steps {
            group.sort_by(|a, b| rate(&b.1).total_cmp(&rate(&a.1)));
            group.truncate(WIDTH);
            states.extend(group);
        }
    }
    states
        .into_iter()
        .filter(|(_, _, picks)| !picks.is_empty())
        .map(|(price, change, picks)| {
            let (sc, lost) = estimate(&change, old_spirit, skills_count, ehp_weight, damage_first);
            (sc, lost, price, picks.into_iter().collect())
        })
        .collect()
}

pub fn whole(
    engine: &mut dyn Runner,
    xml: &[u8],
    texts: &[String],
    sets: &[BTreeMap<String, Candidate>],
    skills: &[String],
    disabled: &str,
) -> Result<(Numbers, Vec<Numbers>), String> {
    let items_file = TempTextFile::write(texts).map_err(|e| e.to_string())?;
    let set_lines: Vec<String> = sets.iter().map(|one| one.iter().map(|(slot, c)| format!("{}@{slot}", c.text)).collect::<Vec<_>>().join("|")).collect();
    let sets_file = TempTextFile::write(&set_lines).map_err(|e| e.to_string())?;
    let items_slash = items_file.slash();
    let sets_slash = sets_file.slash();
    let found = tables(engine, xml, "sets.lua", skills, disabled, "", "", &[("items", &items_slash), ("sets", &sets_slash)])?;
    let per_skill = &found[0];
    let mut rows = vec![];
    for n in 0..=sets.len() {
        let slice: Vec<Vec<String>> = per_skill.iter().filter_map(|lines| lines.get(n).cloned()).collect();
        rows.push(combined(&slice, 1));
    }
    let old = rows.remove(0);
    Ok((old, rows))
}

/// Climb from a set by changing, adding or leaving out one item at a time.
pub fn improve<T>(
    mut now: BTreeMap<String, Candidate>,
    mut value: f64,
    slots: &BTreeMap<String, Vec<Candidate>>,
    budget: f64,
    most: usize,
    mut measure: impl FnMut(&[BTreeMap<String, Candidate>]) -> Result<Vec<T>, String>,
    mut worth: impl FnMut(&T, &BTreeMap<String, Candidate>) -> f64,
) -> Result<(BTreeMap<String, Candidate>, f64), String> {
    for _ in 0..most {
        let mut tried: Vec<BTreeMap<String, Candidate>> = vec![];
        for (slot, rows) in slots {
            let mut rest = now.clone();
            let current = rest.remove(slot);
            let spent: f64 = rest.values().map(|c| c.price).sum();
            let taken: HashSet<String> = rest.values().map(|c| c.id().to_owned()).collect();
            for r in rows {
                if spent + r.price <= budget && !taken.contains(r.id()) && current.as_ref().is_none_or(|cur| cur.text != r.text) {
                    let mut cand = rest.clone();
                    cand.insert(slot.clone(), r.clone());
                    tried.push(cand);
                }
            }
            if current.is_some() && !rest.is_empty() {
                tried.push(rest);
            }
        }
        if tried.is_empty() {
            break;
        }
        let measured = measure(&tried)?;
        let Some((best_val, best_idx)) = measured.iter().zip(&tried).enumerate().map(|(i, (m, s))| (worth(m, s), i)).max_by(|a, b| a.0.total_cmp(&b.0)) else {
            break;
        };
        if best_val <= value + 0.2 {
            break;
        }
        now = tried.swap_remove(best_idx);
        value = best_val;
    }
    Ok((now, value))
}

#[allow(clippy::too_many_arguments)]
pub fn value(
    engine: &mut dyn Runner,
    xml: &[u8],
    market: &mut Market,
    budget: f64,
    names: &[String],
    hours: f64,
    damage_first: bool,
    settings: &Settings,
) -> Result<String, String> {
    let empty_opts = SearchOptions::default();
    let names: Vec<String> = if names.is_empty() {
        KINDS
            .iter()
            .filter(|k| !is_flask(k.name) && store::exists(saved_file(&market.site.data, k.name, &empty_opts)).unwrap_or(false))
            .map(|k| k.name.to_owned())
            .collect()
    } else {
        names.to_vec()
    };
    let unknown: Vec<&String> = names.iter().filter(|n| by_name(n).is_none() || is_flask(n)).collect();
    if !unknown.is_empty() {
        let valid: Vec<&str> = KINDS.iter().filter(|k| !is_flask(k.name)).map(|k| k.name).collect();
        return Err(format!("unknown slot {}: use {}", unknown.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "), valid.join(", ")));
    }
    if budget <= 0.0 {
        return Err("the budget has to be more than 0".into());
    }
    let (listings, notes) = saved_listings(market, &names, hours, None);
    if listings.is_empty() {
        return Err(format!("no recent listings: run find_upgrades for the slots first\n{}", notes.join("\n")));
    }
    let (slots, texts, _) = candidates(engine, xml, market, &listings, budget, settings)?;
    let slots: BTreeMap<String, Vec<Candidate>> = slots.into_iter().filter(|(_, rows)| !rows.is_empty()).collect();
    if slots.is_empty() {
        return Err(format!("none of the saved listings costs {budget} ex or less"));
    }
    let (old, _) = whole(engine, xml, &texts, &[], &settings.skills, &settings.disabled_skills)?;
    let mut assembled = assemble(&slots, old.spirit, budget, settings.skills.len(), settings.ehp_weight, damage_first);
    assembled.sort_by(|a, b| (b.0 - 0.7 * b.1).total_cmp(&(a.0 - 0.7 * a.1)));
    assembled.truncate(4 * MEASURED);
    assembled.sort_by(|a, b| (a.1 > 12.0).cmp(&(b.1 > 12.0)).then_with(|| b.0.total_cmp(&a.0)));
    let sets: Vec<BTreeMap<String, Candidate>> = assembled.into_iter().take(MEASURED).map(|s| s.3).collect();
    if sets.is_empty() {
        let mut lines = vec![format!("No set for up to {budget} ex improves the build without breaking something.")];
        lines.extend(notes);
        return Ok(lines.join("\n"));
    }
    let ehp_w = if damage_first { 0.1 } else { settings.ehp_weight };
    let score_set = |new: &Numbers, items: &BTreeMap<String, Candidate>| {
        let (dps, ehp, _) = gains(new, &old, settings.ehp_weight);
        let mean_dps = if dps.is_empty() { 0.0 } else { dps.iter().sum::<f64>() / dps.len() as f64 };
        let spent: f64 = items.values().map(|c| c.price).sum();
        mean_dps + ehp_w * ehp - 100.0 * problems(new, &old).len() as f64 - 2.0 * spent / budget
    };
    let initial = whole(engine, xml, &texts, &sets, &settings.skills, &settings.disabled_skills)?.1;
    let mut ranked: Vec<(f64, usize)> = initial.iter().zip(&sets).enumerate().map(|(i, (m, s))| (score_set(m, s), i)).collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut best_set = sets[ranked[0].1].clone();
    let mut best_val = f64::NEG_INFINITY;
    for &(val, idx) in ranked.iter().take(3) {
        let (cand, cval) =
            improve(sets[idx].clone(), val, &slots, budget, 4, |some| Ok(whole(engine, xml, &texts, some, &settings.skills, &settings.disabled_skills)?.1), score_set)?;
        if cval > best_val {
            best_val = cval;
            best_set = cand;
        }
    }
    let new = whole(engine, xml, &texts, std::slice::from_ref(&best_set), &settings.skills, &settings.disabled_skills)?.1.remove(0);
    if !problems(&new, &old).is_empty() || gains(&new, &old, settings.ehp_weight).2 < 1.0 {
        let mut lines = vec![format!("No set for up to {budget} ex improves the build without breaking something.")];
        lines.extend(notes);
        return Ok(lines.join("\n"));
    }
    let mut order: Vec<(String, Candidate)> = vec![];
    let mut left = best_set.clone();
    let mut step_nums: HashMap<String, Numbers> = HashMap::new();
    while !left.is_empty() {
        let bought: BTreeMap<String, Candidate> = order.iter().cloned().collect();
        let keys: Vec<String> = left.keys().cloned().collect();
        let tried: Vec<BTreeMap<String, Candidate>> = keys
            .iter()
            .map(|slot| {
                let mut m = bought.clone();
                m.insert(slot.clone(), left[slot].clone());
                m
            })
            .collect();
        let rows = whole(engine, xml, &texts, &tried, &settings.skills, &settings.disabled_skills)?.1;
        let (slot, row) = keys
            .into_iter()
            .zip(rows)
            .min_by(|a, b| {
                problems(&a.1, &old)
                    .len()
                    .cmp(&problems(&b.1, &old).len())
                    .then_with(|| gains(&b.1, &old, settings.ehp_weight).2.total_cmp(&gains(&a.1, &old, settings.ehp_weight).2))
            })
            .unwrap();
        let cand = left.remove(&slot).unwrap();
        order.push((slot.clone(), cand));
        step_nums.insert(slot, row);
    }
    let (dps, ehp, score) = gains(&new, &old, settings.ehp_weight);
    let total_price: f64 = best_set.values().map(|c| c.price).sum();
    let mut lines = vec![format!("Best set found for up to {budget} ex, measured together: ~{total_price:.0} ex | score {score:+.1}")];
    for (s, d) in settings.skills.iter().zip(&dps) {
        lines.push(format!("  {s:<16} {d:+.1}%"));
    }
    lines.push(format!("  {:<16} {ehp:+.1}%", "EHP"));
    for c in cautions(&new, &old) {
        lines.push(format!("CAREFUL: {c}"));
    }
    lines.push(String::new());
    lines.push("In this order (the numbers are the total after each step):".into());
    for (i, (slot, c)) in order.iter().enumerate() {
        let row = &step_nums[slot];
        let item = &c.entry["item"];
        let (sdps, sehp, _) = gains(row, &old, settings.ehp_weight);
        let mean_dps = if sdps.is_empty() { 0.0 } else { sdps.iter().sum::<f64>() / sdps.len() as f64 };
        let broken = problems(row, &old);
        let name = item["name"].as_str().filter(|s| !s.is_empty()).unwrap_or("-");
        let base = item["typeLine"].as_str().unwrap_or("");
        let with_r = if c.runes.is_empty() { String::new() } else { format!(" with {}", c.runes) };
        let amt = c.entry["listing"]["price"]["amount"].as_f64().unwrap_or(0.0);
        let curr = c.entry["listing"]["price"]["currency"].as_str().unwrap_or("");
        let until = if broken.is_empty() { String::new() } else { format!(" | until the rest is bought: {}", broken.join(", ")) };
        lines.push(format!("  {}. {slot}: {name}, {base}{with_r} | {amt} {curr} (~{:.0} ex) | damage {mean_dps:+.1}%, EHP {sehp:+.1}%{until}", i + 1, c.price));
        lines.push(format!("     {}", item_link(market, &c.entry)));
    }
    lines.push(String::new());
    lines.extend(notes);
    let off = if settings.disabled_skills.is_empty() { "nothing" } else { &settings.disabled_skills };
    lines.push(format!(
        "Only saved listings were used: an item that is gone changes the set, so open all links before buying the first one, and run this again if one is missing. Runes are not in the prices. PoB numbers against a Pinnacle boss with {off} off."
    ));
    Ok(lines.join("\n"))
}
