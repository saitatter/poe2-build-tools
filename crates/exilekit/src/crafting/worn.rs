// SPDX-License-Identifier: AGPL-3.0-only
//! What one bone or one trip to the Reforging Bench would do to every Rare item worn now: the chance that it gets better or worse.
use super::{
    Bench, Judge, Mod, Studied,
    plan::{GRADES, LORDS, LOST, SIDES, Step, StepKind, Steps, bone_kind, reforge_metals},
    study,
};
use crate::{config::Settings, measure::TempTextFile, pob_engine::Runner, trade::Market};
use std::collections::HashMap;

pub const RUNS: usize = 1500;
pub const BETTER: f64 = 1.5;
pub const WORSE: f64 = -0.5;
pub const POINT: f64 = 60.0;
pub const MARKS: usize = 3;

#[derive(Debug, Clone)]
pub struct WornRow {
    pub slot: String,
    pub way: String,
    pub takes: String,
    pub price: Option<f64>,
    pub better: f64,
    pub worse: f64,
    pub mean: f64,
    pub marked: Vec<String>,
    pub blind: Vec<String>,
}

/// `{slot: item text}` of the worn Rare items.
pub fn texts(engine: &mut dyn Runner, xml: &[u8]) -> Result<Vec<(String, String)>, String> {
    parted(engine, xml, &std::collections::BTreeMap::new())
}

/// The same for items that are not worn, by their number from 1.
pub fn plain_texts(engine: &mut dyn Runner, xml: &[u8], items: &[String]) -> Result<HashMap<usize, String>, String> {
    let file = TempTextFile::write(items).map_err(|e| e.to_string())?;
    let found = parted(engine, xml, &[("items".to_owned(), file.slash())].into())?;
    Ok(found.into_iter().filter_map(|(number, text)| Some((number.parse().ok()?, text))).collect())
}

fn parted(engine: &mut dyn Runner, xml: &[u8], args: &std::collections::BTreeMap<String, String>) -> Result<Vec<(String, String)>, String> {
    let out = engine.run("worn.lua", xml, args)?;
    let mut found = vec![];
    for chunk in out.split("=====").skip(1) {
        if let Some((slot, body)) = chunk.split_once('\n') {
            found.push((slot.trim().to_owned(), body.trim_end().to_owned()));
        }
    }
    Ok(found)
}

pub fn outcome(tools: &mut Steps, mut act: impl FnMut(&mut Steps, &[Mod]) -> Option<Vec<Mod>>, runs: usize) -> Option<(f64, f64, f64)> {
    let start = tools.start_mods.clone();
    let now = tools.worth(&start);
    let mut changes: Vec<Option<f64>> = Vec::with_capacity(runs);
    for _ in 0..runs {
        let after = act(tools, &start)?;
        let score = tools.worth(&after);
        changes.push((score != LOST).then_some(score - now));
    }
    let kept: Vec<f64> = changes.into_iter().flatten().collect();
    let better = kept.iter().filter(|&&c| c >= BETTER).count() as f64 / runs as f64;
    let worse = 1.0 - kept.iter().filter(|&&c| c >= WORSE).count() as f64 / runs as f64;
    let mean = if kept.is_empty() { LOST } else { kept.iter().sum::<f64>() / kept.len() as f64 };
    Some((better, worse, mean))
}

