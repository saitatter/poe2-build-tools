// SPDX-License-Identifier: AGPL-3.0-only
//! Rules learned from what was really sold: which items go for more or less than similar ones are listed for, and which do not sell.
//!
//! They are worked out again from the ledger every time, greedily: the condition (kind, rarity, price range or modifier, or two of them)
//! whose sales differ most from all the others becomes a rule, its sales are set aside, and the next one is looked for. With few sales a
//! rule is a hint, not a fact: every rule says how many sales it rests on.
use super::sales::Row;
use crate::util::median;
use regex::Regex;
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    sync::LazyLock,
};

/// Sales or listings a rule needs.
pub const LEAST: usize = 3;
/// How far from the rest (as a ratio) a group must be.
const DIFFERENT: f64 = 0.2;
/// The part of its sales that must differ in the same direction.
const AGREE: f64 = 2.0 / 3.0;
/// A listing this old counts as not sold.
const STALE: f64 = 7.0 * 86400.0;
const MOST: usize = 8;

static RANGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(-?[\d.]+--?[\d.]+\)").unwrap());
static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"-?\d+(?:\.\d+)?").unwrap());

/// A modifier without the ranges of an advanced copy.
pub(super) fn without_ranges(text: &str) -> String {
    RANGE.replace_all(text, "").into_owned()
}

/// A modifier without its numbers: "+32(30-35) to maximum Life" -> "+# to maximum life".
pub fn template(text: &str) -> String {
    NUMBER.replace_all(&without_ranges(text), "#").to_lowercase().trim().to_owned()
}

/// (kind, value): ("class", "Rings"), ("mod", "+# to spirit")...
pub type Condition = (String, String);

