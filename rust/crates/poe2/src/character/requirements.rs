// SPDX-License-Identifier: AGPL-3.0-only
//! Ways to meet the attribute requirements of an item (or of what is worn): attribute passives that can be switched, runes,
//! and a spare amulet for the moment of equipping.
use crate::{
    config::Settings,
    measure::{TempTextFile, combined, gains, problems, tables},
    pob_engine::Runner,
    trade::{Market, check_set, find_upgrades::build_level, listings::query_link},
};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub const NODE: i32 = 5;

pub fn full_name(attr: &str) -> &'static str {
    match attr {
        "Str" => "Strength",
        "Dex" => "Dexterity",
        "Int" => "Intelligence",
        _ => "",
    }
}

pub fn attr_rune(attr: &str) -> (&'static str, i32) {
    match attr {
        "Str" => ("Greater Robust Rune", 12),
        "Dex" => ("Greater Adept Rune", 12),
        _ => ("Greater Resolve Rune", 12),
    }
}

#[derive(Debug, Clone)]
pub struct RuneOption {
    pub slot: String,
    pub socket: i32,
    pub old: String,
    pub new: String,
    pub dps: Vec<f64>,
    pub ehp: f64,
    pub score: f64,
    pub broken: Vec<String>,
}

pub type SwitchDelta = (Vec<f64>, f64, f64);

#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub slot: Option<(String, String)>,
    pub have: BTreeMap<String, (i32, i32, i32)>,
    pub empty: BTreeMap<String, (i32, i32)>,
    pub nodes: Vec<(String, String, String)>,
    pub switch: HashMap<(String, String, i32), SwitchDelta>,
    pub runes: Vec<RuneOption>,
}

pub fn study(engine: &mut dyn Runner, xml: &[u8], item: Option<&str>, slot: &str, conditions: &str, settings: &Settings) -> Result<Facts, String> {
    let runes_csv = "Greater Robust Rune,Greater Adept Rune,Greater Resolve Rune";
    let found = if let Some(body) = item {
        let temp = TempTextFile::write(&[format!("{slot}\n{body}")]).map_err(|e| e.to_string())?;
        let slash = temp.slash();
        tables(engine, xml, "requirements.lua", &settings.skills, &settings.disabled_skills, conditions, "", &[("items", &slash), ("runes", runes_csv)])?
    } else {
        tables(engine, xml, "requirements.lua", &settings.skills, &settings.disabled_skills, conditions, "", &[("runes", runes_csv)])?
    };
    let per_skill = &found[0];
    let first = &per_skill[0];
    let mut facts = Facts::default();
    let base_lines: Vec<Vec<String>> = per_skill.iter().filter_map(|lines| lines.iter().find(|l| l.first().map(String::as_str) == Some("base")).cloned()).collect();
    let base = combined(&base_lines, 1);
    let parse_i = |s: &str| s.parse::<f64>().unwrap_or(0.0) as i32;
    for (n, line) in first.iter().enumerate() {
        let same: Vec<Vec<String>> = per_skill.iter().filter_map(|lines| lines.get(n).cloned()).collect();
        match line.first().map(String::as_str) {
            Some("slot") if line.len() >= 3 && facts.slot.is_none() => {
                facts.slot = Some((line[1].clone(), line[2].clone()));
            }
            Some("have") if line.len() >= 5 => {
                facts.have.insert(line[1].clone(), (parse_i(&line[2]), parse_i(&line[3]), parse_i(&line[4])));
            }
            Some("empty") if line.len() >= 4 => {
                facts.empty.insert(line[1].clone(), (parse_i(&line[2]), parse_i(&line[3])));
            }
            Some("node") if line.len() >= 4 => {
                facts.nodes.push((line[1].clone(), line[2].clone(), line[3].clone()));
            }
            Some("switch") if line.len() >= 4 => {
                let new = combined(&same, 4);
                let count = line[3].parse::<i32>().unwrap_or(0);
                facts.switch.insert((line[1].clone(), line[2].clone(), count), gains(&new, &base, settings.ehp_weight));
            }
            Some("rune") if line.len() >= 5 => {
                let new = combined(&same, 5);
                let (dps, ehp, score) = gains(&new, &base, settings.ehp_weight);
                let broken = problems(&new, &base).into_iter().filter(|p| !p.contains("attribute")).collect();
                facts.runes.push(RuneOption {
                    slot: line[1].clone(),
                    socket: line[2].parse().unwrap_or(0),
                    old: line[3].clone(),
                    new: line[4].clone(),
                    dps,
                    ehp,
                    score,
                    broken,
                });
            }
            _ => {}
        }
    }
    Ok(facts)
}