pub fn judge(slot: &str, tools: &mut Steps, known: &HashMap<String, f64>) -> Vec<WornRow> {
    let start = tools.start_mods.clone();
    let now = tools.worth(&start);
    let kind = bone_kind(&tools.class);
    let lords: Vec<Option<(&str, &str)>> =
        if matches!(kind, "Jawbone" | "Collarbone") { std::iter::once(None).chain(LORDS.iter().copied().map(Some)).collect() } else { vec![None] };
    let sides: Vec<Option<(&str, &str)>> = std::iter::once(None).chain(SIDES.iter().copied().map(Some)).collect();
    let mut best_desecrate: Option<(f64, Vec<String>, Step, Option<f64>)> = None;
    for side in &sides {
        for lord in &lords {
            let mut names = vec![format!("Preserved {kind}")];
            if let Some((_, omen)) = side {
                names.push(format!("Omen of {omen} Necromancy"));
            }
            if let Some((_, lord_omen)) = lord {
                names.push((*lord_omen).to_owned());
            }
            let step = Step {
                name: names.join(" + "),
                cost: 0.0,
                kind: StepKind::Desecrate { minimum: 0, only: side.map(|(s, _)| s.to_owned()), lord: lord.map(|(l, _)| l.to_owned()), again: false },
            };
            let Some(res) = outcome(tools, |t, m| t.apply(&step, m), RUNS / 5) else { continue };
            let prices: Option<f64> = names.iter().map(|n| known.get(&n.to_lowercase()).copied()).sum();
            let val = res.2 - res.1 - prices.unwrap_or(0.0) / POINT;
            if best_desecrate.as_ref().is_none_or(|b| val > b.0) {
                best_desecrate = Some((val, names, step, prices));
            }
        }
    }
    let mut order = start.clone();
    order.sort_by(|a, b| {
        let without = |target: &Mod| start.iter().filter(|o| o.id != target.id).cloned().collect::<Vec<_>>();
        tools.worth(&without(b)).total_cmp(&tools.worth(&without(a)))
    });
    type ReforgePick = (f64, Vec<String>, u32, usize, Vec<Mod>, Option<f64>);
    let mut best_reforge: Option<ReforgePick> = None;
    for (&(_, minimum), &metal) in GRADES.iter().zip(reforge_metals(kind)) {
        if minimum > 0 || tools.level <= 64 {
            for marks in 1..=MARKS {
                let Some(res) = outcome(tools, |t, m| t.reforge(m, minimum, marks), RUNS / 5) else { continue };
                let names = vec![metal.to_owned(); marks];
                let prices = known.get(&metal.to_lowercase()).map(|p| p * marks as f64);
                let val = res.2 - res.1 - prices.unwrap_or(0.0) / POINT;
                if best_reforge.as_ref().is_none_or(|b| val > b.0) {
                    let marked = order.iter().take(marks).cloned().collect();
                    best_reforge = Some((val, names, minimum, marks, marked, prices));
                }
            }
        }
    }
    let mut rows = vec![];
    if let Some((_, names, step, price)) = best_desecrate
        && let Some((better, worse, mean)) = outcome(tools, |t, m| t.apply(&step, m), RUNS)
    {
        rows.push(WornRow { slot: slot.into(), way: "desecrate".into(), takes: names.join(" + "), price, better, worse, mean, marked: vec![], blind: vec![] });
    }
    if let Some((_, names, minimum, marks, marked, price)) = best_reforge
        && let Some((better, worse, mean)) = outcome(tools, |t, m| t.reforge(m, minimum, marks), RUNS)
    {
        let blind: Vec<String> = marked
            .iter()
            .filter(|m| {
                let without: Vec<Mod> = start.iter().filter(|o| o.id != m.id).cloned().collect();
                (tools.worth(&without) - now).abs() < 0.05
            })
            .map(|m| m.lines.join(" / "))
            .collect();
        let takes = format!("{} x {}", names.len(), names[0]);
        rows.push(WornRow {
            slot: slot.into(),
            way: "reforge".into(),
            takes,
            price,
            better,
            worse,
            mean,
            marked: marked.iter().map(|m| m.lines.join(" / ")).collect(),
            blind,
        });
    }
    rows
}

pub fn rank(
    engine: &mut dyn Runner,
    xml: &[u8],
    market: &mut Market,
    known: &HashMap<String, f64>,
    slots: Option<&[String]>,
    share: (usize, usize),
    settings: &Settings,
) -> Result<(Vec<WornRow>, Vec<String>), String> {
    let mut rows = vec![];
    let mut notes = vec![];
    for (number, (slot, text)) in texts(engine, xml)?.into_iter().enumerate() {
        if slots.is_some_and(|s| !s.contains(&slot)) || number % share.1 != share.0 {
            continue;
        }
        if text.trim_end().ends_with("Corrupted") {
            notes.push(format!("{slot}: corrupted, nothing can be changed"));
            continue;
        }
        let item = match study(engine, xml, market, &text, &slot, "", "", settings) {
            Ok(it) => it,
            Err(e) => {
                notes.push(format!("{slot}: not judged ({e})"));
                continue;
            }
        };
        let mut done = vec![];
        if item.mods.iter().any(|m| m.made == "desecrated") {
            done.push("desecrated already");
        }
        if item.mods.iter().any(|m| m.fractured) {
            done.push("has a fractured modifier, so no reforging");
        }
        if !done.is_empty() {
            notes.push(format!("{slot}: {}", done.join(", ")));
        }
        rows.extend(judge(&slot, &mut steps_of(item, known, settings), known));
    }
    Ok((rows, notes))
}

