// SPDX-License-Identifier: AGPL-3.0-only
//! Crafting modifier identification, spawn weights, orb simulation (Bench), Shield, Judge, and odds.
pub mod corruption;
pub mod plan;
pub mod sell_plan;
mod study;
pub mod worn;

pub use study::{Studied, confirm, study};

use crate::measure::CAP;
use crate::util::general;
use regex::Regex;
use serde_json::{Map, Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

pub const SITE: &str = "https://www.craftofexile.com/json/poe2/main/poec_data.json";
pub const LIMITS: [&str; 8] = ["Str", "Dex", "Int", "fire res", "cold res", "lightning res", "movement speed", "spirit"];

macro_rules! pat {
    ($name:ident, $re:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($re).unwrap());
    };
}
pat!(RANGE, r"\((-?[\d.]+)-(-?[\d.]+)\)|(\d+(?:\.\d+)?)");
pat!(PLUS_HASH, r"\+#");
pat!(ADV_HEADER, r"(?m)^\{.*Modifier.*\}");
pat!(ROLLED, r"(\d)\(-?[\d.]+--?[\d.]+\)");
pat!(PAREN_TAG, r"\((\w+)\)");

#[derive(Debug, Clone, PartialEq)]
pub struct Mod {
    pub id: usize,
    pub side: String,
    pub group: String,
    pub level: u32,
    pub weight: f64,
    pub lines: Vec<String>,
    pub effect: Vec<f64>,
    pub fractured: bool,
    pub made: String,
    pub tags: Vec<String>,
}

/// The modifier without its numbers; the lines of a hybrid in a fixed order, because sources order them differently.
pub fn template(text: &str) -> String {
    let mut parts = vec![];
    for piece in text.split('\x1f') {
        let mut start = 0usize;
        let bytes = piece.as_bytes();
        let mut i = 0usize;
        while i + 2 < bytes.len() {
            if bytes[i] == b',' && bytes[i + 1] == b' ' && matches!(bytes[i + 2], b'+' | b'#' | b'(' | b'0'..=b'9') {
                parts.push(&piece[start..i]);
                start = i + 2;
                i += 2;
                continue;
            }
            i += 1;
        }
        parts.push(&piece[start..]);
    }
    let mut norm: Vec<String> = parts
        .into_iter()
        .map(|part| {
            let replaced = RANGE.replace_all(part, "#");
            PLUS_HASH.replace_all(&replaced, "#").trim().to_lowercase()
        })
        .collect();
    norm.sort();
    norm.join(", ")
}

pub fn ranges(text: &str) -> Vec<(f64, f64)> {
    RANGE
        .captures_iter(text)
        .filter_map(|c| {
            if let (Some(a), Some(b)) = (c.get(1), c.get(2)) {
                Some((a.as_str().parse().ok()?, b.as_str().parse().ok()?))
            } else {
                let v: f64 = c.get(3)?.as_str().parse().ok()?;
                Some((v, v))
            }
        })
        .collect()
}

pub fn fill(text: &str, values: &[f64]) -> String {
    let decimal = text.contains('.');
    let mut idx = 0usize;
    RANGE
        .replace_all(text, |_c: &regex::Captures| {
            let v = values.get(idx).copied().unwrap_or(0.0);
            idx += 1;
            let rounded = if decimal { (v * 100.0).round() / 100.0 } else { v.round() };
            general(rounded, 6)
        })
        .into_owned()
}

pub fn middle(text: &str) -> String {
    let mids: Vec<f64> = ranges(text).into_iter().map(|(a, b)| (a + b) / 2.0).collect();
    fill(text, &mids)
}

