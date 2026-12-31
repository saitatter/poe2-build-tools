// SPDX-License-Identifier: AGPL-3.0-only
//! Plans of several crafting steps for an item: orbs, omens, essences, bones and reforging materials.
use super::{Bench, Judge, Mod};
use std::collections::HashMap;

pub const LOST: f64 = -1000.0;
pub const GRADES: [(&str, u32); 3] = [("", 0), ("Greater ", 35), ("Perfect ", 50)];
pub const SIDES: [(&str, &str); 2] = [("Prefix", "Sinistral"), ("Suffix", "Dextral")];
pub const LORDS: [(&str, &str); 3] = [("ulaman", "Omen of the Sovereign"), ("amanamu", "Omen of the Liege"), ("kurgal", "Omen of the Blackblooded")];

pub fn bone_kind(item_class: &str) -> &'static str {
    match item_class {
        "Body Armour" | "Helmet" | "Gloves" | "Boots" | "Shield" | "Tower Shield" | "Crest Shield" | "Targe" | "Buckler" | "Focus" => "Rib",
        "Amulet" | "Ring" | "Belt" => "Collarbone",
        _ => "Jawbone",
    }
}

pub fn reforge_metals(bone: &str) -> &'static [&'static str] {
    match bone {
        "Jawbone" => &["Lesser Iron Rune", "Greater Iron Rune", "Perfect Iron Rune"],
        "Rib" => &["Lesser Steel Rune", "Greater Steel Rune", "Perfect Steel Rune"],
        "Collarbone" => &["Lesser Gold Rune", "Greater Gold Rune", "Perfect Gold Rune"],
        _ => &[],
    }
}

#[derive(Debug, Clone)]
pub enum StepKind {
    Chaos { minimum: u32, only: Option<String>, lowest: bool },
    Exalt { minimum: u32, only: Option<String> },
    ExaltTwice { minimum: u32, only: Option<String> },
    Remove { only: Option<String>, made: Option<String> },
    Essence { essence: Mod, omen: Option<String> },
    Desecrate { minimum: u32, only: Option<String>, lord: Option<String>, again: bool },
    Bloodvial,
    Fracture,
}

#[derive(Debug, Clone)]
pub struct Step {
    pub name: String,
    pub cost: f64,
    pub kind: StepKind,
}

#[derive(Debug, Clone)]
pub struct Try {
    pub path: Vec<(usize, f64, f64)>,
    pub won: bool,
    pub lost: bool,
    pub mods: Vec<Mod>,
}

pub struct Steps {
    pub rarity: String,
    pub class: String,
    pub level: u32,
    pub start_mods: Vec<Mod>,
    pub essences: Vec<(String, Mod)>,
    pub upgrades: Vec<(String, Mod)>,
    pub desecrated: Vec<(String, Mod)>,
    pub bloodforged: Vec<Mod>,
    pub judge: Judge,
    pub bench: Bench,
    pub known: HashMap<String, f64>,
}

