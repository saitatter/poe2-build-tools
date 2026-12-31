// SPDX-License-Identifier: AGPL-3.0-only
//! Notables that can be instilled on the worn amulet, priced by their Distilled / Liquid Emotions.
use crate::{
    config::Settings,
    measure::{after_hit, average, breakeven, change, lasting, legend, percent, states, tables, unless_hit},
    pob_engine::Runner,
    trade::Market,
};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const EMOTIONS: [(&str, &str); 13] = [
    ("Ire", "Diluted Liquid Ire"),
    ("Guilt", "Diluted Liquid Guilt"),
    ("Greed", "Diluted Liquid Greed"),
    ("Paranoia", "Liquid Paranoia"),
    ("Envy", "Liquid Envy"),
    ("Disgust", "Liquid Disgust"),
    ("Despair", "Liquid Despair"),
    ("Fear", "Concentrated Liquid Fear"),
    ("Suffering", "Concentrated Liquid Suffering"),
    ("Isolation", "Concentrated Liquid Isolation"),
    ("Melancholy", "Potent Liquid Melancholy"),
    ("Ferocity", "Potent Liquid Ferocity"),
    ("Contempt", "Potent Liquid Contempt"),
];

pub fn emotion_item(short: &str) -> &str {
    EMOTIONS.iter().find(|(k, _)| *k == short).map_or(short, |(_, v)| *v)
}

/// Exalted for the emotions of a recipe, or None if one has no price.
pub fn cost(recipe: &[String], known: &HashMap<String, f64>) -> Option<f64> {
    let mut sum = 0.0;
    for name in recipe {
        let item = emotion_item(name).to_lowercase();
        sum += *known.get(&item)?;
    }
    Some(sum)
}

#[derive(Debug, Clone)]
pub struct InstillRow {
    pub name: String,
    pub damage: Vec<f64>,
    pub ehp: f64,
    pub calm: f64,
    pub short: i32,
    pub recipe: Vec<String>,
    pub effect: String,
}

#[allow(clippy::too_many_arguments)]
pub fn rank(
    engine: &mut dyn Runner,
    xml: &[u8],
    conditions: &str,
    sometimes: &str,
    known: Option<&HashMap<String, f64>>,
    most: Option<f64>,
    settings: &Settings,
) -> Result<(String, Vec<InstillRow>), String> {
    let steps = states(conditions, sometimes);
    let mut parts: Vec<Vec<BTreeMap<String, Vec<String>>>> = vec![];
    let mut bases: Vec<Vec<f64>> = vec![];
    let mut only: Option<String> = None;
    let mut worn = String::new();
    let mut first_short = 0i32;
    let mut pool = 1.0f64;
    let mut names: Vec<String> = vec![];
    let mut limit_strings: Vec<(String, String)> = vec![];
    if let (Some(k), Some(m)) = (known, most) {
        limit_strings.push(("most".into(), m.to_string()));
        let prices = EMOTIONS.iter().filter_map(|&(short, item)| k.get(&item.to_lowercase()).map(|p| format!("{short}={p}"))).collect::<Vec<_>>().join(",");
        limit_strings.push(("prices".into(), prices));
    }
    for state in steps.iter().rev() {
        let mut state_parts = vec![];
        let mut state_bases = vec![];
        for skill in &settings.skills {
            let mut extra: Vec<(&str, &str)> = limit_strings.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            if let Some(ref o) = only {
                extra.push(("only", o.as_str()));
            }
            let single = vec![skill.clone()];
            let lines = &tables(engine, xml, "instills.lua", &single, &settings.disabled_skills, state, "", &extra)?[0][0];
            if lines.len() < 2 {
                return Err("instills.lua returned no baseline".into());
            }
            worn = lines[0].get(1).cloned().unwrap_or_default();
            let base = &lines[1];
            let base_dps: f64 = base.get(1).and_then(|s| s.parse().ok()).unwrap_or(0.0);
            let map: BTreeMap<String, Vec<String>> =
                lines.iter().filter(|l| l.first().map(String::as_str) == Some("node") && l.len() >= 8).map(|l| (l[1].clone(), l.clone())).collect();
            if only.is_none() {
                pool = base.get(2).and_then(|s| s.parse().ok()).unwrap_or(1.0);
                first_short = base.get(3).and_then(|s| s.parse().ok()).unwrap_or(0);
                names = map
                    .iter()
                    .filter(|(name, line)| {
                        let ehp_v: f64 = line[3].parse().unwrap_or(pool);
                        let dps_v: f64 = line[2].parse().unwrap_or(base_dps);
                        *name == &worn || (ehp_v / pool - 1.0).abs() > 0.001 || (base_dps != 0.0 && (dps_v / base_dps - 1.0).abs() > 0.001)
                    })
                    .map(|(n, _)| n.clone())
                    .collect();
                only = Some(if names.is_empty() { "none".into() } else { names.join("|") });
            }
            state_parts.push(map);
            state_bases.push(base_dps);
        }
        parts.insert(0, state_parts);
        bases.insert(0, state_bases);
    }
    let mut hit_extra: Vec<(&str, &str)> = limit_strings.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    if let Some(ref o) = only {
        hit_extra.push(("only", o.as_str()));
    }
    let after = after_hit(engine, xml, "instills.lua", &settings.skills, &settings.disabled_skills, conditions, &hit_extra)?;
    let hit_pool: f64 = after.get(1).and_then(|l| l.get(2)).and_then(|s| s.parse().ok()).unwrap_or(1.0);
    let hit: HashMap<String, f64> =
        after.iter().filter(|l| l.first().map(String::as_str) == Some("node") && l.len() >= 4).filter_map(|l| Some((l[1].clone(), l[3].parse().ok()?))).collect();
    let mut rows = vec![];
    for name in &names {
        let Some(line) = parts[0][0].get(name) else { continue };
        let now_dps: Vec<Vec<f64>> = parts.iter().map(|st| st.iter().map(|s| s.get(name).and_then(|l| l[2].parse().ok()).unwrap_or(0.0)).collect()).collect();
        let dmg = change(&now_dps, &bases);
        let calm_ehp = (line[3].parse::<f64>().unwrap_or(pool) / pool - 1.0) * 100.0;
        let hit_ehp = hit.get(name).map_or(calm_ehp, |&h| (h / hit_pool - 1.0) * 100.0);
        let (ehp, calm) = lasting(calm_ehp, hit_ehp);
        rows.push(InstillRow {
            name: name.clone(),
            damage: dmg,
            ehp,
            calm,
            short: line[4].parse::<i32>().unwrap_or(0) - first_short,
            recipe: line[6].split('+').map(str::to_owned).collect(),
            effect: line[7].clone(),
        });
    }
    Ok((worn, rows))
}