pub fn one_by_one(text: &str) -> String {
    if !ADV_HEADER.is_match(text) {
        return text.to_owned();
    }
    let mut lines = vec![];
    let mut flags = String::new();
    for line in text.lines() {
        if line.starts_with('{') {
            let head = line.split('\u{2014}').next().unwrap_or("").split('"').next().unwrap_or("").to_lowercase();
            flags.clear();
            for f in ["implicit", "fractured", "desecrated", "crafted"] {
                if head.contains(f) {
                    flags.push_str(&format!(" ({f})"));
                }
            }
            continue;
        }
        if line.starts_with("---") {
            flags.clear();
            lines.push(line.to_owned());
            continue;
        }
        let mut s = line.to_owned();
        if !s.trim().is_empty() {
            let stripped = ROLLED.replace_all(&s, "$1");
            let mut clean = stripped.split(" \u{2014} ").next().unwrap_or("").trim().to_owned();
            for cap in PAREN_TAG.captures_iter(&flags) {
                let tag = format!("({})", &cap[1]);
                if !clean.contains(&tag) {
                    clean.push(' ');
                    clean.push_str(&tag);
                }
            }
            s = clean;
        }
        lines.push(s);
    }
    lines.join("\n")
}

/// (side, group, level, text, source)
pub type AffixDef = (String, String, u32, String, String);
pub type Identified = (Option<AffixDef>, Vec<String>, String);