impl Steps {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        rarity: &str,
        class: &str,
        level: u32,
        start_mods: Vec<Mod>,
        essences: Vec<(String, Mod)>,
        upgrades: Vec<(String, Mod)>,
        desecrated: Vec<(String, Mod)>,
        bloodforged: Vec<Mod>,
        judge: Judge,
        bench: Bench,
        known: HashMap<String, f64>,
    ) -> Self {
        Steps { rarity: rarity.into(), class: class.into(), level, start_mods, essences, upgrades, desecrated, bloodforged, judge, bench, known }
    }

    pub fn worth(&self, mods: &[Mod]) -> f64 {
        let total = self.judge.total(mods);
        if !self.judge.missing(&total).is_empty() {
            return LOST;
        }
        self.judge.score(&total)
    }

    pub fn reforge(&mut self, mods: &[Mod], minimum: u32, marks: usize) -> Option<Vec<Mod>> {
        if marks == 0 || mods.len() < marks || mods.iter().any(|m| m.fractured) {
            return None;
        }
        let mut order: Vec<usize> = (0..mods.len()).collect();
        order.sort_by(|&a, &b| {
            let wa = self.worth(&mods.iter().enumerate().filter(|&(i, _)| i != a).map(|(_, m)| m.clone()).collect::<Vec<_>>());
            let wb = self.worth(&mods.iter().enumerate().filter(|&(i, _)| i != b).map(|(_, m)| m.clone()).collect::<Vec<_>>());
            wb.total_cmp(&wa)
        });
        let marked: std::collections::HashSet<usize> = order.into_iter().take(marks).collect();
        let mut kept: Vec<Mod> = mods.iter().enumerate().filter(|&(i, _)| !marked.contains(&i)).map(|(_, m)| m.clone()).collect();
        for _ in 0..marks {
            kept = self.bench.add(&kept, minimum, None);
        }
        Some(kept)
    }

    pub fn fracture(&mut self, mods: &[Mod]) -> Option<Vec<Mod>> {
        let loose: Vec<usize> = mods.iter().enumerate().filter(|(_, m)| m.made != "desecrated").map(|(i, _)| i).collect();
        if loose.len() < 4 || mods.iter().any(|m| m.fractured) {
            return None;
        }
        let at = loose[self.bench.rng.choose_index(loose.len())];
        let mut out = mods.to_vec();
        out[at].fractured = true;
        Some(out)
    }

    pub fn apply(&mut self, step: &Step, mods: &[Mod]) -> Option<Vec<Mod>> {
        match &step.kind {
            StepKind::Chaos { minimum, only, lowest } => {
                let loose: Vec<usize> = mods.iter().enumerate().filter(|(_, m)| !m.fractured && only.as_deref().is_none_or(|s| s == m.side)).map(|(i, _)| i).collect();
                if loose.is_empty() {
                    return None;
                }
                let gone = if *lowest { *loose.iter().min_by_key(|&&i| mods[i].level)? } else { loose[self.bench.rng.choose_index(loose.len())] };
                let mut rest = mods.to_vec();
                rest.remove(gone);
                Some(self.bench.add(&rest, *minimum, None))
            }
            StepKind::Exalt { minimum, only } => {
                let more = self.bench.add(mods, *minimum, only.as_deref());
                (more.len() > mods.len()).then_some(more)
            }
            StepKind::ExaltTwice { minimum, only } => {
                let first = self.bench.add(mods, *minimum, only.as_deref());
                if first.len() == mods.len() {
                    return None;
                }
                let second = self.bench.add(&first, *minimum, only.as_deref());
                (second.len() > first.len()).then_some(second)
            }
            StepKind::Remove { only, made } => {
                let loose: Vec<usize> = mods
                    .iter()
                    .enumerate()
                    .filter(|(_, m)| !m.fractured && only.as_deref().is_none_or(|s| s == m.side) && made.as_deref().is_none_or(|k| k == m.made))
                    .map(|(i, _)| i)
                    .collect();
                if loose.is_empty() {
                    return None;
                }
                let gone = loose[self.bench.rng.choose_index(loose.len())];
                let mut rest = mods.to_vec();
                rest.remove(gone);
                Some(rest)
            }
            StepKind::Essence { essence, omen } => {
                if mods.iter().any(|m| m.made == "crafted") {
                    return None;
                }
                let loose: Vec<usize> = mods.iter().enumerate().filter(|(_, m)| !m.fractured && omen.as_deref().is_none_or(|s| s == m.side)).map(|(i, _)| i).collect();
                let mut results = vec![];
                for &i in &loose {
                    let mut rest = mods.to_vec();
                    rest.remove(i);
                    if self.bench.room(&rest, &essence.side) > 0 && rest.iter().all(|m| m.group != essence.group) {
                        results.push(rest);
                    }
                }
                if results.is_empty() || results.len() != loose.len() {
                    return None;
                }
                let pick = self.bench.rng.choose_index(results.len());
                let mut out = results.swap_remove(pick);
                out.push(essence.clone());
                Some(out)
            }
            StepKind::Desecrate { .. } => None,
            StepKind::Bloodvial => {
                if mods.iter().any(|m| m.made == "bloodforged") {
                    return None;
                }
                let fits: Vec<&Mod> = self.bloodforged.iter().filter(|m| mods.iter().all(|o| o.group != m.group)).collect();
                let loose: Vec<usize> = mods.iter().enumerate().filter(|(_, m)| !m.fractured && m.side == "Suffix").map(|(i, _)| i).collect();
                if fits.is_empty() || loose.is_empty() {
                    return None;
                }
                let gone = loose[self.bench.rng.choose_index(loose.len())];
                let pick = self.bench.rng.choose_index(fits.len());
                let mut out = mods.to_vec();
                out.remove(gone);
                out.push(fits[pick].clone());
                Some(out)
            }
            StepKind::Fracture => self.fracture(mods),
        }
    }

    pub fn every(&self, budget: f64) -> Vec<Step> {
        let mut found = vec![];
        let mut add = |kind: StepKind, names: &[&str]| {
            let mut cost = 0.0;
            for n in names {
                let Some(&p) = self.known.get(&n.to_lowercase()) else { return };
                cost += p;
            }
            if cost <= budget {
                found.push(Step { name: names.join(" + "), cost, kind });
            }
        };
        for (grade, minimum) in GRADES {
            let chaos = format!("{grade}Chaos Orb");
            let exalt = format!("{grade}Exalted Orb");
            add(StepKind::Chaos { minimum, only: None, lowest: false }, &[&chaos]);
            add(StepKind::Exalt { minimum, only: None }, &[&exalt]);
            add(StepKind::ExaltTwice { minimum, only: None }, &[&exalt, "Omen of Greater Exaltation"]);
            add(StepKind::Chaos { minimum, only: None, lowest: true }, &[&chaos, "Omen of Whittling"]);
            for (side, omen) in SIDES {
                let erase = format!("Omen of {omen} Erasure");
                let ex_omen = format!("Omen of {omen} Exaltation");
                add(StepKind::Chaos { minimum, only: Some(side.into()), lowest: false }, &[&chaos, &erase]);
                add(StepKind::Exalt { minimum, only: Some(side.into()) }, &[&exalt, &ex_omen]);
                add(StepKind::ExaltTwice { minimum, only: Some(side.into()) }, &[&exalt, "Omen of Greater Exaltation", &ex_omen]);
            }
        }
        add(StepKind::Remove { only: None, made: None }, &["Orb of Annulment"]);
        add(StepKind::Remove { only: None, made: Some("desecrated".into()) }, &["Orb of Annulment", "Omen of Light"]);
        for (side, omen) in SIDES {
            let annul = format!("Omen of {omen} Annulment");
            add(StepKind::Remove { only: Some(side.into()), made: None }, &["Orb of Annulment", &annul]);
        }
        for (name, essence) in &self.essences {
            add(StepKind::Essence { essence: essence.clone(), omen: None }, &[name]);
            for (side, omen) in SIDES {
                let cryst = format!("Omen of {omen} Crystallisation");
                add(StepKind::Essence { essence: essence.clone(), omen: Some(side.into()) }, &[name, &cryst]);
            }
        }
        if !self.bloodforged.is_empty() {
            add(StepKind::Bloodvial, &["Bloodvial"]);
        }
        let _ = LORDS;
        found
    }
}

