// SPDX-License-Identifier: AGPL-3.0-only
//! Is a Timeless jewel (Heroic Tragedy, Undying Hate) worth a socket of this tree?
use crate::{
    config::Settings,
    measure::{FIELDS, Numbers, combined, gains, legend, problems, tables},
    pob_engine::Runner,
};
use std::collections::{BTreeMap, HashMap};

pub fn jewel_name(group: &str) -> &str {
    match group {
        "kalguur" => "Heroic Tragedy (Kalguur)",
        "abyss" => "Undying Hate (Abyssals)",
        other => other,
    }
}

pub type TimelessOutcome = (f64, f64, f64, String, String, bool);
pub type TimelessDelta = (Vec<f64>, f64, f64, Vec<String>);

#[derive(Debug, Clone)]
pub struct SocketStudy {
    pub id: String,
    pub worn: String,
    pub notables: Vec<String>,
    pub small: usize,
    pub keystones: String,
    pub lost: Option<TimelessDelta>,
    pub seen: Option<TimelessDelta>,
    pub groups: BTreeMap<String, Vec<TimelessOutcome>>,
}

pub fn study(engine: &mut dyn Runner, xml: &[u8], conditions: &str, socket: Option<&str>, seen: Option<&str>, settings: &Settings) -> Result<Vec<SocketStudy>, String> {
    let mut extra = vec![];
    if let Some(s) = socket.filter(|s| !s.is_empty()) {
        extra.push(("socket", s));
    }
    if let Some(s) = seen.filter(|s| !s.is_empty()) {
        extra.push(("seen", s));
    }
    let found = &tables(engine, xml, "timeless.lua", &settings.skills, &settings.disabled_skills, conditions, "", &extra)?[0];
    let size = FIELDS.len();
    let old = combined(&found.iter().map(|l| l[0].clone()).collect::<Vec<_>>(), 1);
    let mut order: Vec<String> = vec![];
    let mut sockets: HashMap<String, SocketStudy> = HashMap::new();
    let mut first: HashMap<String, Numbers> = HashMap::new();
    for (number, line) in found[0].iter().enumerate().skip(1) {
        if line.is_empty() {
            continue;
        }
        if line[0] == "socket" && line.len() >= 6 {
            order.push(line[1].clone());
            sockets.insert(
                line[1].clone(),
                SocketStudy {
                    id: line[1].clone(),
                    worn: line[2].clone(),
                    notables: line[3].split('\x1f').filter(|s| !s.is_empty()).map(str::to_owned).collect(),
                    small: line[4].parse().unwrap_or(0),
                    keystones: line[5].clone(),
                    lost: None,
                    seen: None,
                    groups: BTreeMap::new(),
                },
            );
            continue;
        }
        if line.len() < size + 2 {
            continue;
        }
        let start = line.len() - size;
        let same: Vec<Vec<String>> = found.iter().filter_map(|l| l.get(number).cloned()).collect();
        let new = combined(&same, start);
        match line[0].as_str() {
            "first" => {
                first.insert(line[1].clone(), new);
            }
            "lost" | "seen" => {
                if let Some(at) = sockets.get_mut(&line[1]) {
                    let (dps, ehp, score) = gains(&new, &old, settings.ehp_weight);
                    let delta = (dps, ehp, score, problems(&new, &old));
                    if line[0] == "lost" {
                        at.lost = Some(delta);
                    } else {
                        at.seen = Some(delta);
                    }
                }
            }
            _ if line.len() >= 6 => {
                if let (Some(at), Some(base)) = (sockets.get_mut(&line[1]), first.get(&line[1])) {
                    let (dps, ehp, score) = gains(&new, base, settings.ehp_weight);
                    let mean_dps = if dps.is_empty() { 0.0 } else { dps.iter().sum::<f64>() / dps.len() as f64 };
                    at.groups.entry(line[2].clone()).or_default().push((score, mean_dps, ehp, line[3].clone(), line[5].clone(), line[4] == "1"));
                }
            }
            _ => {}
        }
    }
    Ok(order.into_iter().filter_map(|id| sockets.remove(&id)).collect())
}

pub fn report(sockets: &[SocketStudy], conditions: &str, settings: &Settings) -> String {
    let mut lines = vec![];
    for at in sockets {
        let note_str = if at.notables.is_empty() { String::new() } else { format!(": {}", at.notables.join(", ")) };
        lines.push(format!("Socket {}, now {}: {} notables taken in the Very Large radius{note_str}", at.id, at.worn, at.notables.len()));
        if !at.keystones.is_empty() {
            lines.push(format!("  CAREFUL: it also replaces the keystones {}", at.keystones));
        }
        let Some(ref lost_row) = at.lost else {
            lines.push("  a Timeless jewel would change nothing here".into());
            continue;
        };
        let many = at.notables.len();
        let lost = lost_row.2;
        lines.push(format!("  given up (the worn jewel and what these notables do now): score {lost:+.1}"));
        if let Some((ref dps, ehp, score, ref broken)) = at.seen {
            let dps_s = dps.iter().map(|d| format!("{d:+.1}%")).collect::<Vec<_>>().join(" / ");
            let brk = if broken.is_empty() { String::new() } else { format!(" | BREAKS: {}", broken.join(", ")) };
            lines.push(format!("  THIS JEWEL: score {score:+.1} | damage {dps_s}, EHP {ehp:+.1}%{brk}"));
            continue;
        }
        for (group, rows_ref) in &at.groups {
            let mut rows = rows_ref.clone();
            rows.sort_by(|a, b| b.0.total_cmp(&a.0));
            if rows.is_empty() {
                continue;
            }
            let mean = rows.iter().map(|r| r.0).sum::<f64>() / rows.len() as f64;
            let top: f64 = rows.iter().take(many).map(|r| r.0).sum::<f64>() + many.saturating_sub(rows.len()) as f64 * rows.last().unwrap().0;
            lines.push(format!(
                "  {}: an average jewel {:+.1} in all, the best one imaginable {:+.1} (each notable becomes one of {}; on average {mean:+.1})",
                jewel_name(group),
                lost + many as f64 * mean,
                lost + top,
                rows.len()
            ));
            for r in rows.iter().take(5).filter(|r| r.0 > 0.2) {
                let unr = if r.5 { " | not all of it counted by PoB" } else { "" };
                lines.push(format!("    {:+5.1} | damage {:+.1}%, EHP {:+.1}% | {} | {}{unr}", r.0, r.1, r.2, r.3, r.4));
            }
        }
    }
    lines.push("The seed that gives a certain passive is not published, so no jewel can be picked by its number. All outcomes are taken as equally likely, which is an assumption, and values are added up. Before keeping one, put it in the socket, read the changed notables in the game and give them as seen.".into());
    lines.push(legend(conditions, "", 0.0, &settings.disabled_skills, settings.ehp_weight));
    lines.join("\n")
}

pub fn value(engine: &mut dyn Runner, xml: &[u8], socket: Option<&str>, seen: Option<&str>, conditions: &str, settings: &Settings) -> Result<String, String> {
    if seen.is_some_and(|s| !s.is_empty()) && socket.is_none_or(str::is_empty) {
        return Err("give the socket the jewel is in, too".into());
    }
    let sockets = study(engine, xml, conditions, socket, seen, settings)?;
    Ok(report(&sockets, conditions, settings))
}