pub fn identify(lines: &[(String, String)], affixes: &[AffixDef], limit: usize, notes: Option<&mut Vec<String>>) -> Vec<Identified> {
    let keys: Vec<String> = lines.iter().map(|(_, t)| template(t)).collect();
    let values: Vec<Vec<f64>> = lines.iter().map(|(_, t)| ranges(t).into_iter().map(|(a, _)| a).collect()).collect();

    let mut known: Vec<(usize, HashMap<usize, String>)> = vec![];
    for (ai, affix) in affixes.iter().enumerate() {
        let parts: Vec<&str> = affix.3.split('\x1f').collect();
        let places: Vec<Vec<usize>> = parts.iter().map(|part| keys.iter().enumerate().filter(|(_, k)| *k == &template(part)).map(|(i, _)| i).collect()).collect();
        if places.iter().any(Vec::is_empty) {
            continue;
        }
        let mut combos: Vec<Vec<usize>> = vec![vec![]];
        for p in &places {
            let mut next = vec![];
            for prefix in &combos {
                for &idx in p {
                    if !prefix.contains(&idx) {
                        let mut c = prefix.clone();
                        c.push(idx);
                        next.push(c);
                    }
                }
            }
            combos = next;
        }
        for touched in combos {
            let map: HashMap<usize, String> = touched.into_iter().zip(parts.iter().map(|s| (*s).to_owned())).collect();
            known.push((ai, map));
        }
    }

    type Choice = (Option<usize>, HashMap<usize, String>);
    let fits = |index: usize, chosen: &[Choice]| -> bool {
        let mut total = vec![(0.0_f64, 0.0_f64); values[index].len()];
        for (_, parts) in chosen {
            if let Some(p) = parts.get(&index) {
                for (t, (c, d)) in total.iter_mut().zip(ranges(p)) {
                    t.0 += c;
                    t.1 += d;
                }
            }
        }
        values[index].iter().zip(&total).all(|(&v, &(a, b))| a - 0.51 <= v && v <= b + 0.51)
    };

    fn solve(
        index: usize,
        lines: &[(String, String)],
        affixes: &[AffixDef],
        known: &[(usize, HashMap<usize, String>)],
        limit: usize,
        chosen: &mut Vec<Choice>,
        unknown: usize,
        fits: &dyn Fn(usize, &[Choice]) -> bool,
        out: &mut Vec<Vec<Choice>>,
    ) {
        if out.len() >= 200 {
            return;
        }
        if index == lines.len() {
            out.push(chosen.clone());
            return;
        }
        let covered = chosen.iter().any(|(_, parts)| parts.contains_key(&index));
        if covered && fits(index, chosen) {
            solve(index + 1, lines, affixes, known, limit, chosen, unknown, fits, out);
            return;
        }
        let free: Vec<&(usize, HashMap<usize, String>)> = known
            .iter()
            .filter(|(ai, parts)| {
                parts.contains_key(&index)
                    && parts.keys().copied().min().unwrap_or(0) >= index
                    && chosen.iter().all(|(cai, _)| cai.is_none_or(|c| affixes[c].1 != affixes[*ai].1))
                    && chosen.iter().filter(|(cai, _)| cai.is_some_and(|c| affixes[c].0 == affixes[*ai].0)).count() < limit
            })
            .collect();

        // size 1
        for k in &free {
            chosen.push((Some(k.0), k.1.clone()));
            if fits(index, chosen) {
                solve(index + 1, lines, affixes, known, limit, chosen, unknown, fits, out);
            }
            chosen.pop();
        }
        // size 2
        for i in 0..free.len() {
            for j in (i + 1)..free.len() {
                if affixes[free[i].0].1 == affixes[free[j].0].1 {
                    continue;
                }
                let p_count = chosen.iter().filter(|(c, _)| c.is_some_and(|id| affixes[id].0 == "Prefix")).count()
                    + usize::from(affixes[free[i].0].0 == "Prefix")
                    + usize::from(affixes[free[j].0].0 == "Prefix");
                let s_count = chosen.iter().filter(|(c, _)| c.is_some_and(|id| affixes[id].0 == "Suffix")).count()
                    + usize::from(affixes[free[i].0].0 == "Suffix")
                    + usize::from(affixes[free[j].0].0 == "Suffix");
                if p_count > limit || s_count > limit {
                    continue;
                }
                chosen.push((Some(free[i].0), free[i].1.clone()));
                chosen.push((Some(free[j].0), free[j].1.clone()));
                if fits(index, chosen) {
                    solve(index + 1, lines, affixes, known, limit, chosen, unknown, fits, out);
                }
                chosen.pop();
                chosen.pop();
            }
        }
        if unknown > 0 && !covered {
            chosen.push((None, HashMap::from([(index, lines[index].1.clone())])));
            solve(index + 1, lines, affixes, known, limit, chosen, unknown - 1, fits, out);
            chosen.pop();
        }
    }

    let mut solutions = vec![];
    for unknown in 0..=lines.len() {
        let mut chosen = vec![];
        solve(0, lines, affixes, &known, limit, &mut chosen, unknown, &fits, &mut solutions);
        if !solutions.is_empty() {
            break;
        }
    }
    let Some(solution) = solutions.first() else { return vec![] };
    let names_of = |s: &[Choice]| -> Vec<String> {
        let mut v: Vec<String> = s.iter().filter_map(|(ai, _)| ai.map(|i| format!("{} {} level {}", affixes[i].0, affixes[i].1, affixes[i].2))).collect();
        v.sort();
        v
    };
    let sol_names = names_of(solution);
    if let Some(other) = solutions.iter().find(|s| s.iter().all(|(ai, _)| ai.is_some_and(|i| affixes[i].4 != "other")) && names_of(s) != sol_names)
        && let Some(notes) = notes
    {
        let a_set: HashSet<String> = sol_names.into_iter().collect();
        let b_set: HashSet<String> = names_of(other).into_iter().collect();
        let mut only_a: Vec<&str> = a_set.difference(&b_set).map(String::as_str).collect();
        let mut only_b: Vec<&str> = b_set.difference(&a_set).map(String::as_str).collect();
        only_a.sort_unstable();
        only_b.sort_unstable();
        notes.push(format!(
            "UNCERTAIN: this text can be read in more than one way ({}, or {}). Copy the item with Ctrl+Alt+C, which lists every modifier apart.",
            only_a.join(", "),
            only_b.join(", ")
        ));
    }

    let mut rest = values;
    let mut found = vec![];
    for (number, (ai, parts)) in solution.iter().enumerate() {
        let mut texts = vec![];
        let mut indices: Vec<usize> = parts.keys().copied().collect();
        indices.sort_unstable();
        for index in &indices {
            let part = &parts[index];
            if ai.is_none() {
                texts.push(part.clone());
                continue;
            }
            let later: Vec<Vec<(f64, f64)>> = solution[number + 1..].iter().filter_map(|(_, p)| p.get(index).map(|s| ranges(s))).collect();
            let part_ranges = ranges(part);
            let mine: Vec<f64> = rest[*index]
                .iter()
                .zip(&part_ranges)
                .enumerate()
                .map(|(i, (&v, &(_, b)))| {
                    if later.is_empty() {
                        v
                    } else {
                        let min_later: f64 = later.iter().filter_map(|r| r.get(i).map(|x| x.0)).sum();
                        b.min(v - min_later)
                    }
                })
                .collect();
            for (r, &m) in rest[*index].iter_mut().zip(&mine) {
                *r -= m;
            }
            texts.push(fill(part, &mine));
        }
        let min_idx = indices.first().copied().unwrap_or(0);
        found.push((ai.map(|i| affixes[i].clone()), texts, lines[min_idx].0.clone()));
    }
    found
}

