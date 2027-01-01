// SPDX-License-Identifier: AGPL-3.0-only
//! Items compared the way they would end up: with quality, catalysts, the best augments, an instilled notable and runeforging, whatever pays for
//! itself. The worn item gets the same, or an upgrade would look bigger than it is. What only may happen (a bone, reforging) is given as odds.
use super::{
    Market, item_link,
    listings::{drawbacks, pob_text},
};
use crate::{
    character::instills,
    config::Settings,
    crafting::{study, worn},
    measure::{Numbers, TempTextFile, boss, cautions, gains, measure_items, problems},
    pob_engine::Runner,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

/// Exalted that one point of score is worth, as in what_next.
pub const POINT: f64 = 60.0;
/// Listings that are finished per slot.
const MOST: usize = 10;
/// Exalted at most for finishing one item, unless the budget is large.
const SPEND: f64 = 200.0;
/// Instilled notables tried on each amulet.
const NOTABLES: usize = 6;
/// Offers of which the odds are worked out.
const CHANCES: usize = 2;

type Results = HashMap<(usize, String), Numbers>;
/// (the listing, its price in exalted, the runes that were put in for the comparison)
type Owner = (Value, f64, String);

/// An item after everything that surely pays for itself.
#[derive(Debug, Clone, Default)]
pub struct Finished {
    pub spent: f64,
    pub done: Vec<String>,
    pub text: String,
}

/// Places in owners (from 1) of the listings to finish: the best as they are, with a lost resistance or attribute counted lightly, because an
/// augment may bring it back; half of the places go to what is good for its price.
pub fn promising(results: &Results, owners: &[Owner], slot: &str, limit: usize, ehp_weight: f64) -> Vec<usize> {
    let Some(old) = results.get(&(0, slot.to_owned())) else { return vec![] };
    let mut seen: Vec<(usize, f64, f64)> = vec![];
    for ((index, place), new) in results {
        if *index == 0 || place != slot {
            continue;
        }
        let (entry, price, runes) = &owners[index - 1];
        if runes.is_empty() && drawbacks(&entry["item"]).is_empty() {
            let lost: f64 =
                [(old.fire, new.fire), (old.cold, new.cold), (old.lightning, new.lightning), (new.short, old.short)].iter().map(|(a, b)| (a - b).max(0.0)).sum();
            seen.push((*index, gains(new, old, ehp_weight).2 - 0.2 * lost, *price));
        }
    }
    let by = |key: fn(&(usize, f64, f64)) -> f64| {
        let mut order = seen.clone();
        order.sort_by(|a, b| key(b).total_cmp(&key(a)).then(a.0.cmp(&b.0)));
        order.into_iter().map(|row| row.0).collect::<Vec<_>>()
    };
    let mut chosen: Vec<usize> = by(|row| row.1).into_iter().take(limit - limit / 2).collect();
    for index in by(|row| row.1 - row.2 / POINT) {
        if chosen.len() < limit && !chosen.contains(&index) {
            chosen.push(index);
        }
    }
    chosen
}

/// {notable: exalted}: the ones that give most on this build after their price, and the one that is instilled now.
pub fn notables(engine: &mut dyn Runner, xml: &[u8], known: &HashMap<String, f64>, settings: &Settings) -> Result<HashMap<String, f64>, String> {
    let (now, rows) = instills::rank(engine, xml, "", "", Some(known), Some(SPEND), settings)?;
    let mut priced: Vec<(f64, String, f64)> = vec![];
    for row in rows.into_iter().filter(|row| row.short <= 0) {
        if let Some(price) = instills::cost(&row.recipe, known) {
            let damage = row.damage.iter().sum::<f64>() / row.damage.len().max(1) as f64;
            priced.push((damage + settings.ehp_weight * row.ehp - price / POINT, row.name, price));
        }
    }
    priced.sort_by(|a, b| b.0.total_cmp(&a.0));
    Ok(priced.into_iter().enumerate().filter(|(n, row)| *n < NOTABLES || row.1 == now).map(|(_, (_, name, price))| (name, price)).collect())
}

/// What finish.lua answers: {number of the item, 0 for the worn one: its final form}.
pub fn read_finished(answer: &str) -> BTreeMap<usize, Finished> {
    let read = |line: &str| {
        let parts: Vec<&str> = line.splitn(5, '\t').collect();
        let ["final", number, spent, done, text] = parts[..] else { return None };
        let done = done.split("; ").filter(|step| !step.is_empty()).map(str::to_owned).collect();
        Some((number.parse().ok()?, Finished { spent: spent.parse().ok()?, done, text: text.replace('\x1f', "\n") }))
    };
    answer.lines().filter_map(read).collect()
}

/// The final form of the texts in one slot; 0 is the worn item. wanted: {notable to instil: exalted}
pub fn finished(
    engine: &mut dyn Runner,
    xml: &[u8],
    slot: &str,
    texts: &[String],
    known: &HashMap<String, f64>,
    spend: f64,
    wanted: &HashMap<String, f64>,
    settings: &Settings,
) -> Result<BTreeMap<usize, Finished>, String> {
    let list = |prices: &HashMap<String, f64>| {
        let mut lines: Vec<String> = prices.iter().map(|(name, price)| format!("{name}\t{price:.4}")).collect();
        lines.sort(); // the same question has the same answer file
        TempTextFile::write(&[lines.join("\n")]).map_err(|e| e.to_string())
    };
    let items = TempTextFile::write(texts).map_err(|e| e.to_string())?;
    let (prices, notables) = (list(known)?, list(wanted)?);
    let (items, prices, notables) = (items.slash(), prices.slash(), notables.slash());
    let (most, point, weight) = (spend.to_string(), POINT.to_string(), settings.ehp_weight.to_string());
    let skill = settings.skills.first().map_or("", String::as_str);
    let asked = [("slot", slot), ("items", &items), ("prices", &prices), ("notables", &notables), ("most", &most), ("point", &point), ("weight", &weight)];
    Ok(read_finished(&engine.run("finish.lua", xml, &boss(skill, &settings.disabled_skills, &asked))?))
}

/// What a bone or the bench may still do to each item; None when nothing is worth a try.
fn odds(
    engine: &mut dyn Runner,
    xml: &[u8],
    market: &mut Market,
    known: &HashMap<String, f64>,
    slot: &str,
    texts: &[String],
    settings: &Settings,
) -> Result<Vec<Option<String>>, String> {
    let plain = worn::plain_texts(engine, xml, texts)?;
    let mut found = vec![];
    for number in 1..=texts.len() {
        let text = plain.get(&number).map_or("", |text| text.trim_end());
        let item = if text.is_empty() || text.ends_with("Corrupted") { None } else { study(engine, xml, market, text, slot, "", "", settings).ok() };
        let rows = item.map_or(vec![], |item| worn::judge(slot, &mut worn::steps_of(item, known, settings), known));
        let good: Vec<String> = rows
            .iter()
            .filter(|row| worn::worthwhile(row))
            .map(|row| {
                let price = row.price.map_or("price unknown".into(), |price| format!("~{price:.0} ex"));
                format!("{} {}: better {:.0}%, worse {:.0}%, average {:+.1}, {price}", row.way, row.takes, row.better * 100.0, row.worse * 100.0, row.mean)
            })
            .collect();
        found.push((!good.is_empty()).then(|| good.join("; ")));
    }
    Ok(found)
}

/// (the worn item in its final form, the offers best first). Scores are against the finished worn item.
pub fn compare(
    engine: &mut dyn Runner,
    xml: &[u8],
    slot: &str,
    results: &Results,
    owners: &[Owner],
    known: &HashMap<String, f64>,
    budget: f64,
    wanted: &HashMap<String, f64>,
    settings: &Settings,
) -> Result<Option<(ComparedRow, Vec<ComparedRow>)>, String> {
    let weight = settings.ehp_weight;
    let chosen = promising(results, owners, slot, MOST, weight);
    let texts: Vec<String> = chosen.iter().map(|&index| pob_text(&owners[index - 1].0["item"], true)).collect();
    let mut done = finished(engine, xml, slot, &texts, known, SPEND.max(budget / 5.0), wanted, settings)?;
    let Some(mine) = done.remove(&0) else { return Ok(None) };
    let order: Vec<(usize, Finished)> = done.into_iter().filter(|(number, _)| (1..=chosen.len()).contains(number)).collect();
    let finals: Vec<String> = std::iter::once(&mine).chain(order.iter().map(|(_, item)| item)).map(|item| item.text.clone()).collect();
    let (measured, _) = measure_items(engine, xml, &finals, slot, &settings.skills, &settings.disabled_skills)?;
    let at = |number: usize| measured.get(&(number, slot.to_owned()));
    let (Some(old), Some(start)) = (results.get(&(0, slot.to_owned())), at(1)) else { return Ok(None) };
    let mut rows = vec![];
    for (place, (number, item)) in order.into_iter().enumerate() {
        let Some(new) = at(place + 2) else { continue };
        let index = chosen[number - 1];
        let (entry, price, _) = &owners[index - 1];
        let (dps, ehp, score) = gains(new, start, weight);
        rows.push(ComparedRow {
            score,
            total: price + item.spent,
            price: *price,
            spent: item.spent,
            plain: gains(&results[&(index, slot.to_owned())], old, weight).2,
            dps,
            ehp,
            done: item.done,
            broken: problems(new, old),
            cautions: cautions(new, start),
            entry: entry.clone(),
            text: item.text,
        });
    }
    rows.sort_by(|a, b| a.broken.is_empty().cmp(&b.broken.is_empty()).reverse().then((b.score - b.total / POINT).total_cmp(&(a.score - a.total / POINT))));
    let (dps, ehp, score) = gains(start, old, weight);
    Ok(Some((ComparedRow { score, spent: mine.spent, dps, ehp, done: mine.done, text: mine.text, ..ComparedRow::default() }, rows)))
}

fn steps_taken(done: &[String], nothing: &str) -> String {
    if done.is_empty() { nothing.into() } else { done.join("; ") }
}

/// The name and the base of a listing.
fn called(entry: &Value) -> String {
    let item = &entry["item"];
    format!("{}, {}", item["name"].as_str().filter(|name| !name.is_empty()).unwrap_or("-"), item["typeLine"].as_str().unwrap_or(""))
}

/// Report lines for one slot.
pub fn report(
    engine: &mut dyn Runner,
    xml: &[u8],
    market: &mut Market,
    slot: &str,
    results: &Results,
    owners: &[Owner],
    known: &HashMap<String, f64>,
    budget: f64,
    wanted: &HashMap<String, f64>,
    settings: &Settings,
) -> Result<Vec<String>, String> {
    let Some((mine, rows)) = compare(engine, xml, slot, results, owners, known, budget, wanted, settings)? else { return Ok(vec![]) };
    let mut lines = vec![
        format!("\n#### {slot} IN FINAL FORM: every item with the sure improvements that pay for themselves, the worn one too"),
        format!("Worn item finished: score {:+.1} for ~{:.0} ex ({})", mine.score, mine.spent, steps_taken(&mine.done, "nothing left to do")),
    ];
    let (shown, almost) = (pick(&rows, budget, 4), repairs(market, &nearly(&rows, budget, 2)));
    if shown.is_empty() {
        let closest = rows.iter().find(|row| row.broken.is_empty()).map_or(String::new(), |row| format!(" (closest {:+.1})", row.score));
        let advice = if almost.is_empty() { ": improve the worn item instead." } else { "." };
        lines.push(format!("Nothing that can be worn at once beats it within {budget:.0} ex{closest}{advice}"));
    }
    let first: Vec<String> = shown.iter().take(CHANCES).map(|row| row.text.clone()).collect();
    // without the odds the comparison is still good
    let more = if first.is_empty() { vec![] } else { odds(engine, xml, market, known, slot, &first, settings).unwrap_or_default() };
    for (number, row) in shown.iter().enumerate() {
        let damage: Vec<String> = settings.skills.iter().zip(&row.dps).map(|(skill, dps)| format!("{skill} {dps:+.1}%")).collect();
        lines.push(format!(
            "  {:+.1} against the finished worn item (as sold {:+.1}) | {}, EHP {:+.1}% | ~{:.0} ex + ~{:.0} ex = ~{:.0} ex | {}",
            row.score,
            row.plain,
            damage.join(", "),
            row.ehp,
            row.price,
            row.spent,
            row.total,
            called(&row.entry)
        ));
        lines.push(format!("      do: {}", steps_taken(&row.done, "nothing")));
        lines.extend(row.cautions.iter().map(|text| format!("      CAREFUL: {text}")));
        if let Some(Some(text)) = more.get(number) {
            lines.push(format!("      may also help (a gamble, not counted): {text}"));
        }
        lines.push(format!("      {}", item_link(market, &row.entry)));
    }
    lines.extend(almost);
    Ok(lines)
}

#[derive(Debug, Clone, Default)]
pub struct ComparedRow {
    pub score: f64,
    pub total: f64,
    pub price: f64,
    pub spent: f64,
    pub plain: f64,
    pub dps: Vec<f64>,
    pub ehp: f64,
    pub done: Vec<String>,
    pub broken: Vec<String>,
    pub cautions: Vec<String>,
    pub entry: Value,
    pub text: String,
}

/// Whole items within budget that beat the finished worn one, best after price, then the strongest.
pub fn pick(rows: &[ComparedRow], budget: f64, most: usize) -> Vec<ComparedRow> {
    let fits: Vec<&ComparedRow> = rows.iter().filter(|r| r.broken.is_empty() && r.total <= budget && r.score >= 1.0).collect();
    let mut shown: Vec<ComparedRow> = fits.iter().take(most.saturating_sub(1)).map(|r| (*r).clone()).collect();
    if let Some(&strongest) = fits.iter().max_by(|a, b| a.score.total_cmp(&b.score))
        && !shown.iter().any(|s| (s.score - strongest.score).abs() < 1e-12 && (s.total - strongest.total).abs() < 1e-12)
    {
        shown.push(strongest.clone());
    }
    shown
}

/// Items that lose a requirement and are still clearly better than everything offered.
pub fn nearly(rows: &[ComparedRow], budget: f64, most: usize) -> Vec<ComparedRow> {
    let best = rows.iter().filter(|r| r.broken.is_empty() && r.total <= budget).map(|r| r.score).fold(0.0_f64, f64::max);
    let mut found: Vec<ComparedRow> = rows.iter().filter(|r| !r.broken.is_empty() && r.total <= budget && r.score >= best.max(0.0) + 2.0).cloned().collect();
    found.sort_by(|a, b| b.score.total_cmp(&a.score));
    found.truncate(most);
    found
}

pub fn repairs(market: &Market, rows: &[ComparedRow]) -> Vec<String> {
    if rows.is_empty() {
        return vec![];
    }
    let mut lines = vec!["Better, but something has to be repaired first (fix_requirements shows which attribute points of the tree can change):".into()];
    for row in rows {
        lines.push(format!("  {:+.1} against the finished worn item | ~{:.0} ex in total | {} | {}", row.score, row.total, called(&row.entry), row.broken.join(", ")));
        lines.push(format!("      do: {}", steps_taken(&row.done, "nothing")));
        lines.push(format!("      {}", item_link(market, &row.entry)));
    }
    lines
}
