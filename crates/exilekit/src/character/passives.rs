// SPDX-License-Identifier: AGPL-3.0-only
//! What passives are worth in PoB, which swaps gain damage, and campaign rewards the build does not have.
use crate::{
    config::Settings,
    measure::{TempTextFile, UPTIME, after_hit, average, boss, change, lasting, legend, percent, tables, unless_hit},
    pob_engine::Runner,
};
use regex::Regex;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    sync::LazyLock,
};

static SPEC_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<Spec\b([^>]*)/?>"#).unwrap());
static ATTR_TITLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\btitle="([^"]*)""#).unwrap());
static ATTR_NODES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\bnodes="([^"]*)""#).unwrap());

static NEEDS_SHOCK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"affected by (Elemental )?Ailments|against Shocked").unwrap());
static NEEDS_CRIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"Critical Hit (in the past|Recently)").unwrap());

/// `(loadout title, node ids)` of a guide build.
pub fn guide_nodes(xml: &[u8], loadout: Option<&str>) -> Result<(String, String), String> {
    let text = String::from_utf8_lossy(xml);
    let mut specs: Vec<(String, String)> = vec![];
    for cap in SPEC_TAG.captures_iter(&text) {
        let attrs = &cap[1];
        let title = ATTR_TITLE.captures(attrs).map_or_else(|| "Default".into(), |c| c[1].to_owned());
        let nodes = ATTR_NODES.captures(attrs).map_or_else(String::new, |c| c[1].to_owned());
        if let Some(existing) = specs.iter_mut().find(|(t, _)| t == &title) {
            existing.1 = nodes;
        } else {
            specs.push((title, nodes));
        }
    }
    let names: String = specs.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join(", ");
    if let Some(wanted) = loadout.filter(|s| !s.is_empty()) {
        let Some((t, n)) = specs.into_iter().find(|(t, _)| t == wanted) else {
            return Err(format!("no loadout {wanted}: use one of {names}"));
        };
        return Ok((t, n));
    }
    if specs.len() > 1 {
        return Err(format!("choose the guide loadout: {names}"));
    }
    specs.into_iter().next().ok_or_else(|| "guide build has no <Spec>".to_owned())
}

/// `rows`: `(kind, points, damage %, EHP %, attribute points short, name)`
pub fn table(rows: &[(String, usize, f64, f64, i32, String)], ehp_weight: f64) -> String {
    let worth = |r: &(String, usize, f64, f64, i32, String)| (r.2 + ehp_weight * r.3) / r.1.max(1) as f64;
    let show = |r: &(String, usize, f64, f64, i32, String), sign: f64| {
        let short = if r.4 != 0 { format!(", {} attribute points short", r.4) } else { String::new() };
        format!("  {:5.2} per point | {} points | damage {:+.1}%, EHP {:+.1}%{short} | {}", sign * worth(r) + 0.0, r.1, r.2, r.3, r.5)
    };
    let mut have: Vec<_> = rows.iter().filter(|r| r.0 == "have").collect();
    have.sort_by(|a, b| worth(b).total_cmp(&worth(a)));
    let mut guide: Vec<_> = rows.iter().filter(|r| r.0 == "guide").collect();
    guide.sort_by(|a, b| worth(b).total_cmp(&worth(a)));
    let mut lines = vec!["Weakest allocated branches (change if refunded):".to_owned()];
    lines.extend(have.into_iter().take(12).map(|r| show(r, -1.0)));
    if !guide.is_empty() {
        lines.push("Guide passives not taken, with the path to them (change if taken):".into());
        lines.extend(guide.into_iter().take(15).map(|r| show(r, 1.0)));
    }
    lines.push(format!(
        "Per point = damage % + {ehp_weight} x EHP %. PoB shows nothing for pierce, ailment chance and conditional passives: a zero is not proof that a passive is weak. Conditions can be switched on, e.g. conditionEnemyShocked. passive_swaps also looks outside the guide."
    ));
    lines.join("\n")
}