/// {"bases": {item base: class id}, "weights": {class id: {"side|template|level": weight}}}
pub fn condense(data: &Value) -> Value {
    let normal: HashSet<&str> =
        data["mgroups"]["seq"].as_array().into_iter().flatten().filter(|g| g["name_mgroup"] == "Base").filter_map(|g| g["id_mgroup"].as_str()).collect();
    let mods: HashMap<&str, (&str, &str)> = data["modifiers"]["seq"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["id_mgroup"].as_str().is_some_and(|g| normal.contains(g)) && matches!(m["affix"].as_str(), Some("prefix" | "suffix")))
        .filter_map(|m| Some((m["id_modifier"].as_str()?, (m["affix"].as_str()?, m["name_modifier"].as_str()?))))
        .collect();
    let mut weights = Map::new();
    for (base, ids) in data["basemods"].as_object().into_iter().flatten() {
        let mut by_base = Map::new();
        for id in ids.as_array().into_iter().flatten().filter_map(Value::as_str) {
            let Some(&(affix, name)) = mods.get(id) else { continue };
            for tier in data["tiers"][id][base].as_array().into_iter().flatten() {
                let ilvl = tier["ilvl"].as_str().unwrap_or("");
                let w: f64 = tier["weighting"].as_str().and_then(|s| s.parse().ok()).or_else(|| tier["weighting"].as_f64()).unwrap_or(0.0);
                by_base.insert(format!("{affix}|{}|{ilvl}", template(name)), json!(w));
            }
        }
        weights.insert(base.clone(), Value::Object(by_base));
    }
    let bases: Map<String, Value> =
        data["bitems"]["seq"].as_array().into_iter().flatten().filter_map(|b| Some((b["name_bitem"].as_str()?.to_owned(), b["id_base"].clone()))).collect();
    json!({"bases": bases, "weights": weights})
}

/// Fast deterministic PRNG (xorshift64*) for Monte Carlo crafting simulations.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(if seed == 0 { 0x9e37_79b9_7f4a_7c15 } else { seed })
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    pub fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / ((1u64 << 53) as f64)
    }

    pub fn choose_index(&mut self, len: usize) -> usize {
        (self.next_u64() as usize) % len
    }

    pub fn choose_weighted(&mut self, cum_weights: &[f64]) -> usize {
        let total = *cum_weights.last().unwrap_or(&0.0);
        let r = self.next_f64() * total;
        cum_weights.partition_point(|&w| w <= r).min(cum_weights.len() - 1)
    }
}

pub struct Bench {
    pub pool: Vec<Mod>,
    pub limit: usize,
    pub rng: Rng,
    top: HashMap<String, u32>,
}

impl Bench {
    pub fn new(pool: Vec<Mod>, limit: usize, seed: u64) -> Self {
        let mut top: HashMap<String, u32> = HashMap::new();
        for m in &pool {
            top.entry(m.group.clone()).and_modify(|l| *l = (*l).max(m.level)).or_insert(m.level);
        }
        Bench { pool, limit, rng: Rng::new(seed), top }
    }

    pub fn room(&self, mods: &[Mod], side: &str) -> usize {
        self.limit.saturating_sub(mods.iter().filter(|m| m.side == side).count())
    }