#[derive(Debug, Clone, PartialEq)]
pub enum What {
    /// factor: what they brought, as a share of the estimate.
    Price {
        factor: f64,
        sales: usize,
    },
    Unsold {
        unsold: usize,
        of: usize,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub when: Vec<Condition>,
    pub what: What,
}

/// What is true of a row.
fn conditions(row: &Row) -> BTreeSet<Condition> {
    let price = row.guess.filter(|&g| g != 0.0).map_or("", |g| {
        if g < 10.0 {
            "under 10 ex"
        } else if g < 100.0 {
            "10 to 100 ex"
        } else {
            "over 100 ex"
        }
    });
    let single = [("class", row.class.as_str()), ("rarity", row.rarity.as_str()), ("price", price), ("corrupted", if row.corrupted { "yes" } else { "" })];
    let single = single.into_iter().map(|(kind, value)| (kind.to_owned(), value.to_owned()));
    single.chain(row.mods.iter().map(|text| ("mod".to_owned(), template(text)))).filter(|(_, value)| !value.is_empty()).collect()
}

fn words(when: &[Condition]) -> String {
    let mut when = when.to_vec();
    when.sort();
    let say = |(kind, value): &Condition| match kind.as_str() {
        "rarity" => format!("{value} items"),
        "price" => format!("estimated {value}"),
        "corrupted" => "corrupted".into(),
        "mod" => format!("with \"{value}\""),
        _ => value.clone(),
    };
    when.iter().map(say).collect::<Vec<_>>().join(", ")
}

/// {condition or pair of conditions: the rows that have it}
fn groups(rows: &[&Row], left: &[usize]) -> BTreeMap<Vec<Condition>, Vec<usize>> {
    let mut found: BTreeMap<_, Vec<usize>> = BTreeMap::new();
    for &n in left {
        let all: Vec<Condition> = conditions(rows[n]).into_iter().collect();
        for (at, first) in all.iter().enumerate() {
            found.entry(vec![first.clone()]).or_default().push(n);
            for second in all[at + 1..].iter().filter(|second| first.0 != second.0 || first.0 == "mod") {
                found.entry(vec![first.clone(), second.clone()]).or_default().push(n);
            }
        }
    }
    found
}

/// judge(group, rest) gives (score, rule). The best one is taken and its rows are set aside, again and again.
fn greedy(rows: &[&Row], judge: impl Fn(&[&Row], &[&Row]) -> Option<(f64, What)>) -> Vec<Rule> {
    let (mut left, mut rules): (Vec<usize>, Vec<Rule>) = ((0..rows.len()).collect(), vec![]);
    while left.len() >= LEAST && rules.len() < MOST {
        let mut best: Option<(f64, Rule, HashSet<usize>)> = None;
        for (when, group) in groups(rows, &left).into_iter().filter(|(_, group)| group.len() >= LEAST) {
            let inside: HashSet<usize> = group.iter().copied().collect();
            let (own, rest): (Vec<usize>, Vec<usize>) = (0..rows.len()).partition(|n| inside.contains(n));
            let of = |ids: &[usize]| ids.iter().map(|&n| rows[n]).collect::<Vec<_>>();
            if let Some((score, what)) = judge(&of(&own), &of(&rest)) {
                // the simpler condition wins a tie
                if best.as_ref().is_none_or(|(most, rule, _)| score > *most || score == *most && when.len() < rule.when.len()) {
                    best = Some((score, Rule { when, what }, inside));
                }
            }
        }
        let Some((_, rule, inside)) = best else { break };
        rules.push(rule);
        left.retain(|n| !inside.contains(n));
    }
    rules
}

/// What sold for more or less than the estimate.
pub fn price_rules(rows: &[Row]) -> Vec<Rule> {
    let ratio = |row: &Row| Some((row.got.filter(|&g| g > 0.0)? / row.guess.filter(|&g| g > 0.0)?).ln());
    let sold: Vec<&Row> = rows.iter().filter(|r| r.state == "sold" && ratio(r).is_some()).collect();
    greedy(&sold, |group, rest| {
        let all = |rows: &[&Row]| rows.iter().filter_map(|row| ratio(row)).collect::<Vec<f64>>();
        let (usual, middle) = (median(all(rest)).unwrap_or(0.0), median(all(group))?);
        let away = middle - usual;
        let agree = all(group).iter().filter(|r| (*r - usual) * away > 0.0).count();
        // a rule has to correct the estimate: a group that sells for what it says is not worth telling
        if (middle.exp() - 1.0).abs() < DIFFERENT || (away.exp() - 1.0).abs() < DIFFERENT || (agree as f64) < AGREE * group.len() as f64 {
            return None;
        }
        Some((away.abs() * (group.len() as f64).sqrt(), What::Price { factor: middle.exp(), sales: group.len() }))
    })
}

/// Groups that mostly stay unsold, more often than the rest.
pub fn unsold_rules(rows: &[Row], now: f64) -> Vec<Rule> {
    let failed = |row: &Row| row.state == "withdrawn" || row.state == "listed" && now - row.since > STALE;
    // what the program took for taken back says nothing about the price: it may have been moved or worn
    let decided: Vec<&Row> = rows.iter().filter(|r| (r.state == "sold" || failed(r)) && !r.auto).collect();
    greedy(&decided, |group, rest| {
        let unsold = |rows: &[&Row]| rows.iter().filter(|r| failed(r)).count();
        let share = |rows: &[&Row]| unsold(rows) as f64 / rows.len().max(1) as f64;
        let (own, usual) = (share(group), share(rest));
        (own >= 0.75 && own - usual >= 0.25).then(|| ((own - usual) * (group.len() as f64).sqrt(), What::Unsold { unsold: unsold(group), of: group.len() }))
    })
}

pub fn infer(rows: &[Row], now: f64) -> Vec<Rule> {
    [price_rules(rows), unsold_rules(rows, now)].concat()
}

pub fn say(rule: &Rule) -> String {
    match rule.what {
        What::Price { factor, sales } => format!("{}: sold for {:.0}% of the estimate ({sales} sales)", words(&rule.when), factor * 100.0),
        What::Unsold { unsold, of } => format!("{}: {unsold} of {of} did not sell", words(&rule.when)),
    }
}

/// The rules that hold for a row; of the price rules only the first, which is the strongest.
pub fn matching<'a>(rules: &'a [Rule], row: &Row) -> Vec<&'a Rule> {
    let own = conditions(row);
    let (price, unsold): (Vec<_>, Vec<_>) = rules.iter().filter(|r| r.when.iter().all(|c| own.contains(c))).partition(|r| matches!(r.what, What::Price { .. }));
    price.into_iter().take(1).chain(unsold).collect()
}
