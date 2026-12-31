// SPDX-License-Identifier: AGPL-3.0-only
//! Pure-Rust Gradient Boosted Decision Tree (GBDT) price estimator trained automatically on the
//! prices, downloaded listings, combinations, and real sales recorded in `data/exilekit.db`.
//!
//! Zero Python, zero external runtimes, and zero separate model files: everything is learned
//! locally in Rust and stored in `exilekit::store` (`price_models`, per league). Predictions are
//! calibrated in exalted orbs (`log2(max(price, 0.5))` target) and self-validated on a
//! group-stratified holdout split so the model is only used when it genuinely orders items better
//! than chance.
use crate::{
    items::{Item, parse},
    store,
    trade::{history, listings, rules, worth},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

/// Predicted price in exalted below which an item is considered likely cheap.
pub const CHEAP: f64 = 2.0;
/// Scale factor between predicted price and exalted (1.0 because GBDT is calibrated directly in exalted).
pub const PER_PRICE: f64 = 1.0;

/// Minimum total examples required to train a global GBDT model.
const MIN_GLOBAL_EXAMPLES: usize = 40;
/// Minimum per-class examples required to train a dedicated specialist model for that class.
const MIN_CLASS_EXAMPLES: usize = 25;
/// Minimum validation Spearman rank correlation for the model to be trusted.
const MIN_ORDER: f64 = 0.20;
/// Rolling economy window (30 days).
const SEEN_FOR: f64 = 30.0 * 86400.0;
/// Auto-retrain interval when data has grown.
const RETRAIN_AFTER: f64 = 86400.0;
const RETRAIN_GROWTH: f64 = 1.15;
const RETRAIN_DELTA: usize = 50;
/// Lower bound in exalted (matches `worth.rs`).
const FLOOR: f64 = 0.5;
/// Maximum number of recent `learned_listings` to train from.
const MAX_LISTINGS: usize = 6000;
/// Maximum number of modifier features per GBDT model.
const MAX_MOD_FEATURES: usize = 96;
/// Number of leading numeric meta-features before per-mod columns.
const META_FEATURES: usize = 9;
/// GBDT hyperparameters (XGBoost-style L2 + Huber gradient clipping).
const LEARNING_RATE: f64 = 0.08;
const MAX_DEPTH: usize = 4;
const MAX_TREES: usize = 80;
const EARLY_STOP_ROUNDS: usize = 10;
const L2_LAMBDA: f64 = 3.0;
const SPLIT_GAMMA: f64 = 0.05;
const MIN_CHILD_WEIGHT: f64 = 3.0;
const HUBER_DELTA: f64 = 2.5;
const MAX_BINS: usize = 16;

const DOC_NAME: &str = "price_models";

fn now_secs() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// Summary metadata of the trained pure-Rust GBDT models for one league.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelSummary {
    pub league: String,
    pub examples: usize,
    pub classes: usize,
    /// Validation Spearman rank correlation (-1..1, higher is better).
    pub order: f64,
    /// Median multiplicative error on held-out items (e.g. 1.8 means half within x1.8).
    pub half_within: f64,
    pub rmse: f64,
    pub useful: bool,
    pub trained_at: f64,
    pub source_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
enum TreeNode {
    Leaf(f64),
    Split { feature: usize, threshold: f64, left: usize, right: usize },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DecisionTree {
    nodes: Vec<TreeNode>,
}

impl DecisionTree {
    fn predict(&self, features: &[f64]) -> f64 {
        let mut idx = 0;
        loop {
            match self.nodes.get(idx) {
                Some(TreeNode::Leaf(v)) => return *v,
                Some(TreeNode::Split { feature, threshold, left, right }) => {
                    let val = features.get(*feature).copied().unwrap_or(0.0);
                    idx = if val <= *threshold { *left } else { *right };
                }
                None => return 0.0,
            }
        }
    }
}

/// A single trained GBDT ensemble predicting `log2(max(price_ex, 0.5))`.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct GbdtEnsemble {
    base_score: f64,
    learning_rate: f64,
    /// `(mod_template, p95_scale)` for features `[META_FEATURES.. META_FEATURES + mods.len()]`.
    mods: Vec<(String, f64)>,
    trees: Vec<DecisionTree>,
    examples: usize,
    val_order: f64,
    val_half_within: f64,
    val_rmse: f64,
}

impl GbdtEnsemble {
    fn featurize(&self, class_prior: f64, rolls: &[(String, f64)], ilvl: f64, is_rare: f64, is_fractured: f64) -> Vec<f64> {
        let mut f = vec![0.0_f64; META_FEATURES + self.mods.len()];
        let mut mod_map: HashMap<&str, f64> = HashMap::with_capacity(rolls.len());
        let mut total_res = 0.0_f64;
        for (name, val) in rolls {
            *mod_map.entry(name.as_str()).or_insert(0.0) += *val;
            if name == "resistance" || name.contains("chaos resistance") {
                total_res += *val;
            }
        }
        let mut max_norm = 0.0_f64;
        let mut sum_norm = 0.0_f64;
        let mut high_tier = 0.0_f64;
        for (i, (name, scale)) in self.mods.iter().enumerate() {
            if let Some(&v) = mod_map.get(name.as_str()) {
                let norm = (v / scale.max(1e-6)).clamp(-2.0, 2.5);
                f[META_FEATURES + i] = norm;
                let a = norm.abs();
                if a > max_norm {
                    max_norm = a;
                }
                sum_norm += a;
                if a >= 0.75 {
                    high_tier += 1.0;
                }
            }
        }
        f[0] = class_prior;
        f[1] = rolls.len() as f64;
        f[2] = ilvl;
        f[3] = is_rare;
        f[4] = is_fractured;
        f[5] = total_res;
        f[6] = max_norm;
        f[7] = sum_norm;
        f[8] = high_tier;
        f
    }

    fn predict_log2(&self, features: &[f64]) -> f64 {
        let mut pred = self.base_score;
        for tree in &self.trees {
            pred += self.learning_rate * tree.predict(features);
        }
        pred
    }
}

/// Persisted bundle of GBDT models for one league (one global + optional per-class specialists).
#[derive(Debug, Clone, Serialize, Deserialize)]
struct PriceModels {
    summary: ModelSummary,
    class_priors: BTreeMap<String, f64>,
    global_prior: f64,
    global: GbdtEnsemble,
    per_class: BTreeMap<String, GbdtEnsemble>,
}

impl PriceModels {
    fn predict_item(&self, item: &Item) -> Option<f64> {
        if !self.summary.useful || !fits(item) {
            return None;
        }
        let rolls = worth::rolls_of(&history::shape(&item.mods));
        let class_prior = self.class_priors.get(&item.class).copied().unwrap_or(self.global_prior);
        let ilvl = f64::from(item.ilvl);
        let is_rare = if item.rarity == "Rare" { 1.0 } else { 0.0 };
        let is_fractured = if item.fractured.is_empty() { 0.0 } else { 1.0 };

        let ensemble = self.per_class.get(&item.class).filter(|m| m.val_order >= MIN_ORDER).unwrap_or(&self.global);
        let feats = ensemble.featurize(class_prior, &rolls, ilvl, is_rare, is_fractured);
        let log2_price = ensemble.predict_log2(&feats);
        if !log2_price.is_finite() {
            return None;
        }
        Some(log2_price.exp2().max(FLOOR))
    }
}

#[derive(Debug, Clone)]
struct TrainExample {
    class: String,
    rolls: Vec<(String, f64)>,
    ilvl: f64,
    is_rare: f64,
    is_fractured: f64,
    target_log2: f64,
    weight: f64,
    group: String,
}

/// Whether the GBDT price models apply to this item (Rare or Magic gear with modifiers).
pub fn fits(item: &Item) -> bool {
    matches!(item.rarity.as_str(), "Rare" | "Magic") && !item.unidentified && !item.mods.is_empty()
}

fn source_count(data_dir: &Path, league: &str) -> usize {
    let prefix = format!("{league}|");
    let count = |name: &str, pfx: &str| store::entries(data_dir.join(name), pfx).map_or(0, |v| v.len());
    count("price_history", &prefix)
        + count("learned_listings", &prefix)
        + count("market_items", &prefix)
        + count("sales", &prefix)
        + count("combos", &format!("{league}|prices|"))
}

fn collect_examples(data_dir: &Path, league: &str, now: f64) -> Vec<TrainExample> {
    let since = now - SEEN_FOR;
    let mut out = vec![];
    let prefix = format!("{league}|");

    // 1. Real sales (highest weight)
    if let Ok(rows) = store::entries(data_dir.join("sales"), &prefix) {
        for (idx, (_, row)) in rows.into_iter().enumerate() {
            let state = row["state"].as_str().unwrap_or("");
            let got = row["got"].as_f64().filter(|&v| v > 0.0);
            let when = row["sold_at"].as_f64().or_else(|| row["time"].as_f64()).unwrap_or(now);
            if state == "sold"
                && when > since
                && let (Some(price), Some(text)) = (got, row["text"].as_str())
            {
                let item = parse(text);
                if fits(&item) {
                    let rolls = worth::rolls_of(&history::shape(&item.mods));
                    if !rolls.is_empty() {
                        out.push(TrainExample {
                            class: item.class,
                            rolls,
                            ilvl: f64::from(item.ilvl),
                            is_rare: if item.rarity == "Rare" { 1.0 } else { 0.0 },
                            is_fractured: if item.fractured.is_empty() { 0.0 } else { 1.0 },
                            target_log2: price.max(FLOOR).log2(),
                            weight: 1.5,
                            group: format!("sale:{idx}"),
                        });
                    }
                }
            }
        }
    }

    // 2. Searched items (`price_history`)
    if let Ok(rows) = history::rows(data_dir, league) {
        for row in rows.into_iter().filter(|r| r.time > since) {
            if let Some(price) = row.price.typical.filter(|&p| p > 0.0) {
                let rolls = worth::rolls_of(&row.shape);
                if !rolls.is_empty() {
                    out.push(TrainExample {
                        class: row.class,
                        rolls,
                        ilvl: 0.0,
                        is_rare: 1.0,
                        is_fractured: 0.0,
                        target_log2: price.max(FLOOR).log2(),
                        weight: 1.0,
                        group: row.id,
                    });
                }
            }
        }
    }

    // 3. Full near-price trade listings (`market_items`)
    if let Ok(rows) = store::entries(data_dir.join("market_items"), &prefix) {
        for (key, row) in rows {
            let when = row["time"].as_f64().unwrap_or(0.0);
            let price = row["worth"].as_f64().filter(|&p| p > 0.0);
            let class = row["class"].as_str();
            let item_val = &row["item"];
            if when > since
                && let (Some(price), Some(class)) = (price, class)
                && item_val.is_object()
            {
                let rarity = item_val["rarity"].as_str().unwrap_or("Rare");
                if !matches!(rarity, "Rare" | "Magic") || item_val["corrupted"].as_bool() == Some(true) {
                    continue;
                }
                let mods = listings::modifiers(item_val);
                let rolls = worth::rolls_of(&history::shape(&mods));
                if !rolls.is_empty() {
                    let ilvl = item_val["ilvl"].as_f64().unwrap_or(0.0);
                    let fractured = item_val["fracturedMods"].as_array().is_some_and(|a| !a.is_empty());
                    out.push(TrainExample {
                        class: class.to_owned(),
                        rolls,
                        ilvl,
                        is_rare: if rarity == "Rare" { 1.0 } else { 0.0 },
                        is_fractured: if fractured { 1.0 } else { 0.0 },
                        target_log2: price.max(FLOOR).log2(),
                        weight: 0.8,
                        group: format!("mkt:{key}"),
                    });
                }
            }
        }
    }

    // 4. Downloaded listing shapes (`learned_listings`)
    #[derive(Deserialize)]
    struct LearnedListing {
        class: String,
        shape: history::Shape,
        price: f64,
        time: f64,
        of: Option<String>,
    }
    if let Ok(kept) = store::entries(data_dir.join("learned_listings"), &prefix) {
        let mut recent: Vec<(String, LearnedListing)> = kept
            .into_iter()
            .filter_map(|(k, v)| serde_json::from_value::<LearnedListing>(v).ok().map(|l| (k, l)))
            .filter(|(_, l)| l.time > since && l.price > 0.0)
            .collect();
        recent.sort_by(|a, b| a.1.time.total_cmp(&b.1.time));
        let start = recent.len().saturating_sub(MAX_LISTINGS);
        for (k, row) in recent.drain(start..) {
            let rolls = worth::rolls_of(&row.shape);
            if !rolls.is_empty() {
                out.push(TrainExample {
                    class: row.class,
                    rolls,
                    ilvl: 0.0,
                    is_rare: 1.0,
                    is_fractured: 0.0,
                    target_log2: row.price.max(FLOOR).log2(),
                    weight: 0.6,
                    group: row.of.unwrap_or(k),
                });
            }
        }
    }

    // 5. Known modifier combination prices (`combos`)
    if let Ok(kept) = store::entries(data_dir.join("combos"), &format!("{league}|prices|")) {
        for (key, row) in kept {
            let price = row["price"].as_f64().filter(|&p| p > 0.0 && row["time"].as_f64().is_some_and(|t| t > since));
            let mut parts = key.splitn(4, '|').skip(2);
            if let (Some(price), Some(class), Some(needs)) = (price, parts.next(), parts.next().and_then(|m| serde_json::from_str::<Vec<(String, Option<f64>)>>(m).ok()))
            {
                let needs: Vec<(String, f64)> = needs.into_iter().map(|(text, least)| (rules::template(&text), least.unwrap_or(0.0))).collect();
                if !needs.iter().any(|(text, _)| text == "dps" || text == "pdps") {
                    let rolls = worth::rolls_of(&needs);
                    if !rolls.is_empty() {
                        out.push(TrainExample {
                            class: class.to_owned(),
                            rolls,
                            ilvl: 0.0,
                            is_rare: 1.0,
                            is_fractured: 0.0,
                            target_log2: price.max(FLOOR).log2(),
                            weight: 0.4,
                            group: format!("combo:{key}"),
                        });
                    }
                }
            }
        }
    }

    out
}

/// Stable deterministic hash to assign groups to train (80%) vs validation (20%).
fn group_is_val(group: &str) -> bool {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in group.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h.is_multiple_of(5)
}

fn select_mods(examples: &[&TrainExample]) -> Vec<(String, f64)> {
    let mut by_mod: HashMap<&str, Vec<f64>> = HashMap::new();
    for ex in examples {
        for (name, val) in &ex.rolls {
            by_mod.entry(name.as_str()).or_default().push(val.abs());
        }
    }
    let mut ranked: Vec<(&str, usize, f64)> = by_mod
        .into_iter()
        .filter(|(_, vals)| vals.len() >= 2)
        .map(|(name, mut vals)| {
            vals.sort_by(|a, b| a.total_cmp(b));
            let p95 = vals[((vals.len() - 1) * 95) / 100].max(1.0);
            (name, vals.len(), p95)
        })
        .collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    ranked.truncate(MAX_MOD_FEATURES);
    ranked.into_iter().map(|(name, _, p95)| (name.to_owned(), p95)).collect()
}

fn build_thresholds(xs: &[Vec<f64>], n_features: usize) -> Vec<Vec<f64>> {
    let mut out = vec![Vec::new(); n_features];
    for (f, dst) in out.iter_mut().enumerate() {
        let mut vals: Vec<f64> = xs.iter().map(|row| row[f]).filter(|v| v.is_finite()).collect();
        if vals.len() < 2 {
            continue;
        }
        vals.sort_by(|a, b| a.total_cmp(b));
        vals.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        if vals.len() < 2 {
            continue;
        }
        let n_bins = (vals.len() - 1).min(MAX_BINS);
        let mut cuts: Vec<f64> = Vec::with_capacity(n_bins);
        for b in 1..=n_bins {
            let idx = (b * (vals.len() - 1)) / (n_bins + 1);
            let cut = 0.5 * (vals[idx] + vals[idx + 1]);
            if cuts.last().is_none_or(|&prev| (cut - prev).abs() > 1e-9) {
                cuts.push(cut);
            }
        }
        *dst = cuts;
    }
    out
}

fn build_tree(xs: &[Vec<f64>], grads: &[f64], hess: &[f64], indices: &[usize], thresholds: &[Vec<f64>], depth: usize, nodes: &mut Vec<TreeNode>) -> usize {
    let total_g: f64 = indices.iter().map(|&i| grads[i]).sum();
    let total_h: f64 = indices.iter().map(|&i| hess[i]).sum();
    let leaf_val = -total_g / (total_h + L2_LAMBDA);

    if depth >= MAX_DEPTH || indices.len() < 6 || total_h < MIN_CHILD_WEIGHT * 2.0 {
        let id = nodes.len();
        nodes.push(TreeNode::Leaf(leaf_val));
        return id;
    }

    let parent_score = (total_g * total_g) / (total_h + L2_LAMBDA);
    let mut best_gain = SPLIT_GAMMA;
    let mut best_feat = 0usize;
    let mut best_thr = 0.0_f64;
    let mut found = false;

    for (feat, cuts) in thresholds.iter().enumerate() {
        if cuts.is_empty() {
            continue;
        }
        let k = cuts.len() + 1;
        let mut bin_g = vec![0.0_f64; k];
        let mut bin_h = vec![0.0_f64; k];
        for &i in indices {
            let v = xs[i][feat];
            let b = cuts.partition_point(|&c| v > c);
            bin_g[b] += grads[i];
            bin_h[b] += hess[i];
        }
        let mut left_g = 0.0;
        let mut left_h = 0.0;
        for (b, &cut) in cuts.iter().enumerate() {
            left_g += bin_g[b];
            left_h += bin_h[b];
            let right_h = total_h - left_h;
            if left_h < MIN_CHILD_WEIGHT || right_h < MIN_CHILD_WEIGHT {
                continue;
            }
            let right_g = total_g - left_g;
            let gain = 0.5 * ((left_g * left_g) / (left_h + L2_LAMBDA) + (right_g * right_g) / (right_h + L2_LAMBDA) - parent_score);
            if gain > best_gain {
                best_gain = gain;
                best_feat = feat;
                best_thr = cut;
                found = true;
            }
        }
    }

    if !found {
        let id = nodes.len();
        nodes.push(TreeNode::Leaf(leaf_val));
        return id;
    }

    let mut left_idx = Vec::with_capacity(indices.len());
    let mut right_idx = Vec::with_capacity(indices.len());
    for &i in indices {
        if xs[i][best_feat] <= best_thr {
            left_idx.push(i);
        } else {
            right_idx.push(i);
        }
    }
    if left_idx.is_empty() || right_idx.is_empty() {
        let id = nodes.len();
        nodes.push(TreeNode::Leaf(leaf_val));
        return id;
    }

    let my_id = nodes.len();
    nodes.push(TreeNode::Leaf(leaf_val)); // placeholder
    let left_id = build_tree(xs, grads, hess, &left_idx, thresholds, depth + 1, nodes);
    let right_id = build_tree(xs, grads, hess, &right_idx, thresholds, depth + 1, nodes);
    nodes[my_id] = TreeNode::Split { feature: best_feat, threshold: best_thr, left: left_id, right: right_id };
    my_id
}

fn ranks(values: &[f64]) -> Vec<f64> {
    let mut order: Vec<usize> = (0..values.len()).collect();
    order.sort_by(|&a, &b| values[a].total_cmp(&values[b]));
    let mut out = vec![0.0_f64; values.len()];
    let mut i = 0;
    while i < order.len() {
        let mut j = i + 1;
        while j < order.len() && (values[order[j]] - values[order[i]]).abs() < 1e-12 {
            j += 1;
        }
        let avg = 0.5 * ((i + j - 1) as f64);
        for &idx in &order[i..j] {
            out[idx] = avg;
        }
        i = j;
    }
    out
}

fn spearman(actual: &[f64], pred: &[f64]) -> f64 {
    if actual.len() < 3 || actual.len() != pred.len() {
        return 0.0;
    }
    let ra = ranks(actual);
    let rp = ranks(pred);
    let n = ra.len() as f64;
    let ma = ra.iter().sum::<f64>() / n;
    let mp = rp.iter().sum::<f64>() / n;
    let mut num = 0.0;
    let mut da = 0.0;
    let mut dp = 0.0;
    for i in 0..ra.len() {
        let xa = ra[i] - ma;
        let xp = rp[i] - mp;
        num += xa * xp;
        da += xa * xa;
        dp += xp * xp;
    }
    if da <= 1e-12 || dp <= 1e-12 { 0.0 } else { (num / (da * dp).sqrt()).clamp(-1.0, 1.0) }
}

fn eval_metrics(actual: &[f64], pred: &[f64]) -> (f64, f64, f64) {
    if actual.is_empty() {
        return (0.0, 2.0, 0.0);
    }
    let mse = actual.iter().zip(pred.iter()).map(|(a, p)| (a - p) * (a - p)).sum::<f64>() / actual.len() as f64;
    let mut abs_errs: Vec<f64> = actual.iter().zip(pred.iter()).map(|(a, p)| (a - p).abs()).collect();
    abs_errs.sort_by(|a, b| a.total_cmp(b));
    let med = abs_errs[abs_errs.len() / 2];
    (spearman(actual, pred), med.exp2(), mse.sqrt())
}

fn train_ensemble(examples: &[&TrainExample], class_priors: &BTreeMap<String, f64>, global_prior: f64) -> Option<GbdtEnsemble> {
    if examples.len() < 12 {
        return None;
    }
    let mods = select_mods(examples);
    let mut train_idx = vec![];
    let mut val_idx = vec![];
    for (i, ex) in examples.iter().enumerate() {
        if group_is_val(&ex.group) {
            val_idx.push(i);
        } else {
            train_idx.push(i);
        }
    }
    // Guarantee non-empty validation & train splits even on small/single-group synthetic sets
    if val_idx.len() < 4 || train_idx.len() < 8 {
        train_idx.clear();
        val_idx.clear();
        for i in 0..examples.len() {
            if i.is_multiple_of(5) {
                val_idx.push(i);
            } else {
                train_idx.push(i);
            }
        }
    }

    let tmp_model = GbdtEnsemble {
        base_score: 0.0,
        learning_rate: LEARNING_RATE,
        mods: mods.clone(),
        trees: vec![],
        examples: examples.len(),
        val_order: 0.0,
        val_half_within: 2.0,
        val_rmse: 0.0,
    };

    let xs: Vec<Vec<f64>> = examples
        .iter()
        .map(|ex| {
            let prior = class_priors.get(&ex.class).copied().unwrap_or(global_prior);
            tmp_model.featurize(prior, &ex.rolls, ex.ilvl, ex.is_rare, ex.is_fractured)
        })
        .collect();

    let w_sum: f64 = train_idx.iter().map(|&i| examples[i].weight).sum();
    let base_score = train_idx.iter().map(|&i| examples[i].target_log2 * examples[i].weight).sum::<f64>() / w_sum.max(1e-9);

    let train_xs: Vec<Vec<f64>> = train_idx.iter().map(|&i| xs[i].clone()).collect();
    let thresholds = build_thresholds(&train_xs, META_FEATURES + mods.len());

    let mut train_preds = vec![base_score; examples.len()];
    let mut grads = vec![0.0_f64; examples.len()];
    let mut hess = vec![0.0_f64; examples.len()];
    let val_actual: Vec<f64> = val_idx.iter().map(|&i| examples[i].target_log2).collect();

    let mut trees = Vec::with_capacity(MAX_TREES);
    let mut best_rmse = f64::INFINITY;
    let mut best_len = 0usize;
    let mut stale = 0usize;

    for _round in 0..MAX_TREES {
        for &i in &train_idx {
            let diff = train_preds[i] - examples[i].target_log2;
            let g = diff.clamp(-HUBER_DELTA, HUBER_DELTA) * examples[i].weight;
            let h = if diff.abs() <= HUBER_DELTA { examples[i].weight } else { 0.25 * examples[i].weight };
            grads[i] = g;
            hess[i] = h;
        }
        let mut nodes = Vec::with_capacity(31);
        build_tree(&xs, &grads, &hess, &train_idx, &thresholds, 0, &mut nodes);
        let tree = DecisionTree { nodes };
        for i in 0..examples.len() {
            train_preds[i] += LEARNING_RATE * tree.predict(&xs[i]);
        }
        trees.push(tree);

        let val_pred: Vec<f64> = val_idx.iter().map(|&i| train_preds[i]).collect();
        let rmse = (val_actual.iter().zip(val_pred.iter()).map(|(a, p)| (a - p) * (a - p)).sum::<f64>() / val_actual.len().max(1) as f64).sqrt();
        if rmse + 1e-4 < best_rmse {
            best_rmse = rmse;
            best_len = trees.len();
            stale = 0;
        } else {
            stale += 1;
            if stale >= EARLY_STOP_ROUNDS {
                break;
            }
        }
    }

    trees.truncate(best_len.max(1));
    let mut ensemble =
        GbdtEnsemble { base_score, learning_rate: LEARNING_RATE, mods, trees, examples: examples.len(), val_order: 0.0, val_half_within: 2.0, val_rmse: 0.0 };

    let val_pred: Vec<f64> = val_idx.iter().map(|&i| ensemble.predict_log2(&xs[i])).collect();
    let (val_order, val_half_within, val_rmse) = eval_metrics(&val_actual, &val_pred);
    ensemble.val_order = (val_order * 100.0).round() / 100.0;
    ensemble.val_half_within = (val_half_within * 10.0).round() / 10.0;
    ensemble.val_rmse = (val_rmse * 1000.0).round() / 1000.0;

    Some(ensemble)
}

fn load_models(data_dir: &Path, league: &str) -> Option<PriceModels> {
    let all = store::load(data_dir.join(DOC_NAME)).ok()?;
    serde_json::from_value(all.get(league)?.clone()).ok()
}

fn save_models(data_dir: &Path, league: &str, models: &PriceModels) -> Result<(), String> {
    let file = data_dir.join(DOC_NAME);
    store::transaction(&file, || {
        let mut all = store::load(&file)?;
        if !all.is_object() {
            all = json!({});
        }
        all[league] = serde_json::to_value(models).unwrap_or(Value::Null);
        store::save(&file, &all)
    })
    .map_err(|e| e.to_string())
}

/// Summary of the currently trained pure-Rust GBDT models for `league`, if any.
pub fn ready(data_dir: &Path, league: &str) -> Option<ModelSummary> {
    load_models(data_dir, league).map(|m| m.summary)
}

/// Train (or retrain) the pure-Rust GBDT price models for `league` from `data/exilekit.db` and persist them.
pub fn train(data_dir: &Path, league: &str) -> Result<ModelSummary, String> {
    let now = now_secs();
    let examples = collect_examples(data_dir, league, now);
    if examples.len() < MIN_GLOBAL_EXAMPLES {
        return Err(format!(
            "Not enough priced items in {league} yet ({} found, need at least {MIN_GLOBAL_EXAMPLES}). Price a stash tab first and the models will train automatically.",
            examples.len()
        ));
    }
    let w_total: f64 = examples.iter().map(|e| e.weight).sum();
    let global_prior = examples.iter().map(|e| e.target_log2 * e.weight).sum::<f64>() / w_total.max(1e-9);

    // Empirical-Bayes smoothed per-class prior
    let mut by_class: BTreeMap<String, Vec<&TrainExample>> = BTreeMap::new();
    for ex in &examples {
        by_class.entry(ex.class.clone()).or_default().push(ex);
    }
    let mut class_priors = BTreeMap::new();
    for (cls, list) in &by_class {
        let cw: f64 = list.iter().map(|e| e.weight).sum();
        let csum: f64 = list.iter().map(|e| e.target_log2 * e.weight).sum();
        class_priors.insert(cls.clone(), (csum + 5.0 * global_prior) / (cw + 5.0));
    }

    let all_refs: Vec<&TrainExample> = examples.iter().collect();
    let global = train_ensemble(&all_refs, &class_priors, global_prior).ok_or_else(|| "could not train global GBDT model".to_owned())?;

    let mut per_class = BTreeMap::new();
    for (cls, list) in &by_class {
        if list.len() >= MIN_CLASS_EXAMPLES
            && let Some(model) = train_ensemble(list, &class_priors, global_prior)
            && model.val_order >= MIN_ORDER
        {
            per_class.insert(cls.clone(), model);
        }
    }

    let useful = global.val_order >= MIN_ORDER || !per_class.is_empty();
    let summary = ModelSummary {
        league: league.to_owned(),
        examples: examples.len(),
        classes: per_class.len(),
        order: global.val_order,
        half_within: global.val_half_within,
        rmse: global.val_rmse,
        useful,
        trained_at: now,
        source_count: source_count(data_dir, league),
    };
    let bundle = PriceModels { summary: summary.clone(), class_priors, global_prior, global, per_class };
    save_models(data_dir, league, &bundle)?;
    Ok(summary)
}

fn ensure_fresh(data_dir: &Path, league: &str) -> Option<PriceModels> {
    let now = now_secs();
    let cur_count = source_count(data_dir, league);
    if let Some(kept) = load_models(data_dir, league) {
        let age = (now - kept.summary.trained_at).max(0.0);
        let prev = kept.summary.source_count;
        let grown = cur_count >= prev + RETRAIN_DELTA && (cur_count as f64) >= (prev.max(1) as f64) * RETRAIN_GROWTH;
        if !grown && age < RETRAIN_AFTER {
            return Some(kept);
        }
        if cur_count < MIN_GLOBAL_EXAMPLES {
            return Some(kept);
        }
    } else if cur_count < MIN_GLOBAL_EXAMPLES {
        return None;
    }
    let _ = train(data_dir, league);
    load_models(data_dir, league)
}

/// Predict exalted prices for a batch of items using the pure-Rust GBDT models.
/// Retrains automatically in milliseconds when enough new prices have accumulated in `data/exilekit.db`.
pub fn of(data_dir: &Path, items: &[Item], league: &str) -> (HashMap<usize, f64>, Option<String>) {
    let Some(models) = ensure_fresh(data_dir, league) else {
        return (HashMap::new(), None);
    };
    if !models.summary.useful {
        return (HashMap::new(), None);
    }
    let mut out = HashMap::new();
    for (idx, item) in items.iter().enumerate() {
        if let Some(price) = models.predict_item(item) {
            out.insert(idx, price);
        }
    }
    (out, None)
}

/// Predict the price of a single item in exalted orbs, if trained models exist for `league`.
pub fn predict_one(data_dir: &Path, item: &Item, league: &str) -> Option<f64> {
    let models = ensure_fresh(data_dir, league)?;
    models.predict_item(item)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Put;
    use serde_json::Map;
    use tempfile::tempdir;

    #[test]
    fn gbdt_learns_price_ordering_and_synergy_from_store() {
        let dir = tempdir().unwrap();
        let data = dir.path();
        let now = now_secs();
        let mut rows = Map::new();

        // Generate 120 synthetic Rare Rings where Life + Resistance together fetch much higher prices
        for i in 0..120usize {
            let life = 20.0 + ((i * 7) % 80) as f64;
            let res = 10.0 + ((i * 11) % 70) as f64;
            let rarity_mod = ((i * 5) % 30) as f64;
            let price = 1.0 + 0.08 * life + 0.1 * res + if life > 70.0 && res > 50.0 { 45.0 } else { 0.0 } + 0.02 * rarity_mod;
            rows.insert(
                format!("Test|ring_{i}"),
                json!({
                    "class": "Rings",
                    "shape": [
                        ["+# to maximum life", life],
                        ["+#% to cold resistance", res],
                        ["#% increased rarity of items found", rarity_mod]
                    ],
                    "price": price,
                    "time": now - 100.0,
                    "of": format!("g_{i}")
                }),
            );
        }
        store::put(data.join("learned_listings"), &rows, Put::default()).unwrap();

        let summary = train(data, "Test").expect("train should succeed");
        assert_eq!(summary.examples, 120);
        assert!(summary.useful, "model should be useful: {summary:?}");
        assert!(summary.order > 0.7, "validation Spearman order too low: {}", summary.order);
        assert!(summary.half_within < 1.8, "median multiplicative error too high: {}", summary.half_within);

        let good_ring = parse(
            "Item Class: Rings\nRarity: Rare\nGood Band\nRuby Ring\n--------\nItem Level: 82\n--------\n+92 to maximum Life\n+68% to Cold Resistance\n22% increased Rarity of Items found",
        );
        let weak_ring = parse("Item Class: Rings\nRarity: Rare\nWeak Band\nRuby Ring\n--------\nItem Level: 82\n--------\n+22 to maximum Life\n+12% to Cold Resistance");
        let unique_ring = parse("Item Class: Rings\nRarity: Unique\nVentor's Gamble\nGold Ring\n--------\n+40 to maximum Life");

        assert!(fits(&good_ring));
        assert!(!fits(&unique_ring));

        let (preds, err) = of(data, &[good_ring, weak_ring, unique_ring], "Test");
        assert!(err.is_none());
        let p_good = preds[&0];
        let p_weak = preds[&1];
        assert!(!preds.contains_key(&2));
        assert!(p_good > p_weak * 2.5, "expected good ring ({p_good:.1} ex) >> weak ring ({p_weak:.1} ex)");
        assert!(ready(data, "Test").is_some());
    }
}