    pub fn choices(&self, mods: &[Mod], minimum: u32, only: Option<&str>) -> (Vec<usize>, Vec<f64>) {
        let prefixes = mods.iter().filter(|m| m.side == "Prefix").count();
        let no_prefix = prefixes >= self.limit || only == Some("Suffix");
        let no_suffix = mods.len() - prefixes >= self.limit || only == Some("Prefix");
        let taken: HashSet<&str> = mods.iter().map(|m| m.group.as_str()).collect();
        let (mut idxs, mut cum, mut sum) = (vec![], vec![], 0.0);
        for (i, m) in self.pool.iter().enumerate() {
            if (m.side == "Prefix" && no_prefix) || (m.side == "Suffix" && no_suffix) {
                continue;
            }
            if m.weight <= 0.0 || taken.contains(m.group.as_str()) {
                continue;
            }
            if m.level >= minimum || m.level == self.top[&m.group] {
                sum += m.weight;
                idxs.push(i);
                cum.push(sum);
            }
        }
        (idxs, cum)
    }

    pub fn add(&mut self, mods: &[Mod], minimum: u32, only: Option<&str>) -> Vec<Mod> {
        let (idxs, cum) = self.choices(mods, minimum, only);
        if idxs.is_empty() {
            return mods.to_vec();
        }
        let pick = idxs[self.rng.choose_weighted(&cum)];
        let mut out = mods.to_vec();
        out.push(self.pool[pick].clone());
        out
    }

    pub fn chaos(&mut self, mods: &[Mod], minimum: u32) -> Vec<Mod> {
        let loose: Vec<usize> = mods.iter().enumerate().filter(|(_, m)| !m.fractured).map(|(i, _)| i).collect();
        if loose.is_empty() {
            return mods.to_vec();
        }
        let gone = loose[self.rng.choose_index(loose.len())];
        let mut rest = mods.to_vec();
        rest.remove(gone);
        self.add(&rest, minimum, None)
    }

    pub fn fill(&mut self, mods: &[Mod], good: &dyn Fn(&[Mod]) -> bool) -> Vec<Mod> {
        let mut cur = mods.to_vec();
        while !good(&cur) {
            let more = self.add(&cur, 0, None);
            if more.len() == cur.len() {
                break;
            }
            cur = more;
        }
        cur
    }

    pub fn attempts(&mut self, mods: &[Mod], minimum: u32, good: impl Fn(&[Mod]) -> bool, most: usize, runs: usize) -> Vec<(Option<usize>, Vec<Mod>)> {
        let mut found = Vec::with_capacity(runs);
        for _ in 0..runs {
            let mut now = self.fill(mods, &good);
            let mut used = 0;
            while !good(&now) && used < most {
                now = self.chaos(&now, minimum);
                used += 1;
            }
            found.push((good(&now).then_some(used), now));
        }
        found
    }
}

pub fn odds(found: &[(Option<usize>, Vec<Mod>)], orbs: usize) -> (f64, f64) {
    let n = found.len().max(1) as f64;
    let done: Vec<usize> = found.iter().filter_map(|(u, _)| (*u).filter(|&u| u <= orbs)).collect();
    let chance = done.len() as f64 / n;
    let spent = (done.iter().sum::<usize>() + orbs * (found.len() - done.len())) as f64 / n;
    (chance, spent)
}

fn between(points: &[(f64, f64)], at: f64) -> f64 {
    for w in points.windows(2) {
        let ((a, low), (b, high)) = (w[0], w[1]);
        if at <= b {
            let share = if b > a { (at - a) / (b - a) } else { 0.0 };
            return low + (high - low) * share;
        }
    }
    points.last().map_or(0.0, |p| p.1)
}

#[derive(Debug, Clone)]
pub struct Shield {
    skills: usize,
    points: Vec<Vec<(f64, f64)>>,
}

impl Shield {
    pub fn new(skills: usize, points: Vec<Vec<(f64, f64)>>) -> Self {
        Shield { skills, points }
    }

    pub fn of(&self, row: &[f64]) -> f64 {
        let mut sum = 0.0;
        for (n, pts) in self.points.iter().enumerate() {
            if pts.len() > 1 {
                let at = row[self.skills + 4 + n].min(CAP).max(pts[0].0);
                sum += between(pts, at) - pts[0].1;
            }
        }
        sum
    }

    pub fn without(&self, row: &[f64]) -> Vec<f64> {
        let mut out = row.to_vec();
        out[self.skills] -= self.of(row);
        out
    }
}