#[allow(clippy::too_many_arguments)]
pub fn report(
    worn: &str,
    rows: &[InstillRow],
    known: &HashMap<String, f64>,
    conditions: &str,
    sometimes: &str,
    uptime: f64,
    max_price: Option<f64>,
    settings: &Settings,
) -> String {
    let score = |r: &InstillRow| average(&r.damage, uptime) + settings.ehp_weight * r.ehp;
    let now = rows.iter().find(|r| r.name == worn);
    let old: Vec<f64> = now.map_or_else(|| vec![0.0; if sometimes.is_empty() { 1 } else { 2 }], |n| n.damage.clone());
    let show = |r: &InstillRow, is_now: bool| {
        let price = cost(&r.recipe, known).map_or_else(|| "price unknown".into(), |p| format!("~{p:.0} ex"));
        let rec = r.recipe.iter().map(|e| emotion_item(e)).collect::<Vec<_>>().join(", ");
        let mut text =
            format!("  {:5.1} | damage {}, EHP {:+.1}% | {price} | {} | {rec} | {}{}", score(r), percent(&r.damage), r.ehp, r.name, r.effect, unless_hit(r.ehp, r.calm));
        if !is_now && !sometimes.is_empty() {
            text.push_str(&format!(" | more damage than the worn one: {}", breakeven(&r.damage, &old)));
        }
        if r.short > 0 {
            text.push_str(&format!("; {} attribute points short", r.short));
        }
        text
    };
    let mut lines =
        vec![format!("Worn: {}", if worn.is_empty() { "nothing instilled" } else { worn }), "Numbers are against the same amulet with nothing instilled.".into()];
    if let Some(n) = now {
        lines.push(show(n, true));
    }
    let mut others: Vec<&InstillRow> = rows.iter().filter(|r| r.name != worn && score(r) > 0.3).collect();
    others.sort_by(|a, b| score(b).total_cmp(&score(a)).then_with(|| a.name.cmp(&b.name)));
    let mut shown = HashSet::new();
    let mut limits: Vec<f64> = settings.budgets.iter().copied().filter(|&l| max_price.is_none_or(|m| l < m)).collect();
    limits.push(max_price.unwrap_or(f64::INFINITY));
    let last_limit = *limits.last().unwrap();
    for limit in limits {
        let fits: Vec<&InstillRow> = others
            .iter()
            .copied()
            .filter(|r| {
                let p = cost(&r.recipe, known);
                p.unwrap_or(0.0) <= limit && !shown.contains(&r.name) && (p.is_some() || limit == last_limit)
            })
            .take(6)
            .collect();
        lines.push(if limit.is_finite() { format!("Best up to {limit:.0} ex:") } else { "Best at any price:".into() });
        if fits.is_empty() {
            lines.push("  nothing better than the ones above".into());
        } else {
            for r in fits {
                shown.insert(r.name.clone());
                lines.push(show(r, false));
            }
        }
    }
    lines.push("Emotions go in the order shown. They are used up, and the notable now on the amulet is replaced.".into());
    lines.push("Notables PoB cannot calculate are not listed.".into());
    lines.push(legend(conditions, sometimes, uptime, &settings.disabled_skills, settings.ehp_weight));
    lines.join("\n")
}

#[allow(clippy::too_many_arguments)]
pub fn value(
    engine: &mut dyn Runner,
    xml: &[u8],
    market: &mut Market,
    conditions: &str,
    sometimes: &str,
    uptime: f64,
    max_price: Option<f64>,
    settings: &Settings,
) -> Result<String, String> {
    let (known, problem): (HashMap<String, f64>, String) = match market.ninja() {
        Ok(m) => (m.iter().map(|(k, &v)| (k.clone(), v)).collect(), String::new()),
        Err(e) => (HashMap::new(), format!("\nNo prices: {e}")),
    };
    let (worn, rows) = rank(engine, xml, conditions, sometimes, Some(&known), max_price, settings)?;
    Ok(format!("{}{problem}", report(&worn, &rows, &known, conditions, sometimes, uptime, max_price, settings)))
}
