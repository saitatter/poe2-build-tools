// SPDX-License-Identifier: AGPL-3.0-only
//! Another stage of a guide with your own or found items: is the whole change worth it, and what does it still miss?
use crate::{
    builds,
    config::Settings,
    measure::{CAP, Numbers, gains, legend},
    pob_engine::Runner,
    trade::{
        Market,
        check_set::{self, ParsedItem},
    },
};
use std::path::Path;

/// What stops this set from being worn, or leaves it open to damage.
pub fn missing(row: &Numbers) -> Vec<String> {
    let mut found = vec![];
    for (r, v) in [("fire", row.fire), ("cold", row.cold), ("lightning", row.lightning)] {
        if v < CAP {
            found.push(format!("{r} res {v:.0}, {:.0} under the cap", CAP - v));
        }
    }
    if row.short > 0.0 {
        found.push(format!("{:.0} attribute points short: some items or gems cannot be used", row.short));
    }
    if row.spirit < 0.0 {
        found.push(format!("{:.0} spirit short: not all of the persistent skills can be on, so the numbers are too high", -row.spirit));
    }
    if row.charms > row.charmslots {
        found.push(format!("{:.0} charms for {:.0} charm slots", row.charms, row.charmslots));
    }
    found
}

#[allow(clippy::too_many_arguments)]
pub fn simulate(
    engine: &mut dyn Runner,
    xml: &[u8],
    guide_xml: &[u8],
    loadout: &str,
    texts: &[String],
    mods: &[String],
    conditions: &str,
    market: Option<&mut Market>,
    settings: &Settings,
    data_folder: &Path,
) -> Result<String, String> {
    let items: Vec<ParsedItem> = texts.iter().map(|t| check_set::parse(t, data_folder)).collect::<Result<_, _>>()?;
    let now = check_set::place(engine, xml, &[], &settings.skills, &settings.disabled_skills, &[("conditions", conditions)])?;
    let dressed = builds::dress(&String::from_utf8_lossy(guide_xml), &String::from_utf8_lossy(xml), loadout)?;
    let mods_str = mods.join("\n");
    let then = check_set::place(
        engine,
        dressed.as_bytes(),
        &items,
        &settings.skills,
        &settings.disabled_skills,
        &[("loadout", loadout), ("conditions", conditions), ("mods", &mods_str)],
    )?;
    let old = &now.old;
    let (slots, new) = then
        .ways
        .iter()
        .min_by(|a, b| {
            missing(&a.1).len().cmp(&missing(&b.1).len()).then_with(|| gains(&b.1, old, settings.ehp_weight).2.total_cmp(&gains(&a.1, old, settings.ehp_weight).2))
        })
        .ok_or_else(|| "simulation produced no placement".to_owned())?;
    let mut lines = vec![format!("Simulated: {loadout}, {} passive points. Now: level {}, {} passive points.", then.tree.0, now.tree.1, now.tree.0)];
    if then.tree.0 > now.tree.0 {
        lines.push(format!("The simulated tree has {} points more than you do; that is part of the gain.", then.tree.0 - now.tree.0));
    }
    if !items.is_empty() {
        lines.push("New items:".into());
        lines.extend(check_set::price_lines(&items, slots, &then.worn, market));
    }
    lines.push("Change against now:".into());
    for line in check_set::change_lines(new, old, &settings.skills, settings.ehp_weight) {
        lines.push(format!("  {line}"));
    }
    let short = missing(new);
    if short.is_empty() {
        lines.push("Resistances, attributes, spirit and charms are fine.".into());
    } else {
        lines.push(format!("STILL MISSING: {}", short.join("; ")));
    }
    for (key, unread) in &then.unread {
        if let Ok(idx) = key.parse::<usize>() {
            if let Some(it) = items.get(idx.saturating_sub(1)) {
                lines.push(format!("Not counted by PoB on {}: {}", it.0, unread.join(" / ")));
            }
        } else if !slots.contains(key) {
            lines.push(format!("Not counted by PoB on {key}: {}", unread.join(" / ")));
        }
    }
    if !mods.is_empty() {
        lines.push(format!("Added by hand, so only as good as the guess: {}", mods.join("; ")));
    }
    lines.push("Jewels are the guide's, gem levels are the ones saved in the guide build. Mana costs are not judged.".into());
    lines.push(legend(conditions, "", 0.0, &settings.disabled_skills, settings.ehp_weight));
    Ok(lines.join("\n"))
}