#[derive(Debug, Clone)]
pub struct Judge {
    pub worn: Vec<f64>,
    pub start: Vec<f64>,
    pub skills: usize,
    pub ehp_weight: f64,
    pub need: Vec<f64>,
    pub shield: Option<Shield>,
}

impl Judge {
    pub fn new(worn: Vec<f64>, start: Vec<f64>, skills: usize, ehp_weight: f64, spare: f64, shield: Option<Shield>) -> Self {
        let lim = &worn[skills + 1..];
        let need =
            vec![lim[0].min(0.0) - spare, lim[1].min(0.0) - spare, lim[2].min(0.0) - spare, lim[3].min(CAP), lim[4].min(CAP), lim[5].min(CAP), lim[6], lim[7].min(0.0)];
        Judge { worn, start, skills, ehp_weight, need, shield }
    }

    pub fn total(&self, mods: &[Mod]) -> Vec<f64> {
        let mut acc = self.start.clone();
        for m in mods {
            for (a, &e) in acc.iter_mut().zip(&m.effect) {
                *a += e;
            }
        }
        acc
    }

    pub fn score(&self, total: &[f64]) -> f64 {
        let mut t = total.to_vec();
        if let Some(s) = &self.shield {
            t[self.skills] += s.of(&t);
        }
        let change: Vec<f64> = t[..=self.skills].iter().zip(&self.worn[..=self.skills]).map(|(&a, &w)| ((a - w).exp() - 1.0) * 100.0).collect();
        let dmg = change[..self.skills].iter().sum::<f64>() / self.skills.max(1) as f64;
        dmg + self.ehp_weight * change[self.skills]
    }

    pub fn missing(&self, total: &[f64]) -> Vec<String> {
        LIMITS.iter().zip(&total[self.skills + 1..]).zip(&self.need).filter(|&((_, &v), &n)| v < n - 0.5).map(|((name, &v), &n)| format!("{:.0} {name}", n - v)).collect()
    }
}

pub const CHAOS: [(&str, u32); 3] = [("Chaos Orb", 0), ("Greater Chaos Orb", 35), ("Perfect Chaos Orb", 50)];
pub const STEPS: [usize; 4] = [1, 3, 7, 15];
pub const RUNS: usize = 4000;
const RESISTED: [u32; 5] = [8, 16, 24, 32, 45];

pub fn spawn_weights(market: &mut crate::trade::Market, base: &str) -> Result<HashMap<String, f64>, String> {
    let data = market
        .cached("spawn weights", 24.0, 0.0, |_| {
            let resp =
                ureq::get(SITE).header("User-Agent", "exilekit").call().map_err(|e| crate::trade::Error::Site(format!("no spawn weights from craftofexile.com: {e}")))?;
            let text = resp.into_body().read_to_string().map_err(|e| crate::trade::Error::Site(e.to_string()))?;
            let start = text.find('{').ok_or_else(|| crate::trade::Error::Site("invalid craftofexile data".into()))?;
            let body = text[start..].trim_end().trim_end_matches(';');
            let raw: Value = serde_json::from_str(body).map_err(|e| crate::trade::Error::Site(e.to_string()))?;
            Ok(condense(&raw))
        })
        .map_err(|e| e.to_string())?;
    let Some(base_id) = data["bases"][base].as_str() else {
        return Err(format!("craftofexile.com has no spawn weights for {base}"));
    };
    let map = data["weights"][base_id].as_object().map(|m| m.iter().filter_map(|(k, v)| Some((k.clone(), v.as_f64()?))).collect()).unwrap_or_default();
    Ok(map)
}

