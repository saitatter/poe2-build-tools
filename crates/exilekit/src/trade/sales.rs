// SPDX-License-Identifier: AGPL-3.0-only
//! What was listed and what it really sold for, so that the income of a plan is not a guess.
//!
//! The triage adds every item whose copied text has a price note ("Note: ~price 2 chaos"). Everything stays in the database; the sales are
//! what the user reports, nothing is read from the account. A row keeps the whole item: its text, what the trade site sent for it ("item")
//! and every modifier with its side, tier and range ("affixes"). Every own item that is read is kept too, since only the listings have the
//! tiers and they are gone once the item is sold.
use super::{Clock, Error, Market, Result, history, market::hash, rules};
use crate::{
    affixes,
    items::{Item, bare, parse},
    store::{self, Put},
    util::{general, median},
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock},
    time::{SystemTime, UNIX_EPOCH},
};

static PRICE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:~(?:price|b/o) )?\s*(\d+(?:\.\d+)?)(?:/(\d+))?\s*([a-z][a-z' -]*)$").unwrap());

/// Share of the asking price a seller gets, as long as too few sales are known: a guess.
pub const USUAL: f64 = 0.8;
/// Sales needed to replace it, and how many of the newest ones count.
const LEAST: usize = 5;
const LAST: usize = 20;
const DAY: f64 = 86400.0;

/// What knows how many exalted one of a currency is worth: a market, or the rates of the last pricing, which ask nobody.
pub trait Rates {
    fn exalted(&mut self, currency: &str) -> Result<Option<f64>>;
}

impl Rates for Market {
    fn exalted(&mut self, currency: &str) -> Result<Option<f64>> {
        self.rate(currency)
    }
}

impl Rates for BTreeMap<String, f64> {
    fn exalted(&mut self, currency: &str) -> Result<Option<f64>> {
        Ok(if currency == "exalted" { Some(1.0) } else { self.get(currency).copied() })
    }
}

/// An item in the ledger. Prices are in exalted.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Row {
    /// Its place in the database, empty for a new one.
    #[serde(skip)]
    pub key: String,
    pub id: String,
    pub title: String,
    pub class: String,
    pub rarity: String,
    pub mods: Vec<String>,
    /// "listed", "sold" or "withdrawn"
    pub state: String,
    pub ilvl: u32,
    /// As the game writes it, without the price note.
    pub text: String,
    pub since: f64,
    /// When it was last seen in a list.
    pub seen: f64,
    /// What similar ones were listed for.
    pub guess: Option<f64>,
    pub asked: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub got: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended: Option<f64>,
    pub corrupted: bool,
    /// The program took it for taken back.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub auto: bool,
    /// Everything else that is kept of it.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// "2 chaos", "1.5 div" or "~price 2 chaos" in exalted, or None when it is not a price.
pub fn in_exalted(rates: &mut dyn Rates, text: &str) -> Result<Option<f64>> {
    let text = text.trim().to_lowercase();
    let Some(found) = PRICE.captures(&text) else { return Ok(None) };
    let currency = match found[3].trim() {
        "ex" | "exalts" | "exalted orb" => "exalted",
        "div" | "divines" | "divine orb" => "divine",
        "chaos orb" => "chaos",
        other => other,
    };
    let number = |n: usize, usual: f64| found.get(n).and_then(|m| m.as_str().parse().ok()).unwrap_or(usual);
    let each = number(1, 0.0) / number(2, 1.0);
    Ok(rates.exalted(currency)?.filter(|&rate| rate != 0.0 && each.is_finite()).map(|rate| each * rate))
}

/// The same item gives the same id in a scan, a copy and the ledger.
pub fn identity(item: &Item) -> String {
    let parts = [item.class.clone(), item.title.clone(), item.ilvl.to_string()];
    hash(&parts.iter().chain(&item.mods).map(String::as_str).collect::<Vec<_>>().join("|"))
}

/// The rows of a league, the oldest first. data: the folder with the database.
pub fn rows_of(data: &Path, league: &str) -> store::Result<Vec<Row>> {
    let found = store::entries(data.join("sales"), &format!("{league}|"))?;
    Ok(found.into_iter().filter_map(|(key, row)| Some(Row { key, ..serde_json::from_value(row).ok()? })).collect())
}

/// found: [(text of an own item, the item as the trade site sent it)]
pub fn keep_items(data: &Path, league: &str, found: &[(String, Value)]) -> store::Result<()> {
    let items: Map<String, Value> = found.iter().map(|(text, item)| (format!("{league}|{}", identity(&parse(text))), item.clone())).collect();
    store::put(data.join("own_items"), &items, Put::default())
}

/// {base type: address of its picture}, from every item that the trade site sent.
pub fn pictures(data: &Path) -> HashMap<String, String> {
    let mut found = HashMap::new();
    for document in ["market_items", "public_items", "own_items", "sales"] {
        for (_, kept) in store::entries(data.join(document), "").unwrap_or_default() {
            let item = if kept["item"].is_object() { &kept["item"] } else { &kept };
            if let (Some(base), Some(icon)) = (item["baseType"].as_str(), item["icon"].as_str()) {
                found.insert(base.to_owned(), icon.to_owned());
            }
        }
    }
    found
}

/// Whether what the site sent for an item names the tiers: a listing does, the history of the sales does not.
pub fn tiered(item: Option<&Value>) -> bool {
    let fields = ["implicitMods", "fracturedMods", "explicitMods", "craftedMods", "desecratedMods"];
    item.is_some_and(|item| {
        fields.iter().flat_map(|field| item[*field].as_array().into_iter().flatten()).any(|line| line["mods"].as_array().is_some_and(|mods| !mods.is_empty()))
    })
}

/// Zero is no price.
fn told(price: Option<f64>) -> Option<f64> {
    price.filter(|&price| price != 0.0)
}

impl Row {
    /// It keeps what the rules are learned from.
    pub fn new(item: &Item, now: f64) -> Self {
        let Item { title, class, rarity, ilvl, corrupted, mods, .. } = item.clone();
        Row { id: identity(item), title, class, rarity, ilvl, corrupted, mods, text: bare(&item.text), since: now, state: "listed".into(), ..Row::default() }
    }

    /// Gives it the whole item and its modifiers one by one. items: {identity: the item as the site sent it}
    fn describe(&mut self, items: &HashMap<String, Value>, pob: &Path) {
        let id = if self.text.is_empty() { self.id.clone() } else { identity(&parse(&self.text)) }; // an old row has another id
        if let Some(kept) = items.get(&id).filter(|_| !tiered(self.more.get("item"))) {
            self.more.insert("item".into(), kept.clone());
        }
        let found = affixes::structured(&self.words(), self.more.get("item").filter(|item| item.is_object()), pob);
        self.more.insert("affixes".into(), json!(found));
    }

    /// The item as the game writes it; for a row of an older version, what its parts say.
    pub fn words(&self) -> String {
        if let Some((first, rest)) = self.text.split_once('\n') {
            // older versions wrote no class for a waystone that was sold
            let nameless = first.trim() == "Item Class:" && rest.contains("Waystone (");
            return if nameless { format!("Item Class: Waystones\n{rest}") } else { self.text.clone() };
        }
        let or = |text: &str, usual: &str| if text.is_empty() { usual.to_owned() } else { text.to_owned() };
        let head = format!("Item Class: {}\nRarity: {}\n{}", self.class, or(&self.rarity, "Rare"), or(&self.title, "?").replace(", ", "\n"));
        [head, format!("Item Level: {}", self.ilvl), self.mods.join("\n")].join("\n--------\n")
    }

    fn days(&self, now: f64) -> f64 {
        (self.ended.unwrap_or(now) - self.since) / DAY
    }
}

/// {identity of an item: (when it was last priced, exalted)} from every price check and tab, for what was sold or listed since.
fn estimated(data: &Path, league: &str) -> store::Result<HashMap<String, (f64, Option<f64>)>> {
    Ok(history::rows(data, league)?.into_iter().map(|row| (row.id, (row.time, row.price.typical))).collect())
}

pub struct Ledger {
    pub rows: Vec<Row>,
    data: PathBuf,
    league: String,
    pob: PathBuf,
    clock: Arc<dyn Clock>,
    /// The rows as they were, to save only what changed.
    read: HashMap<String, Value>,
}

impl Ledger {
    /// data: the folder with the database; pob: that of Path of Building.
    pub fn new(data: &Path, league: &str, pob: &Path, clock: Arc<dyn Clock>) -> Result<Self> {
        let rows = rows_of(data, league)?;
        let read = rows.iter().map(|row| (row.key.clone(), json!(row))).collect();
        Ok(Ledger { rows, data: data.into(), league: league.into(), pob: pob.into(), clock, read })
    }

    pub fn of(market: &Market) -> Result<Self> {
        Ledger::new(&market.site.data, &market.league, &market.pob, market.site.clock.clone())
    }

    /// Writes the rows that are new or changed: another program may have changed others since.
    pub fn save(&mut self) -> Result<()> {
        let there: HashSet<&String> = self.rows.iter().map(|row| &row.key).collect();
        let gone: Vec<String> = self.read.keys().filter(|key| !there.contains(key)).cloned().collect();
        let touched: Vec<usize> = (0..self.rows.len()).filter(|&n| self.read.get(&self.rows[n].key) != Some(&json!(self.rows[n]))).collect();
        if touched.is_empty() && gone.is_empty() {
            return Ok(());
        }
        let start = format!("{}|", self.league);
        let items = store::entries(self.data.join("own_items"), &start)?.into_iter().map(|(key, item)| (key[start.len()..].to_owned(), item)).collect();
        let (time, mut changed) = (SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos(), Map::new());
        for (n, at) in touched.into_iter().enumerate() {
            let row = &mut self.rows[at];
            row.describe(&items, &self.pob);
            if row.key.is_empty() {
                row.key = format!("{start}{time}-{n}");
            }
            changed.insert(row.key.clone(), json!(row));
        }
        store::put(self.data.join("sales"), &changed, Put { gone: gone.clone(), ..Put::default() })?;
        gone.iter().for_each(|key| {
            self.read.remove(key);
        });
        self.read.extend(changed);
        Ok(())
    }

    pub fn open(&self) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(|row| row.state == "listed")
    }

    /// items: with what similar ones are listed for. Returns how many have a price note.
    pub fn record(&mut self, rates: &mut dyn Rates, items: &[(Item, Option<f64>)]) -> Result<usize> {
        let (now, mut seen, before) = (self.clock.now(), 0, estimated(&self.data, &self.league)?);
        for (item, worth) in items {
            let Some(asked) = in_exalted(rates, &item.note)? else { continue };
            seen += 1;
            let name = identity(item);
            if self.rows.iter().any(|r| r.id == name && r.state == "sold" && r.ended.is_some_and(|ended| now - ended < DAY)) {
                continue; // an older scan of an item that was marked as sold since
            }
            let at = self.rows.iter().position(|r| r.id == name && r.state == "listed").unwrap_or_else(|| {
                self.rows.push(Row::new(item, now));
                self.rows.len() - 1
            });
            let row = &mut self.rows[at];
            (row.asked, row.seen) = (Some(asked), now);
            row.guess = told(row.guess).or(told(*worth)).or_else(|| before.get(&name)?.1);
        }
        if seen > 0 {
            self.save()?;
        }
        Ok(seen)
    }

    /// Ends the one open listing with this in its name. state: "sold" or "withdrawn"
    pub fn close(&mut self, rates: &mut dyn Rates, name: &str, state: &str, price: Option<&str>) -> Result<Row> {
        let rows: Vec<usize> =
            (0..self.rows.len()).filter(|&n| self.rows[n].state == "listed" && self.rows[n].title.to_lowercase().contains(&name.to_lowercase())).collect();
        let [at] = rows[..] else {
            let titles: Vec<&str> = rows.iter().map(|&n| self.rows[n].title.as_str()).collect();
            let more =
                if rows.is_empty() { ". Listings are added when an item with a price note is copied and triaged".into() } else { format!(": {}", titles.join("; ")) };
            return Err(Error::Wrong(format!("{} open listings match \"{name}\"{more}", if rows.is_empty() { "no".into() } else { rows.len().to_string() })));
        };
        let got = match price.filter(|price| !price.is_empty()) {
            Some(price) => read_price(rates, price)?,
            None => self.rows[at].asked.ok_or_else(|| Error::Wrong("give the price it sold for".into()))?,
        };
        let row = &mut self.rows[at];
        (row.state, row.ended) = (state.into(), Some(self.clock.now()));
        if state == "sold" {
            row.got = Some(got);
        }
        self.save()?;
        Ok(self.rows[at].clone())
    }

    fn place(&self, text: &str) -> Option<usize> {
        let name = identity(&parse(text));
        self.rows.iter().rposition(|row| row.id == name)
    }

    /// The newest row of this item.
    pub fn find(&self, text: &str) -> Option<&Row> {
        self.place(text).map(|at| &self.rows[at])
    }

    /// What the user says about an item: "listed", "sold", "withdrawn" or "undo". price: "2 chaos"; guess: its estimate in exalted.
    pub fn mark(&mut self, rates: &mut dyn Rates, text: &str, state: &str, price: Option<&str>, guess: Option<f64>) -> Result<Option<Row>> {
        let (now, place) = (self.clock.now(), self.place(text));
        if state == "undo" {
            self.rows.remove(place.ok_or_else(|| Error::Wrong("nothing is marked for this item".into()))?);
            self.save()?;
            return Ok(None);
        }
        let got = price.filter(|price| !price.is_empty()).map(|price| read_price(rates, price)).transpose()?;
        let place = place.filter(|&at| self.rows[at].state == "listed");
        let mut row = place.map_or_else(|| Row::new(&parse(text), now), |at| self.rows[at].clone());
        (row.state, row.seen, row.guess) = (state.into(), now, told(row.guess).or(guess));
        match state {
            "listed" => row.asked = Some(got.ok_or_else(|| Error::Wrong("give the price it is listed for".into()))?),
            "sold" => row.got = Some(got.or(row.asked).ok_or_else(|| Error::Wrong("give the price it sold for".into()))?),
            _ => {}
        }
        if state != "listed" {
            row.ended = Some(now);
        }
        let at = place.unwrap_or(self.rows.len());
        self.rows.splice(at..(at + 1).min(self.rows.len()), [row]);
        self.save()?;
        Ok(Some(self.rows[at].clone()))
    }

    pub fn rules(&self) -> Vec<rules::Rule> {
        rules::infer(&self.rows, self.clock.now())
    }

    /// The rules, then the rows they come from, for a reader who wants to look further than the greedy search.
    pub fn learned(&self) -> String {
        let (found, now) = (self.rules(), self.clock.now());
        let mut lines = vec![format!("Rules from your sales ({}):", found.len())];
        lines.extend(found.iter().map(|rule| format!("  {}", rules::say(rule))));
        if found.is_empty() {
            lines.push(format!("  none yet: a rule needs {} sales that agree", rules::LEAST));
        }
        lines.push("Data (state | title | class | estimate ex | asked ex | got ex | days | modifiers):".into());
        let price = |price: Option<f64>| told(price).map_or("-".into(), |price| general(price, 3));
        lines.extend(self.rows[self.rows.len().saturating_sub(200)..].iter().map(|row| {
            let parts = [
                row.state.clone(),
                row.title.clone(),
                row.class.clone(),
                price(row.guess),
                price(row.asked),
                price(row.got),
                format!("{:.0}", row.days(now)),
                row.mods.join("; "),
            ];
            format!("  {}", parts.join(" | "))
        }));
        lines.join("\n")
    }

    /// Sales without an estimate get the one that was made before they sold. Returns how many there were.
    pub fn remember_estimates(&mut self) -> Result<usize> {
        let (before, mut found) = (estimated(&self.data, &self.league)?, 0);
        for row in self.rows.iter_mut().filter(|row| row.state == "sold" && told(row.guess).is_none()) {
            if let Some((_, price)) = before.get(&row.id).filter(|(when, price)| told(*price).is_some() && row.ended.is_some_and(|ended| *when <= ended)) {
                (row.guess, found) = (*price, found + 1);
            }
        }
        Ok(found)
    }

    /// How the estimates did against what was really paid, in one line.
    pub fn accuracy(&self) -> String {
        let shares = self.shares();
        let off = median(shares.iter().filter(|&&share| share > 0.0).map(|share| share.max(1.0 / share)).collect());
        let (Some(off), Some(middle)) = (off, median(shares.clone())) else {
            return "Estimates against sales: no sale had an estimate yet. Price an item before you list it.".into();
        };
        format!("Estimates against sales: {} with an estimate, half of them within x{off:.1}, the middle one brought {:.0}% of it.", shares.len(), 100.0 * middle)
    }

    /// What each of the newest sales brought, as a share of what similar items were listed for.
    fn shares(&self) -> Vec<f64> {
        let mut sold: Vec<(f64, f64)> = self.rows.iter().filter(|r| r.state == "sold").filter_map(|r| Some((r.ended?, r.got? / told(r.guess)?))).collect();
        sold.sort_by(|a, b| a.0.total_cmp(&b.0));
        sold[sold.len().saturating_sub(LAST)..].iter().map(|sale| sale.1).collect()
    }

    /// (share of the asking price to count as income, where it comes from)
    pub fn share(&self) -> (f64, String) {
        let shares = self.shares();
        match median(shares.clone()).filter(|_| shares.len() >= LEAST) {
            Some(middle) => (middle.clamp(0.3, 1.2), format!("from your last {} sales", shares.len())),
            None => (USUAL, format!("a guess; {} of {LEAST} sales known", shares.len())),
        }
    }

    pub fn report(&self) -> String {
        let now = self.clock.now();
        let last = self.rows.iter().map(|r| r.seen).fold(f64::NEG_INFINITY, f64::max);
        let mut open: Vec<&Row> = self.open().collect();
        open.sort_by(|a, b| a.since.total_cmp(&b.since));
        let mut lines = vec![format!("Open listings ({}):", open.len())];
        for row in open {
            let similar = told(row.guess).map_or(String::new(), |guess| format!(", similar ones ~{guess:.0} ex"));
            let missing = if row.seen < last { " | not in the last list that was read: sold?" } else { "" };
            lines.push(format!("  {}: ~{:.0} ex{similar}, listed for {:.0} days{missing}", row.title, row.asked.unwrap_or(0.0), row.days(now)));
        }
        let sold: Vec<(&Row, f64)> = self.rows.iter().filter(|r| r.state == "sold").map(|r| (r, r.got.unwrap_or(0.0))).collect();
        lines.push(format!("Sold ({}, ~{:.0} ex):", sold.len(), sold.iter().map(|sale| sale.1).sum::<f64>()));
        lines.extend(sold[sold.len().saturating_sub(10)..].iter().map(|(row, got)| format!("  {}: ~{got:.0} ex after {:.0} days", row.title, row.days(now))));
        lines.push(self.accuracy());
        let withdrawn = self.rows.iter().filter(|r| r.state == "withdrawn").count();
        if withdrawn > 0 {
            lines.push(format!("Withdrawn unsold: {withdrawn}"));
        }
        let (share, source) = self.share();
        lines.push(format!("sell_plan counts {:.0}% of an asking price as income ({source}).", share * 100.0));
        lines.join("\n")
    }
}

fn read_price(rates: &mut dyn Rates, price: &str) -> Result<f64> {
    in_exalted(rates, price)?.ok_or_else(|| Error::Wrong(format!("not a price: {price} (use for example \"2 chaos\")")))
}

/// The tool "sales". action: list, sold, withdrawn or rules; item: the name of an open listing; price: without it what it was listed for.
pub fn value(ledger: &mut Ledger, rates: &mut dyn Rates, action: &str, item: Option<&str>, price: Option<&str>) -> Result<String> {
    match action {
        "list" => Ok(ledger.report()),
        "rules" => Ok(ledger.learned()),
        "sold" | "withdrawn" => {
            let item = item.filter(|item| !item.is_empty()).ok_or_else(|| Error::Wrong("give the name of the item".into()))?;
            let row = ledger.close(rates, item, action, price)?;
            let got = row.got.map_or(String::new(), |got| format!(" for ~{got:.0} ex"));
            Ok(format!("{}: {action}{got}\n{}", row.title, ledger.report()))
        }
        _ => Err(Error::Wrong("action is list, sold, withdrawn or rules".into())),
    }
}