pub fn value(
    engine: &mut dyn Runner,
    xml: &[u8],
    guide_xml: Option<&[u8]>,
    loadout: Option<&str>,
    conditions: &str,
    skill: Option<&str>,
    settings: &Settings,
) -> Result<String, String> {
    let (title, nodes) = match guide_xml {
        Some(g) => {
            let (t, n) = guide_nodes(g, loadout)?;
            (Some(t), n)
        }
        None => (None, String::new()),
    };
    let sk = skill.or_else(|| settings.skills.first().map(String::as_str)).unwrap_or("");
    let out = engine.run("nodes.lua", xml, &boss(sk, &settings.disabled_skills, &[("guide", &nodes), ("conditions", conditions)]))?;
    let lines: Vec<Vec<&str>> = out.lines().map(|l| l.split('\t').collect()).collect();
    if lines.is_empty() || lines[0].len() < 3 {
        return Err("nodes.lua returned no baseline".into());
    }
    let damage: f64 = lines[0][1].parse().unwrap_or(0.0);
    let pool: f64 = lines[0][2].parse().unwrap_or(1.0);
    let mut rows = vec![];
    for p in &lines[1..] {
        if p.len() < 9 {
            continue;
        }
        let pts = p[6].split(',').filter(|s| !s.is_empty()).count().max(1);
        let dps: f64 = p[2].parse().unwrap_or(0.0);
        let ehp: f64 = p[3].parse().unwrap_or(0.0);
        let short: i32 = p[4].parse().unwrap_or(0);
        let dmg_pct = if damage != 0.0 { (dps / damage - 1.0) * 100.0 } else { 0.0 };
        let ehp_pct = if pool != 0.0 { (ehp / pool - 1.0) * 100.0 } else { 0.0 };
        rows.push((p[0].to_owned(), pts, dmg_pct, ehp_pct, short, p[1].to_owned()));
    }
    let prefix = title.map_or(String::new(), |t| format!("Guide loadout: {t}\n"));
    Ok(format!("{prefix}{}", table(&rows, settings.ehp_weight)))
}

#[derive(Debug, Clone)]
pub struct TreeNode {
    pub name: String,
    pub damage: Vec<f64>,
    pub ehp: f64,
    pub calm: f64,
    pub ids: BTreeSet<String>,
    pub neighbours: BTreeSet<String>,
    pub effect: String,
    pub short: i32,
    pub spirit: i32,
}

#[derive(Debug, Clone)]
pub struct ComboRow {
    pub damage: Vec<f64>,
    pub ehp: f64,
    pub calm: f64,
    pub short: i32,
    pub spirit: i32,
}

pub struct Tree {
    pub xml: Vec<u8>,
    pub uptime: f64,
    pub conditions: String,
    pub sometimes: String,
    pub skills: Vec<String>,
    pub disabled: String,
    pub ehp_weight: f64,
    pub short: i32,
    pub spirit: i32,
    pub used: i32,
    pub level: i32,
    pub have: Vec<TreeNode>,
    pub near: Vec<TreeNode>,
}

