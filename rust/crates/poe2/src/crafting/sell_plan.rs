// SPDX-License-Identifier: AGPL-3.0-only
//! Sell an item as it is, or improve it cheaply first? Every step is judged by what buyers pay.
use super::{
    Bench, Mod,
    plan::{Step, StepKind},
};
use crate::trade::combos::{self, Combo};
use std::collections::{BTreeSet, HashMap};

pub struct Buyers {
    pub own: BTreeSet<usize>,
    pub base_values: HashMap<String, f64>,
    pub fixed: Vec<String>,
    pub combos: Vec<(Combo, f64)>,
    pub now: f64,
    pub sells_at: f64,
    seen: HashMap<Vec<usize>, (f64, Option<usize>, f64)>,
}

impl Buyers {
    pub fn new(start_mods: Vec<Mod>, base_values: HashMap<String, f64>, fixed: Vec<String>, combos: Vec<(Combo, f64)>, now: f64, sells_at: f64) -> Self {
        let own = start_mods.iter().map(|m| m.id).collect();
        Buyers { own, base_values, fixed, combos, now, sells_at, seen: HashMap::new() }
    }

    pub fn look(&mut self, mods: &[Mod]) -> (f64, Option<usize>, f64) {
        let mut key: Vec<usize> = mods.iter().map(|m| m.id).collect();
        key.sort_unstable();
        if let Some(&cached) = self.seen.get(&key) {
            return cached;
        }
        let lines: Vec<String> = mods.iter().flat_map(|m| m.lines.iter().cloned()).collect();
        let have = combos::features(&lines, &self.base_values, &self.fixed);
        let (mut price, mut best, mut hope) = (0.0_f64, None, 0.0_f64);
        for (idx, (combo, worth)) in self.combos.iter().enumerate() {
            let parts = combos::share(combo, &have);
            let mean = parts.iter().sum::<f64>() / parts.len().max(1) as f64;
            hope = hope.max(worth * mean.powi(3));
            if parts.iter().copied().fold(f64::INFINITY, f64::min) >= 1.0 && *worth > price {
                price = *worth;
                best = Some(idx);
            }
        }
        let key_set: BTreeSet<usize> = key.iter().copied().collect();
        let whole = if self.own.is_empty() { key_set.is_empty() } else { self.own.is_subset(&key_set) };
        if whole && self.now >= price {
            price = self.now;
            best = None;
        }
        let res = (price, best, price.max(hope));
        self.seen.insert(key, res);
        res
    }

    pub fn price(&mut self, mods: &[Mod]) -> f64 {
        self.look(mods).0
    }
}

#[derive(Debug, Clone)]
pub struct SellPlan {
    pub steps: Vec<Step>,
    pub stops: Vec<f64>,
    pub net: f64,
    pub cost: f64,
    pub better: f64,
    pub worse: f64,
    pub finds: Vec<(Combo, f64)>,
}

fn apply_step(step: &Step, bench: &mut Bench, mods: &[Mod]) -> Option<Vec<Mod>> {
    match &step.kind {
        StepKind::Exalt { minimum, only } => {
            let more = bench.add(mods, *minimum, only.as_deref());
            (more.len() > mods.len()).then_some(more)
        }
        StepKind::Chaos { minimum, .. } => {
            let after = bench.chaos(mods, *minimum);
            (after != mods).then_some(after)
        }
        _ => None,
    }
}

pub fn stops(paths: &[Vec<(Vec<Mod>, f64)>], buyers: &mut Buyers, length: usize) -> Vec<f64> {
    let mut limits = vec![f64::INFINITY; length];
    let sells_at = buyers.sells_at;
    let mut ahead: Vec<f64> = paths.iter().map(|p| buyers.price(&p.last().unwrap().0) * sells_at - p.last().unwrap().1).collect();
    for number in (1..length).rev() {
        let mut rows: Vec<(f64, f64, usize)> = paths.iter().zip(&ahead).enumerate().map(|(i, (p, &val))| (buyers.price(&p[number].0) * sells_at, val, i)).collect();
        rows.sort_by(|a, b| b.0.total_cmp(&a.0));
        let (mut gain, mut best) = (0.0, 0.0);
        for (at, &(now, val, _)) in rows.iter().enumerate() {
            gain += now - val;
            if gain > best + 1e-9 && (at + 1 == rows.len() || rows[at + 1].0 < now) {
                best = gain;
                limits[number] = now;
            }
        }
        ahead = paths
            .iter()
            .zip(&ahead)
            .map(|(p, &val)| {
                let p_now = buyers.price(&p[number].0) * sells_at;
                (if p_now >= limits[number] { p_now } else { val }) - p[number].1
            })
            .collect();
    }
    limits
}