/// What can be tried on an item, judged against what is worn now.
pub fn steps_of(item: Studied, known: &HashMap<String, f64>, settings: &Settings) -> Steps {
    let judge = Judge::new(item.worn, item.start, settings.skills.len(), settings.ehp_weight, 0.0, Some(item.shield));
    let bench = Bench::new(item.pool, item.limit, 1);
    Steps::new(&item.rarity, &item.class, item.level, item.mods, item.essences, item.upgrades, item.desecrated, item.bloodforged, judge, bench, known.clone())
}

pub fn worthwhile(row: &WornRow) -> bool {
    row.mean > 0.0 && ((row.better >= 0.1 && row.better > row.worse) || (row.better >= 0.03 && row.worse < 0.02))
}

pub fn lines(rows: &[WornRow], notes: &[String]) -> Vec<String> {
    let price = |r: &WornRow| r.price.map_or_else(|| "price unknown".into(), |p| format!("~{p:.0} ex"));
    let mut good: Vec<&WornRow> = rows.iter().filter(|r| worthwhile(r)).collect();
    good.sort_by(|a, b| (b.mean - b.worse - b.price.unwrap_or(0.0) / POINT).total_cmp(&(a.mean - a.worse - a.price.unwrap_or(0.0) / POINT)));
    let mut found = vec![format!("Bones and reforging on the worn items (one try each; better = score +{BETTER} or more, worse = {WORSE} or something needed lost):")];
    for r in &good {
        let mk = if r.marked.is_empty() { String::new() } else { format!(" | mark: {}", r.marked.join("; ")) };
        found.push(format!(
            "  {}, {} | better {:.0}%, worse {:.0}%, average {:+.1} | {} | {}{mk}",
            r.slot,
            r.way,
            r.better * 100.0,
            r.worse * 100.0,
            r.mean,
            price(r),
            r.takes
        ));
        if !r.blind.is_empty() {
            found.push(format!("      PoB counts nothing for {}: leave it alone if you need it", r.blind.join("; ")));
        }
    }
    if good.is_empty() {
        found.push("  nothing is worth a try".into());
    }
    let bad: Vec<String> =
        rows.iter().filter(|r| !worthwhile(r)).map(|r| format!("{} {} (better {:.0}%, worse {:.0}%)", r.slot, r.way, r.better * 100.0, r.worse * 100.0)).collect();
    if !bad.is_empty() {
        found.push(format!("  Not worth it: {}", bad.join(", ")));
    }
    for note in notes {
        found.push(format!("  {note}"));
    }
    if good.iter().any(|r| r.way == "reforge") {
        found.push("  An item can be reforged once, so mark everything first. Read the material's tooltip for its highest item level.".into());
    }
    found.push("  Chances use community spawn weights; treat them as rough.".into());
    found
}

pub fn value(engine: &mut dyn Runner, xml: &[u8], market: &mut Market, slots: Option<&[String]>, settings: &Settings) -> Result<String, String> {
    let (known, note): (HashMap<String, f64>, Vec<String>) = match market.ninja() {
        Ok(m) => (m.iter().map(|(k, &v)| (k.clone(), v)).collect(), vec![]),
        Err(e) => (HashMap::new(), vec![format!("No prices: {e}")]),
    };
    let (rows, notes) = rank(engine, xml, market, &known, slots, (0, 1), settings)?;
    let mut out = lines(&rows, &notes);
    out.extend(note);
    Ok(out.join("\n"))
}