impl Tree {
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        engine: &mut dyn Runner,
        xml: &[u8],
        near: usize,
        conditions: &str,
        sometimes: &str,
        uptime: f64,
        skills: &[String],
        disabled: &str,
        ehp_weight: f64,
    ) -> Result<Self, String> {
        let near_str = near.to_string();
        let found = tables(engine, xml, "nodes.lua", skills, disabled, conditions, sometimes, &[("near", &near_str)])?;
        let base = &found[0][0][0];
        let short: i32 = base.get(3).and_then(|s| s.parse().ok()).unwrap_or(0);
        let spirit: i32 = base.get(4).and_then(|s| s.parse().ok()).unwrap_or(0);
        let used: i32 = base.get(5).and_then(|s| s.parse().ok()).unwrap_or(0);
        let level: i32 = base.get(6).and_then(|s| s.parse().ok()).unwrap_or(0);
        let hit_lines = after_hit(engine, xml, "nodes.lua", skills, disabled, conditions, &[("near", &near_str)])?;
        let hit: HashMap<(String, String), Vec<String>> = hit_lines.iter().filter(|l| l.len() >= 4).map(|l| ((l[0].clone(), l[1].clone()), l.clone())).collect();
        let hit_base = hit_lines.iter().find(|l| !l.is_empty() && l[0] != "have" && l[0] != "near").ok_or_else(|| "nodes.lua after_hit missing base".to_owned())?;
        let hit_base_ehp: f64 = hit_base.get(2).and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let base_ehp: f64 = base.get(2).and_then(|s| s.parse().ok()).unwrap_or(1.0);
        type NodeMap = BTreeMap<(String, String), Vec<String>>;
        let keyed: Vec<Vec<NodeMap>> = found
            .iter()
            .map(|state| state.iter().map(|lines| lines[1..].iter().filter(|l| l.len() >= 9).map(|l| ((l[0].clone(), l[1].clone()), l.clone())).collect()).collect())
            .collect();
        let base_dps: Vec<Vec<f64>> = found.iter().map(|state| state.iter().map(|lines| lines[0][1].parse().unwrap_or(0.0)).collect()).collect();
        let parse_ids = |s: &str| -> BTreeSet<String> { s.split(',').filter(|x| !x.is_empty()).map(str::to_owned).collect() };
        let mut have = vec![];
        let mut near_nodes = vec![];
        for (key, line) in &keyed[0][0] {
            let now_dps: Vec<Vec<f64>> = keyed.iter().map(|state| state.iter().map(|s| s.get(key).and_then(|l| l[2].parse().ok()).unwrap_or(0.0)).collect()).collect();
            let dmg = change(&now_dps, &base_dps);
            let calm_ehp = (line[3].parse::<f64>().unwrap_or(0.0) / base_ehp - 1.0) * 100.0;
            let hit_ehp = hit.get(key).and_then(|l| l[3].parse::<f64>().ok()).map_or(calm_ehp, |v| (v / hit_base_ehp - 1.0) * 100.0);
            let (ehp, calm) = lasting(calm_ehp, hit_ehp);
            let node = TreeNode {
                name: key.1.clone(),
                damage: dmg,
                ehp,
                calm,
                ids: parse_ids(&line[6]),
                neighbours: parse_ids(&line[7]),
                effect: line[8].clone(),
                short: line[4].parse().unwrap_or(0),
                spirit: line[5].parse().unwrap_or(0),
            };
            if key.0 == "have" {
                have.push(node);
            } else {
                near_nodes.push(node);
            }
        }
        Ok(Tree {
            xml: xml.to_vec(),
            uptime,
            conditions: conditions.into(),
            sometimes: sometimes.into(),
            skills: skills.to_vec(),
            disabled: disabled.into(),
            ehp_weight,
            short,
            spirit,
            used,
            level,
            have,
            near: near_nodes,
        })
    }

    pub fn node_score(&self, n: &TreeNode) -> f64 {
        average(&n.damage, self.uptime) + self.ehp_weight * n.ehp
    }

    pub fn row_score(&self, r: &ComboRow) -> f64 {
        average(&r.damage, self.uptime) + self.ehp_weight * r.ehp
    }

    pub fn node_allowed(&self, n: &TreeNode) -> bool {
        n.short <= self.short && n.spirit >= self.spirit.min(0)
    }

    pub fn row_allowed(&self, r: &ComboRow) -> bool {
        r.short <= self.short && r.spirit >= self.spirit.min(0)
    }

    /// Measure `[(ids added, ids removed)]`, each as a whole.
    pub fn together(&self, engine: &mut dyn Runner, changes: &[(BTreeSet<String>, BTreeSet<String>)]) -> Result<Vec<ComboRow>, String> {
        let texts: Vec<String> = changes
            .iter()
            .map(|(add, rem)| {
                let a: Vec<&str> = add.iter().map(String::as_str).collect();
                let r: Vec<&str> = rem.iter().map(String::as_str).collect();
                format!("{}|{}", a.join(","), r.join(","))
            })
            .collect();
        let temp = TempTextFile::write(&texts).map_err(|e| e.to_string())?;
        let slash = temp.slash();
        let found = tables(engine, &self.xml, "combos.lua", &self.skills, &self.disabled, &self.conditions, &self.sometimes, &[("items", &slash)])?;
        let hit = after_hit(engine, &self.xml, "combos.lua", &self.skills, &self.disabled, &self.conditions, &[("items", &slash)])?;
        let base_dps: Vec<Vec<f64>> = found.iter().map(|s| s.iter().map(|l| l[0][1].parse().unwrap_or(0.0)).collect()).collect();
        let first = &found[0][0];
        let first_base_ehp: f64 = first[0][2].parse().unwrap_or(1.0);
        let hit_base_ehp: f64 = hit.first().and_then(|l| l.get(2)).and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let mut out = vec![];
        for n in 1..=changes.len() {
            let now_dps: Vec<Vec<f64>> = found.iter().map(|s| s.iter().map(|l| l[n][1].parse().unwrap_or(0.0)).collect()).collect();
            let dmg = change(&now_dps, &base_dps);
            let calm_ehp = (first[n][2].parse::<f64>().unwrap_or(0.0) / first_base_ehp - 1.0) * 100.0;
            let hit_ehp = hit.get(n).and_then(|l| l.get(2)).and_then(|s| s.parse::<f64>().ok()).map_or(calm_ehp, |v| (v / hit_base_ehp - 1.0) * 100.0);
            let (ehp, calm) = lasting(calm_ehp, hit_ehp);
            out.push(ComboRow { damage: dmg, ehp, calm, short: first[n][3].parse().unwrap_or(0), spirit: first[n][4].parse().unwrap_or(0) });
        }
        Ok(out)
    }
}

