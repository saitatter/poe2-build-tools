// SPDX-License-Identifier: AGPL-3.0-only
//! Runes, soul cores and idols for a worn item, measured in PoB and priced.
use crate::{
    config::Settings,
    measure::{combined, gains, legend, problems, tables},
    pob_engine::Runner,
    trade::Market,
};
use regex::Regex;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    sync::LazyLock,
};

pub const POINT: f64 = 60.0;
pub const EXTRA: &str = " (gives an extra arrow, which PoB counts as nothing: keep it unless the gain is large)";
pub const SLOTS: [(&str, &str); 5] = [("weapon", "Weapon 1"), ("helmet", "Helmet"), ("body", "Body Armour"), ("gloves", "Gloves"), ("boots", "Boots")];

static EXTRA_ARROW: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"additional (Arrow|Projectile)").unwrap());

pub fn slot_name(slot: &str) -> Option<&'static str> {
    SLOTS.iter().find(|&&(k, _)| k == slot).map(|&(_, v)| v)
}

#[derive(Debug, Clone)]
pub struct Row {
    pub socket: usize,
    pub name: String,
    pub effect: String,
    pub unread: String,
    pub dps: Vec<f64>,
    pub ehp: f64,
    pub score: f64,
    pub broken: Vec<String>,
}

pub fn rank(engine: &mut dyn Runner, xml: &[u8], slot: &str, conditions: &str, settings: &Settings) -> Result<(Vec<String>, Vec<Row>), String> {
    let pob_slot = slot_name(slot).ok_or_else(|| format!("unknown slot {slot}: use one of {}", SLOTS.iter().map(|s| s.0).collect::<Vec<_>>().join(", ")))?;
    let found = &tables(engine, xml, "augments.lua", &settings.skills, &settings.disabled_skills, conditions, "", &[("slot", pob_slot)])?[0];
    let sockets: Vec<String> = found[0]
        .iter()
        .filter(|l| l.first().map(String::as_str) == Some("socket") && l.len() >= 4)
        .map(|l| format!("{}{}", l[2], if EXTRA_ARROW.is_match(&l[3]) { EXTRA } else { "" }))
        .collect();
    let keyed: Vec<BTreeMap<(usize, String), Vec<String>>> = found
        .iter()
        .map(|lines| {
            lines
                .iter()
                .filter(|l| l.first().map(String::as_str) == Some("augment") && l.len() >= 5)
                .map(|l| ((l[1].parse().unwrap_or(0), l[2].clone()), l.clone()))
                .collect()
        })
        .collect();
    let bases: Vec<Vec<String>> = found.iter().filter_map(|lines| lines.iter().find(|l| l.first().map(String::as_str) == Some("base")).cloned()).collect();
    let old = combined(&bases, 1);
    let mut rows = vec![];
    for (key, line) in &keyed[0] {
        let same: Vec<Vec<String>> = keyed.iter().filter_map(|k| k.get(key).cloned()).collect();
        let new = combined(&same, 5);
        let (dps, ehp, score) = gains(&new, &old, settings.ehp_weight);
        rows.push(Row { socket: key.0, name: key.1.clone(), effect: line[3].clone(), unread: line[4].clone(), dps, ehp, score, broken: problems(&new, &old) });
    }
    Ok((sockets, rows))
}

pub fn best_value(rows: &[Row], price: impl Fn(&Row) -> Option<f64>) -> Option<&Row> {
    let mut best: Option<(&Row, f64)> = None;
    for r in rows {
        if !r.broken.is_empty() {
            continue;
        }
        let Some(p) = price(r) else { continue };
        let net = r.score - p / POINT;
        if net > 0.0 && best.is_none_or(|(br, bn)| net > bn || ((net - bn).abs() < 1e-12 && r.name > br.name)) {
            best = Some((r, net));
        }
    }
    best.map(|(r, _)| r)
}