pub fn value(
    engine: &mut dyn crate::pob_engine::Runner,
    xml: &[u8],
    market: &mut crate::trade::Market,
    text: &str,
    slot: &str,
    goal: f64,
    runes: &str,
    spare: f64,
    conditions: &str,
    budget: f64,
    bloodvial: Option<f64>,
    settings: &crate::config::Settings,
) -> Result<String, String> {
    let item = study(engine, xml, market, text, slot, runes, conditions, settings)?;
    let judge = Judge::new(item.worn.clone(), item.start.clone(), settings.skills.len(), settings.ehp_weight, spare, Some(item.shield.clone()));
    let mut bench = Bench::new(item.pool.clone(), item.limit, 1);
    let now = judge.total(&item.mods);
    let score = judge.score(&now);
    let (mut known, problem): (HashMap<String, f64>, String) = match market.ninja() {
        Ok(m) => (m.iter().map(|(k, &v)| (k.clone(), v)).collect(), String::new()),
        Err(e) => (HashMap::new(), format!("\nNo prices, so no plans: {e}")),
    };
    if let Some(bv) = bloodvial {
        known.insert("bloodvial".into(), bv);
    }
    let price = |name: &str| known.get(&name.to_lowercase()).copied();
    let cost = |v: Option<f64>| v.map_or_else(|| "price unknown".into(), |p| format!("~{p:.0} ex"));
    let gain = |eff: &[f64]| {
        let sum: Vec<f64> = now.iter().zip(eff).map(|(n, e)| n + e).collect();
        judge.score(&sum) - score
    };
    let miss = judge.missing(&now);
    let miss_s = if miss.is_empty() { String::new() } else { format!(" | MISSING: {}", miss.join(", ")) };
    let mut lines = vec![
        format!("{}, item level {}, against {} in {}", item.base, item.level, item.worn_name, item.slot),
        format!("As it is: score {score:+.1}{miss_s}"),
        String::new(),
        "Its modifiers (score lost without each):".into(),
    ];
    for m in &item.mods {
        let neg: Vec<f64> = m.effect.iter().map(|e| -e).collect();
        let loss = gain(&neg);
        let without_m: Vec<f64> = now.iter().zip(&m.effect).map(|(n, e)| n - e).collect();
        let worse: Vec<String> = judge.missing(&without_m).into_iter().filter(|b| !miss.contains(b)).collect();
        let verdict = if m.fractured {
            "fractured, stays"
        } else if loss <= -3.0 || !worse.is_empty() {
            "KEEP"
        } else {
            "can go"
        };
        let ws = if worse.is_empty() { String::new() } else { format!(" | without it missing: {}", worse.join(", ")) };
        lines.push(format!("  {verdict:<16} {} | {loss:+.1} | {}{ws}", m.side, m.lines.join(" / ")));
    }
    let pre_room = item.limit.saturating_sub(item.mods.iter().filter(|m| m.side == "Prefix").count());
    let suf_room = item.limit.saturating_sub(item.mods.iter().filter(|m| m.side == "Suffix").count());
    let rare = item.rarity == "RARE";
    if (pre_room > 0 || suf_room > 0) && rare {
        lines.push(format!(
            "Room for {pre_room} prefix, {suf_room} suffix: Exalted Orb ({}) adds without removing. Below, those are used first.",
            cost(price("Exalted Orb").or(Some(1.0)))
        ));
    }
    lines.push(String::new());
    lines.push("Best that can roll (score added; chance that an added modifier of that side is one at least half as good):".into());
    let taken: HashSet<&str> = item.mods.iter().filter(|m| m.fractured).map(|m| m.group.as_str()).collect();
    let mut best: HashMap<&str, &Mod> = HashMap::new();
    for m in &item.pool {
        if !taken.contains(m.group.as_str()) && best.get(m.group.as_str()).is_none_or(|b| gain(&m.effect) > gain(&b.effect)) {
            best.insert(m.group.as_str(), m);
        }
    }
    let mut best_list: Vec<&Mod> = best.into_values().collect();
    best_list.sort_by(|a, b| gain(&b.effect).total_cmp(&gain(&a.effect)));
    for m in best_list.into_iter().take(10) {
        let g = gain(&m.effect);
        if g >= 1.0 {
            let side_w: f64 = item.pool.iter().filter(|p| p.side == m.side && !taken.contains(p.group.as_str())).map(|p| p.weight).sum();
            let share: f64 = item.pool.iter().filter(|p| p.side == m.side && p.group == m.group && gain(&p.effect) >= g / 2.0).map(|p| p.weight).sum();
            lines.push(format!("  {g:+5.1} | {} | {:.1}% | {}", m.side, 100.0 * share / side_w.max(1e-9), m.lines.join(" / ")));
        }
    }
    lines.push(String::new());
    lines.push(format!("Goal: score {goal:+} or more over the worn item, nothing missing"));
    if score >= goal && miss.is_empty() {
        lines.push("The item already reaches the goal: wear it, or give a higher goal.".into());
        lines.extend(item.notes);
        return Ok(format!("{}{problem}", lines.join("\n")));
    }
    let plans = if !known.is_empty() {
        let mut tools = plan::Steps::new(
            &item.rarity,
            &item.class,
            item.level,
            item.mods.clone(),
            item.essences.clone(),
            item.upgrades.clone(),
            item.desecrated.clone(),
            item.bloodforged.clone(),
            judge.clone(),
            Bench::new(item.pool.clone(), item.limit, 1),
            known.clone(),
        );
        let found_plans = plan::search(&mut tools, goal, budget);
        let mut sure = vec![];
        for p in &found_plans {
            sure.push(confirm(engine, xml, &item, &judge, &p.wins, goal, runes, conditions, settings, 10)?);
        }
        plan::report(&found_plans, goal, budget, &sure)
    } else {
        vec![]
    };
    if !rare {
        lines.push(format!(
            "  It is {}: every plan first makes it Rare. A failed item is thrown away: start again on another base, so look at the cost per success and add the price of the bases.",
            item.rarity.to_lowercase()
        ));
        lines.push(String::new());
        lines.extend(plans);
        lines.extend(item.notes);
        lines.push("Chances use craftofexile.com spawn weights (community estimates, not official); treat them as rough.".into());
        lines.push(crate::measure::legend(conditions, "", 0.0, &settings.disabled_skills, settings.ehp_weight));
        return Ok(format!("{}{problem}", lines.join("\n")));
    }
    let mut wins = vec![];
    for &(name, minimum) in &CHAOS {
        let runs = bench.attempts(
            &item.mods,
            minimum,
            |ms| {
                let t = judge.total(ms);
                judge.score(&t) >= goal && judge.missing(&t).is_empty()
            },
            *STEPS.last().unwrap(),
            RUNS,
        );
        for (used, ms) in &runs {
            if used.is_some() && wins.len() < 30 {
                wins.push(ms.clone());
            }
        }
        if !runs.iter().any(|(u, _)| u.is_some()) {
            lines.push(format!("  {name} ({}): no success in {} simulated tries of {} orbs", cost(price(name)), runs.len(), STEPS[STEPS.len() - 1]));
            continue;
        }
        let each = price(name);
        let cells: Vec<String> = STEPS
            .iter()
            .map(|&orbs| {
                let (ch, used) = odds(&runs, orbs);
                let ex = each.map_or(String::new(), |e| format!(" ({:.0} ex)", used * e));
                format!("{orbs}: {:.1}%{ex}", ch * 100.0)
            })
            .collect();
        let (ch, used) = odds(&runs, *STEPS.last().unwrap());
        let per = match each {
            Some(e) if ch > 0.0 => format!(" | per success ~{:.0} ex", used * e / ch),
            _ => String::new(),
        };
        lines.push(format!("  {name} ({}) - chance with at most N orbs, average cost: {}{per}", cost(each), cells.join(" | ")));
    }
    lines.push(String::new());
    lines.extend(plans);
    let (ok, tried, err) = confirm(engine, xml, &item, &judge, &wins, goal, runes, conditions, settings, 10)?;
    if tried > 0 {
        let opt = if (ok as f64) < 0.8 * tried as f64 { " The odds above are too optimistic." } else { "" };
        lines.push(String::new());
        lines.push(format!("PoB check: {ok} of {tried} simulated successes reach the goal; the estimate is off by {err:.1} points on average.{opt}"));
    }
    lines.push(String::new());
    lines.extend(item.notes);
    lines.push("Chances use craftofexile.com spawn weights (community estimates, not official); treat them as rough.".into());
    lines.push("Weapons and armour are compared at 20% quality or more. Compare the cost per success with find_upgrades before starting.".into());
    lines.push(crate::measure::legend(conditions, "", 0.0, &settings.disabled_skills, settings.ehp_weight));
    Ok(format!("{}{problem}", lines.join("\n")))
}