pub type SwapPair = (TreeNode, Vec<TreeNode>, BTreeSet<String>);

/// `[(passive to take, branches to refund, their ids)]` that fit, best estimate first.
pub fn pairs(tree: &Tree, most: usize) -> Vec<SwapPair> {
    let mut refunds: Vec<&TreeNode> = tree.have.iter().filter(|h| tree.node_score(h) > -12.0).collect();
    refunds.sort_by(|a, b| tree.node_score(b).total_cmp(&tree.node_score(a)));
    let mut found: Vec<(f64, &TreeNode, Vec<&TreeNode>, BTreeSet<String>)> = vec![];
    for new in &tree.near {
        let mut options: Vec<(Vec<&TreeNode>, BTreeSet<String>)> = vec![];
        for &one in &refunds {
            options.push((vec![one], one.ids.clone()));
            if one.ids.len() < new.ids.len() {
                for &two in &refunds {
                    if one.ids.is_disjoint(&two.ids) && one.name < two.name {
                        let both: BTreeSet<String> = one.ids.union(&two.ids).cloned().collect();
                        options.push((vec![one, two], both));
                    }
                }
            }
        }
        for (removed, ids) in options {
            if ids.len() >= new.ids.len() && new.neighbours.iter().any(|n| !ids.contains(n)) {
                let estimate = tree.node_score(new) + removed.iter().map(|r| tree.node_score(r)).sum::<f64>();
                if estimate > 0.5 {
                    found.push((estimate, new, removed, ids));
                }
            }
        }
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)).then_with(|| a.3.len().cmp(&b.3.len())));
    let mut kept = vec![];
    let mut seen: HashMap<(String, bool), usize> = HashMap::new();
    for (_, new, removed, ids) in found {
        let way = (new.name.clone(), removed.iter().all(|r| tree.node_allowed(r)));
        let count = seen.entry(way).or_insert(0);
        if *count < 3 {
            *count += 1;
            kept.push((new.clone(), removed.into_iter().cloned().collect(), ids));
            if kept.len() >= most {
                break;
            }
        }
    }
    kept
}