pub fn choices<'a>(facts: &'a Facts, attribute: &str, known: &HashMap<String, f64>) -> Vec<&'a RuneOption> {
    let target = attr_rune(attribute).0;
    let mut opts: Vec<&RuneOption> = facts.runes.iter().filter(|r| r.new == target).collect();
    opts.sort_by(|a, b| {
        let loss = |r: &RuneOption| known.get(&r.old.to_lowercase()).copied().unwrap_or(0.0) / 20.0 - r.score;
        (!a.broken.is_empty()).cmp(&!b.broken.is_empty()).then_with(|| loss(a).total_cmp(&loss(b)))
    });
    opts
}

pub type FixWay = (usize, Vec<RuneOption>, Vec<(String, i32)>);

pub fn solve(facts: &Facts, attribute: &str, most_runes: usize, known: &HashMap<String, f64>) -> Vec<FixWay> {
    let Some(&(amount, needed, _)) = facts.have.get(attribute) else { return vec![] };
    let missing = needed - amount;
    if missing <= 0 {
        return vec![];
    }
    let size = attr_rune(attribute).1;
    let sockets = choices(facts, attribute, known);
    let mut spare: Vec<(i32, String)> = facts
        .have
        .iter()
        .filter(|(a, _)| a.as_str() != attribute)
        .map(|(a, &(have, need, _))| {
            let held = facts.nodes.iter().filter(|n| n.1 == *a).count() as i32;
            (held.min((have - need).max(0) / NODE), a.clone())
        })
        .collect();
    spare.sort_by(|a, b| b.cmp(a));
    let mut ways = vec![];
    for count in 0..=most_runes.min(sockets.len()) {
        let rem = missing - count as i32 * size;
        let mut nodes = if rem <= 0 { 0 } else { (rem + NODE - 1) / NODE };
        let mut given = vec![];
        for &(most, ref source) in &spare {
            let take = most.min(nodes);
            nodes -= take;
            if take > 0 {
                given.push((source.clone(), take));
            }
        }
        if nodes == 0 {
            let done_given = given.is_empty();
            ways.push((count, sockets[..count].iter().map(|&r| r.clone()).collect(), given));
            if done_given {
                break;
            }
        }
    }
    ways
}

pub fn at_equip(facts: &Facts, attribute: &str, gained: i32) -> (i32, i32) {
    let Some(&(a, b)) = facts.empty.get(attribute) else { return (0, 0) };
    let own = facts.have.get(attribute).map_or(0, |h| h.2);
    ((own - a - gained).max(0), (own - b - gained).max(0))
}

pub fn amulet_link(market: &Market, attribute: &str, least: i32, level: u32) -> String {
    let query = json!({
        "status": {"option": "securable"},
        "stats": [{"type": "and", "filters": [{"id": format!("pseudo.pseudo_total_{}", full_name(attribute).to_lowercase()), "value": {"min": least}}]}],
        "filters": {
            "type_filters": {"filters": {"category": {"option": "accessory.amulet"}}},
            "req_filters": {"filters": {"lvl": {"max": level}}},
        }
    });
    query_link(market, &query)
}