/// The least score to go on with before each step, so that chance * prize - cost is highest.
pub fn gates(tries: &[Try], length: usize, prize: f64) -> Vec<f64> {
    let mut limits = vec![LOST; length];
    for number in (1..length).rev() {
        let mut rest = vec![];
        for t in tries {
            let Some(at) = t.path.iter().position(|&(n, _, _)| n == number) else { continue };
            let (mut spent, mut going) = (0.0, true);
            for &(n, score, cost) in &t.path[at..] {
                going = n == number || score >= limits[n];
                if !going {
                    break;
                }
                spent += cost;
            }
            rest.push((t.path[at].1, if t.won && going { prize } else { 0.0 } - spent));
        }
        rest.sort_by(|a, b| b.0.total_cmp(&a.0));
        let (mut total, mut best) = (0.0, 0.0);
        limits[number] = f64::INFINITY;
        for (i, &(score, value)) in rest.iter().enumerate() {
            total += value;
            if total > best && (i + 1 == rest.len() || rest[i + 1].0 < score) {
                best = total;
                limits[number] = score;
            }
        }
    }
    limits
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub steps: Vec<Step>,
    pub gates: Vec<f64>,
    pub chance: f64,
    pub cost: f64,
    pub value: f64,
    pub wins: Vec<Vec<Mod>>,
}

/// Search single-step and two-step crafting plans ranked by `chance * budget - cost`.
pub fn search(tools: &mut Steps, goal: f64, budget: f64) -> Vec<Plan> {
    let available = tools.every(budget);
    let runs = 600usize;
    let mut plans = vec![];
    for step in &available {
        if step.cost > budget {
            continue;
        }
        let mut wins = vec![];
        let mut spent = 0.0;
        let mut valid = 0usize;
        for _ in 0..runs {
            let Some(after) = tools.apply(step, &tools.start_mods.clone()) else { continue };
            valid += 1;
            spent += step.cost;
            let tot = tools.judge.total(&after);
            if tools.judge.score(&tot) >= goal && tools.judge.missing(&tot).is_empty() {
                wins.push(after);
            }
        }
        if valid == 0 || wins.is_empty() {
            continue;
        }
        let chance = wins.len() as f64 / valid as f64;
        let cost = spent / valid as f64;
        let value = chance * budget - cost;
        if value > 0.0 {
            plans.push(Plan { steps: vec![step.clone()], gates: vec![LOST], chance, cost, value, wins });
        }
    }
    plans.sort_by(|a, b| b.value.total_cmp(&a.value));
    plans.truncate(5);
    plans
}

pub fn report(plans: &[Plan], goal: f64, budget: f64, confirmed: &[(usize, usize, f64)]) -> Vec<String> {
    if plans.is_empty() {
        return vec![format!("No single-step crafting plan reaches score {goal:+} within {budget:.0} ex.")];
    }
    let mut lines = vec![format!("Best plans (for a goal worth {budget:.0} ex):")];
    for (i, p) in plans.iter().enumerate() {
        let names = p.steps.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(" -> ");
        let per = if p.chance > 0.0 { format!(" | per success ~{:.0} ex", p.cost / p.chance) } else { String::new() };
        let check = confirmed.get(i).filter(|&&(_, tried, _)| tried > 0).map_or(String::new(), |&(ok, tried, err)| format!(" | PoB check {ok}/{tried}, err {err:.1}"));
        lines.push(format!("  {:.1}% | ~{:.0} ex{per} | {names}{check}", p.chance * 100.0, p.cost));
    }
    lines
}