/// Spend points one passive at a time, always measuring everything chosen so far together.
pub fn plan(tree: &Tree, engine: &mut dyn Runner, points: usize) -> Result<Vec<(TreeNode, usize, ComboRow)>, String> {
    let mut chosen: HashSet<String> = HashSet::new();
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let mut last = 0.0;
    let mut steps = vec![];
    while taken.len() < points {
        let mut options: Vec<&TreeNode> =
            tree.near.iter().filter(|n| !chosen.contains(&n.name) && n.ids.iter().any(|id| !taken.contains(id)) && n.ids.union(&taken).count() <= points).collect();
        options.sort_by(|a, b| {
            let rate = |n: &TreeNode| tree.node_score(n) / n.ids.difference(&taken).count().max(1) as f64;
            rate(b).total_cmp(&rate(a))
        });
        options.truncate(15);
        if options.is_empty() {
            break;
        }
        let changes: Vec<(BTreeSet<String>, BTreeSet<String>)> = options.iter().map(|n| (n.ids.union(&taken).cloned().collect(), BTreeSet::new())).collect();
        let rows = tree.together(engine, &changes)?;
        let best = options
            .iter()
            .zip(rows.iter())
            .enumerate()
            .filter(|(_, (_, r))| tree.row_allowed(r))
            .map(|(idx, (node, row))| ((tree.row_score(row) - last) / node.ids.difference(&taken).count().max(1) as f64, idx))
            .max_by(|a, b| a.0.total_cmp(&b.0));
        let Some((gain, idx)) = best.filter(|&(g, _)| g > 0.0) else { break };
        let _ = gain;
        let node = options[idx].clone();
        let row = rows[idx].clone();
        let cost = node.ids.difference(&taken).count();
        taken = taken.union(&node.ids).cloned().collect();
        last = tree.row_score(&row);
        chosen.insert(node.name.clone());
        steps.push((node, cost, row));
    }
    Ok(steps)
}

pub type MeasuredSwap = (TreeNode, Vec<TreeNode>, BTreeSet<String>, ComboRow);

/// `[(passive to take, branches to refund, their ids, measured row)]`, best first, one per passive.
pub fn best_swaps(tree: &Tree, engine: &mut dyn Runner) -> Result<Vec<MeasuredSwap>, String> {
    let tried = pairs(tree, 90);
    if tried.is_empty() {
        return Ok(vec![]);
    }
    let changes: Vec<(BTreeSet<String>, BTreeSet<String>)> = tried.iter().map(|(n, _, ids)| (n.ids.clone(), ids.clone())).collect();
    let rows = tree.together(engine, &changes)?;
    let mut combined_rows: Vec<_> = tried.into_iter().zip(rows).collect();
    combined_rows.sort_by(|a, b| tree.row_score(&b.1).total_cmp(&tree.row_score(&a.1)));
    let mut best = vec![];
    let mut named = HashSet::new();
    for ((new, removed, ids), row) in combined_rows {
        if tree.row_allowed(&row) && tree.row_score(&row) > 0.5 && named.insert(new.name.clone()) {
            best.push((new, removed, ids, row));
        }
    }
    Ok(best)
}

/// Warning for a refund that looks free only because its condition is off.
pub fn not_counted(effect: &str, conditions: &str) -> String {
    let mut missing = vec![];
    if NEEDS_SHOCK.is_match(effect) && !conditions.contains("conditionEnemyShocked") {
        missing.push("conditionEnemyShocked");
    }
    if NEEDS_CRIT.is_match(effect) && !conditions.contains("conditionCritRecently") {
        missing.push("conditionCritRecently");
    }
    if missing.is_empty() { String::new() } else { format!(" [NOT COUNTED while off, run again with conditions={}]", missing.join(",")) }
}