pub fn report(facts: &Facts, known: &HashMap<String, f64>, market: &Market, level: u32) -> String {
    let mut lines = vec![match &facts.slot {
        Some((slot, name)) => format!("{name} in {slot}"),
        None => "Worn items".into(),
    }];
    for (a, &(have, need, _)) in &facts.have {
        let status = if need > have { format!("  MISSING {}", need - have) } else { format!("  ({} spare)", have - need) };
        lines.push(format!("  {:<12} {have} of {need}{status}", full_name(a)));
    }
    for (attribute, &(have, need, _)) in &facts.have {
        let mut gained = 0;
        if need > have {
            let ways = solve(facts, attribute, 2, known);
            lines.push(format!("Ways to get {} {}:", need - have, full_name(attribute)));
            if ways.is_empty() {
                lines.push(format!("  none with two runes and spare passives: a ring, amulet or armour with {} is needed", full_name(attribute)));
            }
            for (_, runes, given) in &ways {
                let mut parts = vec![];
                let (mut dps, mut ehp) = (0.0, 0.0);
                for r in runes {
                    let price = known.get(&r.new.to_lowercase()).map_or(String::new(), |p| format!(" (~{p:.3} ex)"));
                    let brk = if r.broken.is_empty() { String::new() } else { format!(" BREAKS: {}", r.broken.join(", ")) };
                    parts.push(format!("{} in {} socket {}, in place of {}{price}{brk}", r.new, r.slot, r.socket, r.old));
                    if !r.dps.is_empty() {
                        dps += r.dps.iter().sum::<f64>() / r.dps.len() as f64;
                    }
                    ehp += r.ehp;
                }
                for (source, nodes) in given {
                    let near: BTreeSet<&str> = facts.nodes.iter().filter(|n| n.1 == *source).map(|n| n.2.as_str()).collect();
                    let near_str = near.into_iter().collect::<Vec<_>>().join(", ");
                    parts.push(format!("switch {nodes} {} passives to {} (yours are near {near_str})", full_name(source), full_name(attribute)));
                    if let Some((cdps, cehp, _)) = facts.switch.get(&(source.clone(), attribute.clone(), *nodes)) {
                        if !cdps.is_empty() {
                            dps += cdps.iter().sum::<f64>() / cdps.len() as f64;
                        }
                        ehp += cehp;
                    }
                }
                lines.push(format!("  - {} | damage {dps:+.1}%, EHP {ehp:+.1}%", parts.join(" AND ")));
            }
            if ways.last().is_some_and(|w| w.0 > 0) {
                let sock_str: Vec<String> = choices(facts, attribute, known)
                    .into_iter()
                    .map(|r| {
                        let cost = known.get(&r.old.to_lowercase()).map_or(String::new(), |p| format!(", ~{p:.3} ex"));
                        let mean = if r.dps.is_empty() { 0.0 } else { r.dps.iter().sum::<f64>() / r.dps.len() as f64 };
                        let brk = if r.broken.is_empty() { String::new() } else { format!(", breaks {}", r.broken.join(", ")) };
                        format!("{} {} ({}{cost}) damage {mean:+.1}%, EHP {:+.1}%{brk}", r.slot, r.socket, r.old, r.ehp)
                    })
                    .collect();
                lines.push(format!("  Sockets for the rune: {}", sock_str.join("; ")));
                lines.push("  PoB may count nothing for the old rune: read what it does first.".into());
            }
            gained = need - have;
        }
        let (now, bare) = at_equip(facts, attribute, gained);
        if now > 0 {
            lines.push(format!(
                "While equipping it, {now} {} are still short if its own attributes do not count at that moment (reported by players, not confirmed by GGG).",
                full_name(attribute)
            ));
            lines.push(format!(
                "  Put on an amulet with {bare} {}, equip the item, then put your own amulet back: {}",
                full_name(attribute),
                amulet_link(market, attribute, bare, level)
            ));
        }
    }
    if facts.have.values().filter(|&&(h, n, _)| n > h).count() > 1 {
        lines.push("Several attributes are short: the same spare passives and sockets cannot be used twice.".into());
    }
    lines.push("A replaced rune is destroyed. Attribute passives are switched for gold without refunding what is behind them. The effect of several changes is added up, not measured together.".into());
    lines.join("\n")
}

pub fn value(engine: &mut dyn Runner, xml: &[u8], market: &mut Market, item: Option<&str>, slot: &str, conditions: &str, settings: &Settings) -> Result<String, String> {
    let mut use_slot = slot.to_owned();
    let body = match item.filter(|s| !s.is_empty()) {
        Some(text) => {
            let (_, named, b, _) = check_set::parse(text, &market.site.data)?;
            if use_slot.is_empty() {
                use_slot = named;
            }
            Some(b)
        }
        None => None,
    };
    let facts = study(engine, xml, body.as_deref(), &use_slot, conditions, settings)?;
    let known: HashMap<String, f64> = market.ninja().ok().map(|m| m.iter().map(|(k, &v)| (k.clone(), v)).collect()).unwrap_or_default();
    Ok(report(&facts, &known, market, build_level(xml)))
}