pub fn judge(steps: &[Step], bench: &mut Bench, buyers: &mut Buyers, start: &[Mod], runs: usize) -> SellPlan {
    let mut paths = Vec::with_capacity(runs);
    for _ in 0..runs {
        let mut path = vec![(start.to_vec(), 0.0)];
        for step in steps {
            let cur = &path.last().unwrap().0;
            match apply_step(step, bench, cur) {
                Some(after) => path.push((after, step.cost)),
                None => path.push((cur.clone(), 0.0)),
            }
        }
        paths.push(path);
    }
    let half_a: Vec<_> = paths.iter().step_by(2).cloned().collect();
    let limits = stops(&half_a, buyers, steps.len());
    let sells_at = buyers.sells_at;
    let now = buyers.price(start) * sells_at;
    let (mut profits, mut costs, mut worse, mut count) = (0.0, 0.0, 0usize, 0usize);
    let mut better = 0usize;
    let mut finds: HashMap<usize, usize> = HashMap::new();
    for path in paths.iter().skip(1).step_by(2) {
        count += 1;
        let mut cost = path[1].1;
        let mut mods = &path[1].0;
        for number in 1..steps.len() {
            if buyers.price(mods) * sells_at >= limits[number] {
                break;
            }
            mods = &path[number + 1].0;
            cost += path[number + 1].1;
        }
        let (p_raw, combo, _) = buyers.look(mods);
        let p = p_raw * sells_at;
        let profit = p - now - cost;
        profits += profit;
        costs += cost;
        if profit > 0.0 {
            better += 1;
        }
        if p < now - 0.5 {
            worse += 1;
        }
        if p > now + 0.5
            && let Some(ci) = combo
        {
            *finds.entry(ci).or_insert(0) += 1;
        }
    }
    let denom = count.max(1) as f64;
    let mut hit_list: Vec<(usize, usize)> = finds.into_iter().collect();
    hit_list.sort_by_key(|a| std::cmp::Reverse(a.1));
    let hit_combos = hit_list.into_iter().take(4).map(|(i, n)| (buyers.combos[i].0.clone(), n as f64 / denom)).collect();
    SellPlan {
        steps: steps.to_vec(),
        stops: limits,
        net: profits / denom,
        cost: costs / denom,
        better: better as f64 / denom,
        worse: worse as f64 / denom,
        finds: hit_combos,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn value(
    engine: &mut dyn crate::pob_engine::Runner,
    xml: &[u8],
    market: &mut crate::trade::Market,
    text: &str,
    max_cost: f64,
    price: Option<f64>,
    refresh: usize,
    settings: &crate::config::Settings,
) -> Result<String, String> {
    use crate::{
        items::parse,
        trade::{combos::Book, price_item, sales::Ledger},
    };
    let parsed = parse(text);
    let item = super::study(engine, xml, market, text, "", "", "", settings)?;
    let now = match price {
        Some(p) => p,
        None => price_item::estimate(market, text).map_err(|e| e.to_string())?.0.unwrap_or(0.0),
    };
    let ledger = Ledger::of(market).map_err(|e| e.to_string())?;
    let (share, share_src) = ledger.share();
    let mut book = Book::load(&market.site.data, &market.league).map_err(|e| e.to_string())?;
    let list = book.combos.get(&parsed.class).cloned().unwrap_or_default();
    let _ = book.refresh(market, &list, refresh);
    let ts = market.site.clock.now();
    let cls_combos: Vec<(Combo, f64)> = list.into_iter().filter_map(|c| Some((c.clone(), book.price(&c, ts)?))).collect();
    let known: HashMap<String, f64> = market.ninja().map(|m| m.iter().map(|(k, &v)| (k.clone(), v)).collect()).unwrap_or_default();
    let base_vals = combos::base_values(text);
    let fixed: Vec<String> =
        text.lines().map(str::trim).filter(|l| l.ends_with("(implicit)") || l.ends_with("(enchant)") || l.ends_with("(rune)")).map(str::to_owned).collect();
    let mut buyers = Buyers::new(item.mods.clone(), base_vals, fixed, cls_combos, now, share);
    let mut bench = Bench::new(item.pool.clone(), item.limit, 1);
    let mut best: Option<SellPlan> = None;
    for &(name, minimum) in &[("Exalted Orb", 0u32), ("Greater Exalted Orb", 35), ("Chaos Orb", 0)] {
        let Some(&cost) = known.get(&name.to_lowercase()).filter(|&&c| c <= max_cost) else { continue };
        let kind = if name.contains("Chaos") { StepKind::Chaos { minimum, only: None, lowest: false } } else { StepKind::Exalt { minimum, only: None } };
        let step = Step { name: name.into(), cost, kind };
        let plan = judge(&[step], &mut bench, &mut buyers, &item.mods, 600);
        if best.as_ref().is_none_or(|b| plan.net > b.net) {
            best = Some(plan);
        }
    }
    let mut lines = vec![
        format!("{} ({}), item level {}", parsed.title, parsed.class, parsed.ilvl),
        format!("As it is: ~{now:.0} ex (sell_plan counts {:.0}% as income, {share_src})", share * 100.0),
    ];
    match best {
        Some(p) if p.net > 1.0 => {
            let names = p.steps.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(" -> ");
            lines.push(format!("Best plan (up to {max_cost:.0} ex): {names}"));
            lines.push(format!("  expected profit {:+.1} ex | average cost ~{:.1} ex | better {:.0}%, worse {:.0}%", p.net, p.cost, p.better * 100.0, p.worse * 100.0));
        }
        _ => lines.push(format!("Sell as it is: no crafting step within {max_cost:.0} ex adds expected profit.")),
    }
    Ok(lines.join("\n"))
}