#[allow(clippy::too_many_arguments)]
pub fn swaps(
    engine: &mut dyn Runner,
    xml: &[u8],
    points: usize,
    near: usize,
    conditions: &str,
    sometimes: &str,
    uptime: f64,
    settings: &Settings,
) -> Result<String, String> {
    let tree = Tree::build(engine, xml, near, conditions, sometimes, uptime, &settings.skills, &settings.disabled_skills, settings.ehp_weight)?;
    let mut lines = vec![format!("Level {}, {} passive points used. Notables up to {near} points away.", tree.level, tree.used)];
    let mut good: Vec<&TreeNode> = tree.near.iter().filter(|n| tree.node_score(n) > 0.2).collect();
    good.sort_by(|a, b| (tree.node_score(b) / b.ids.len().max(1) as f64).total_cmp(&(tree.node_score(a) / a.ids.len().max(1) as f64)));
    lines.push("Best passives for the next points, each measured alone:".into());
    for n in good.into_iter().take(15) {
        lines.push(format!(
            "  {:5.2} per point | {} points | damage {}, EHP {:+.1}% | {}{} | {}",
            tree.node_score(n) / n.ids.len().max(1) as f64,
            n.ids.len(),
            percent(&n.damage),
            n.ehp,
            n.name,
            unless_hit(n.ehp, n.calm),
            n.effect
        ));
    }
    if points > 0 {
        lines.push(format!("Plan for {points} points, measured together:"));
        let mut used = 0;
        for (node, cost, row) in plan(&tree, engine, points)? {
            used += cost;
            lines.push(format!("  {cost} points ({used} in total): {} -> damage {}, EHP {:+.1}%", node.name, percent(&row.damage), row.ehp));
        }
    }
    let conds = format!("{conditions},{sometimes}");
    let best: Vec<String> = best_swaps(&tree, engine)?
        .into_iter()
        .take(10)
        .map(|(new, removed, ids, row)| {
            let ref_names = removed.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(" and ");
            let lost: String = removed.iter().filter(|r| !r.effect.is_empty()).map(|r| format!("\n      lost: {}{}", r.effect, not_counted(&r.effect, &conds))).collect();
            format!(
                "  damage {}, EHP {:+.1}% | take {} ({} points) | refund {ref_names} ({} points){}{lost}",
                percent(&row.damage),
                row.ehp,
                new.name,
                new.ids.len(),
                ids.len(),
                unless_hit(row.ehp, row.calm)
            )
        })
        .collect();
    lines.push("Swaps without new points, each measured as a whole:".into());
    if best.is_empty() {
        lines.push("  none gains anything".into());
    } else {
        lines.extend(best);
    }
    lines.push("Before refunding, read what the passive does: PoB gives nothing for pierce, ailment chance and many conditional effects, so a branch that looks free may not be. Refunding costs gold.".into());
    lines.push(legend(conditions, sometimes, uptime, &settings.disabled_skills, settings.ehp_weight));
    Ok(lines.join("\n"))
}

pub fn campaign(engine: &mut dyn Runner, xml: &[u8]) -> Result<String, String> {
    let out = engine.run("campaign.lua", xml, &BTreeMap::new())?;
    let rows: Vec<Vec<&str>> = out.lines().map(|l| l.split('\t').collect::<Vec<_>>()).filter(|r| r.len() >= 3).collect();
    if rows.is_empty() {
        return Ok("This version of PoB's tree data has no campaign rewards.".into());
    }
    let missing: Vec<String> = rows.iter().filter(|r| r[0] == "missing").map(|r| format!("  {}: {}", r[1], r[2])).collect();
    let tail = if missing.is_empty() { String::new() } else { format!("\nNot in the build (check in game, the import may miss some):\n{}", missing.join("\n")) };
    Ok(format!("{} of {} campaign rewards are in the build.{tail}", rows.len() - missing.len(), rows.len()))
}

pub const DEFAULT_UPTIME: f64 = UPTIME;