#[allow(clippy::too_many_arguments)]
pub fn report(
    slot: &str,
    sockets: &[String],
    rows: &[Row],
    known: &HashMap<String, f64>,
    conditions: &str,
    max_price: Option<f64>,
    most: usize,
    owned: &[String],
    settings: &Settings,
) -> String {
    let have: HashSet<String> = owned.iter().map(|s| s.to_lowercase()).collect();
    let row_names: HashSet<String> = rows.iter().map(|r| r.name.to_lowercase()).collect();
    let sock_names: HashSet<String> = sockets.iter().map(|s| s.split(" (gives").next().unwrap_or(s).to_lowercase()).collect();
    let mut unknown: Vec<String> = have.iter().filter(|n| !row_names.contains(*n) && !sock_names.contains(*n)).cloned().collect();
    unknown.sort();
    let price = |r: &Row| if have.contains(&r.name.to_lowercase()) { Some(0.0) } else { known.get(&r.name.to_lowercase()).copied() };
    let affordable: Vec<&Row> = rows.iter().filter(|r| max_price.is_none_or(|m| price(r).is_some_and(|p| p <= m))).collect();
    let show = |r: &Row| {
        let dps_str = r.dps.iter().map(|d| format!("{d:+.1}%")).collect::<Vec<_>>().join(" / ");
        let cost = if have.contains(&r.name.to_lowercase()) { "owned".into() } else { price(r).map_or_else(|| "price unknown".into(), |p| format!("~{p:.0} ex")) };
        let brk = if r.broken.is_empty() { String::new() } else { format!(" | BREAKS: {}", r.broken.join(", ")) };
        format!("  {:+5.1} | damage {dps_str}, EHP {:+.1}% | {cost} | {} | {}{brk}", r.score, r.ehp, r.name, r.effect)
    };
    let pob_slot = slot_name(slot).unwrap_or(slot);
    let sock_list = sockets.iter().map(|s| if s == "None" { "EMPTY" } else { s.as_str() }).collect::<Vec<_>>().join(", ");
    let mut lines = vec![format!("{pob_slot} sockets: {sock_list}")];
    let sock_nums: BTreeSet<usize> = rows.iter().map(|r| r.socket).collect();
    for socket in sock_nums {
        let here: Vec<&Row> = affordable.iter().copied().filter(|r| r.socket == socket).collect();
        let now = sockets.get(socket.saturating_sub(1)).map_or("None", String::as_str);
        lines.push(if now == "None" { "In the empty socket:".into() } else { format!("In place of {now} (change against now):") });
        let mut good: Vec<&Row> = here.iter().copied().filter(|r| r.broken.is_empty()).collect();
        good.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.name.cmp(&b.name)));
        good.truncate(most);
        if good.is_empty() {
            lines.push("  nothing in this price range".into());
        } else {
            lines.extend(good.iter().map(|r| show(r)));
        }
        let here_owned: Vec<Row> = here.iter().map(|r| (*r).clone()).collect();
        let worth = best_value(&here_owned, price);
        let best_str = if now.contains(EXTRA) {
            "keep the extra arrow, unless only one target matters".into()
        } else if let Some(w) = worth {
            show(w).trim().to_owned()
        } else {
            "keep what is there".into()
        };
        lines.push(format!("  BEST FOR ITS PRICE: {best_str}"));
        let good_names: HashSet<&str> = good.iter().map(|r| r.name.as_str()).collect();
        let mut mine: Vec<&Row> = here.iter().copied().filter(|r| have.contains(&r.name.to_lowercase()) && !good_names.contains(r.name.as_str())).collect();
        if !mine.is_empty() {
            mine.sort_by(|a, b| b.score.total_cmp(&a.score));
            lines.push("  Owned, not among the best:".into());
            lines.extend(mine.into_iter().map(show));
        }
        let mut strong: Vec<&Row> = here.iter().copied().filter(|r| !r.broken.is_empty() && r.score > 1.0).collect();
        strong.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.name.cmp(&b.name)));
        lines.extend(strong.into_iter().take(3).map(show));
    }
    let mut silent_map: HashMap<&str, &Row> = HashMap::new();
    for &r in &affordable {
        if !r.unread.is_empty() && r.score.abs() < 0.1 && price(r).is_some() {
            silent_map.insert(r.name.as_str(), r);
        }
    }
    let mut silent: Vec<&Row> = silent_map.into_values().collect();
    silent.sort_by(|a, b| price(a).unwrap_or(0.0).total_cmp(&price(b).unwrap_or(0.0)));
    silent.truncate(15);
    if !silent.is_empty() {
        lines.push("PoB does not calculate these; judge the text:".into());
        for r in silent {
            lines.push(format!("  ~{:.0} ex | {} | {}", price(r).unwrap_or(0.0), r.name, r.effect));
        }
    }
    if !unknown.is_empty() {
        lines.push(format!("Do not fit this item or are worn already: {}", unknown.join(", ")));
    }
    lines.push(format!("Damage is per skill: {}.", settings.skills.join(", ")));
    lines.push("An augment is lost when another one is put in its socket. Mana is not part of the score.".into());
    lines.push("Each line changes one socket only: the gains of two lines do not add up, and one augment may not go in twice.".into());
    lines.push(legend(conditions, "", 0.0, &settings.disabled_skills, settings.ehp_weight));
    lines.join("\n")
}

#[allow(clippy::too_many_arguments)]
pub fn value(
    engine: &mut dyn Runner,
    xml: &[u8],
    market: &mut Market,
    slot: &str,
    conditions: &str,
    max_price: Option<f64>,
    owned: &[String],
    settings: &Settings,
) -> Result<String, String> {
    if slot_name(slot).is_none() {
        return Err(format!("unknown slot {slot}: use one of {}", SLOTS.iter().map(|s| s.0).collect::<Vec<_>>().join(", ")));
    }
    let (sockets, rows) = rank(engine, xml, slot, conditions, settings)?;
    let (known, problem): (HashMap<String, f64>, String) = match market.ninja() {
        Ok(m) => (m.iter().map(|(k, &v)| (k.clone(), v)).collect(), String::new()),
        Err(e) => (HashMap::new(), format!("\nNo prices: {e}")),
    };
    Ok(format!("{}{problem}", report(slot, &sockets, &rows, &known, conditions, max_price, 10, owned, settings)))
}
