// SPDX-License-Identifier: AGPL-3.0-only
//! What a Vaal Orb can add to an item and what it can take away, measured in PoB.
use crate::measure::legend;
use std::collections::HashMap;

pub const ODDS: f64 = 0.25;
pub const ODDS_NOTE: &str = "Odds: four outcomes at about 25% each, from one community guide written for patch 0.5.4. GGG publishes no numbers.";

/// (text, dps per skill, ehp %, score, attribute points short)
pub type OutcomeRow = (String, Vec<f64>, f64, f64, i32);

pub fn expected(rows: &HashMap<String, Vec<OutcomeRow>>) -> (f64, f64, f64, f64) {
    let mean = |kind: &str| {
        let Some(list) = rows.get(kind).filter(|l| !l.is_empty()) else { return 0.0 };
        list.iter().map(|r| r.3).sum::<f64>() / list.len() as f64
    };
    (0.0, mean("enchant"), mean("socket"), 2.0 * mean("without"))
}

pub fn report(name: &str, slot: &str, rows: &HashMap<String, Vec<OutcomeRow>>, conditions: &str, disabled: &str, ehp_weight: f64) -> String {
    let show = |r: &OutcomeRow| {
        let dmg = r.1.iter().map(|d| format!("{d:+.1}%")).collect::<Vec<_>>().join(" / ");
        let short = if r.4 > 0 { format!(" | {} attribute points short: it could not be worn", r.4) } else { String::new() };
        format!("  {:+6.1} | damage {dmg}, EHP {:+.1}% | {}{short}", r.3, r.2, r.0)
    };
    let (_, enchant, socket, reroll) = expected(rows);
    let mut lines = vec![format!("{name} in {slot}"), "Corrupted enchantments (one at random, middle roll):".into()];
    let mut ench = rows.get("enchant").cloned().unwrap_or_default();
    ench.sort_by(|a, b| b.3.total_cmp(&a.3).then(a.0.cmp(&b.0)));
    if ench.is_empty() {
        lines.push("  none known for this base".into());
    } else {
        lines.extend(ench.iter().map(show));
    }
    lines.push("One more socket:".into());
    let sock = rows.get("socket").cloned().unwrap_or_default();
    if sock.is_empty() {
        lines.push("  not measured: the item has no sockets, or no augment was given".into());
    } else {
        lines.extend(sock.iter().map(show));
    }
    lines.push("1 to 3 modifiers replaced at random. What each one is worth now (change if it goes):".into());
    let mut without = rows.get("without").cloned().unwrap_or_default();
    without.sort_by(|a, b| a.3.total_cmp(&b.3).then(a.0.cmp(&b.0)));
    lines.extend(without.iter().map(show));
    lines.push(format!(
        "Average score: enchantment {enchant:+.1}, socket {socket:+.1}, modifiers replaced about {reroll:+.1} (two lost, nothing counted for the new ones)."
    ));
    lines.push(format!("All outcomes together: about {:+.1}. {ODDS_NOTE}", ODDS * (enchant + socket + reroll)));
    lines.push("It cannot be undone, orbs and essences do not work on a corrupted item, and it usually sells for less: compare with price_item.".into());
    lines.push(legend(conditions, "", 0.0, disabled, ehp_weight));
    lines.join("\n")
}

#[allow(clippy::too_many_arguments)]
pub fn value(
    engine: &mut dyn crate::pob_engine::Runner,
    xml: &[u8],
    item: Option<&str>,
    slot: Option<&str>,
    augment: Option<&str>,
    conditions: &str,
    settings: &crate::config::Settings,
    data_folder: &std::path::Path,
) -> Result<String, String> {
    use crate::measure::{combined, gains, tables};
    use crate::trade::check_set;
    let mut use_slot = slot.map(str::to_owned);
    let body = match item.filter(|s| !s.is_empty()) {
        Some(text) => {
            let (_, named, b, _) = check_set::parse(text, data_folder)?;
            if use_slot.as_deref().is_none_or(str::is_empty) && !named.is_empty() {
                use_slot = Some(named);
            }
            Some(b)
        }
        None => None,
    };
    if body.is_none() && use_slot.as_deref().is_none_or(str::is_empty) {
        return Err("give an item or the slot it is worn in, e.g. Weapon 1".into());
    }
    let aug = augment.filter(|s| !s.is_empty()).unwrap_or_else(|| {
        if use_slot.as_deref().is_some_and(|s| s.starts_with("Weapon")) || body.as_deref().is_some_and(|b| b.contains("Bow")) {
            "Greater Iron Rune"
        } else {
            "Greater Body Rune"
        }
    });
    let mut extra = vec![("socket", aug)];
    if let Some(ref b) = body {
        extra.push(("item", b.as_str()));
    }
    if let Some(ref s) = use_slot {
        extra.push(("slot", s.as_str()));
    }
    let found = &tables(engine, xml, "corruption.lua", &settings.skills, &settings.disabled_skills, conditions, "", &extra)?[0];
    if found[0].len() < 2 {
        return Err("corruption.lua returned no baseline".into());
    }
    let head = &found[0][0];
    let slot_name = head.get(1).map(String::as_str).unwrap_or("");
    let item_name = head.get(2).map(String::as_str).unwrap_or("");
    if head.get(3).map(String::as_str) == Some("1") {
        return Err(format!("{item_name} is corrupted already"));
    }
    let old = combined(&found.iter().map(|l| l[1].clone()).collect::<Vec<_>>(), 1);
    let keyed: Vec<std::collections::BTreeMap<(String, String), Vec<String>>> =
        found.iter().map(|lines| lines.iter().skip(2).filter(|l| l.len() >= 3).map(|l| ((l[0].clone(), l[1].clone()), l.clone())).collect()).collect();
    let mut rows: HashMap<String, Vec<OutcomeRow>> = HashMap::from([("enchant".into(), vec![]), ("without".into(), vec![]), ("socket".into(), vec![])]);
    for key in keyed[0].keys() {
        let same: Vec<Vec<String>> = keyed.iter().filter_map(|k| k.get(key).cloned()).collect();
        let new = combined(&same, 2);
        let (dps, ehp, score) = gains(&new, &old, settings.ehp_weight);
        let short = (new.short - old.short) as i32;
        rows.entry(key.0.clone()).or_default().push((key.1.clone(), dps, ehp, score, short));
    }
    Ok(report(item_name, slot_name, &rows, conditions, &settings.disabled_skills, settings.ehp_weight))
}
