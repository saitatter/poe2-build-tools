// SPDX-License-Identifier: AGPL-3.0-only
//! What currency, other stackable things and uniques cost: poe.ninja, and the trade site's currency exchange.
//!
//! poe.ninja's digest of the in-game Currency Exchange comes first: one download has every price. The exchange of the trade site is asked
//! only for what is missing there. It wants a login now (HTTP 401), and before that its listings were mostly junk: of 52 questions up to
//! 2026-12-30 not one gave a usable price, and each took a request from the few that the site allows.
use super::{Error, Market, Price, Result, TRADE};
use crate::{
    items::Item,
    store::{self, Put},
    util::quote,
};
use serde_json::{Map, Value, json};
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

const NINJA: &str = "https://poe.ninja/poe2/api/economy/exchange/current/overview";
const NINJA_TYPES: [&str; 14] = [
    "Currency",
    "Fragments",
    "Runes",
    "Essences",
    "UncutGems",
    "Ritual",
    "Delirium",
    "Breach",
    "Abyss",
    "SoulCores",
    "Idols",
    "LineageSupportGems",
    "Expedition",
    "Verisium", // the alloys
];
const NINJA_UNIQUES: &str = "https://poe.ninja/poe2/api/economy/stash/current/item/overview";
const UNIQUE_TYPES: [&str; 6] = ["UniqueWeapons", "UniqueArmours", "UniqueAccessories", "UniqueJewels", "UniqueFlasks", "UniqueCharms"];
/// An exchange price that the site would not give, or only with a login, is not asked for again before so many hours.
const REFUSED_HOURS: f64 = 1.0;
const LOGIN_HOURS: f64 = 24.0;
const CLOSED: &str = "the exchange wants a login";
/// The prices of poe.ninja are read again after so many hours.
const NINJA_HOURS: f64 = 1.0;
/// Rates this old still serve while poe.ninja does not answer.
const STALE_HOURS: f64 = 72.0;

/// {name or id in small letters: value in exalted orbs}
pub type Values = BTreeMap<String, f64>;
/// {"name|base" in small letters: (price of the cheapest variant, listings)}
pub type Uniques = BTreeMap<String, (f64, u64)>;

/// A price of poe.ninja or the exchange, for one and for all of a stack.
#[derive(Debug, Clone, PartialEq)]
pub struct Stack {
    pub each: f64,
    pub total: f64,
    pub source: &'static str,
}

fn wants_login(said: &str) -> bool {
    said.starts_with("HTTP 401 ") || said.starts_with("HTTP 403 ")
}

fn failed(answer: &Value) -> Option<&str> {
    answer.get("failed")?.as_str()
}

fn read<T: serde::de::DeserializeOwned>(value: Value) -> Result<Arc<T>> {
    serde_json::from_value(value).map(Arc::new).map_err(|error| Error::Site(format!("the kept rates cannot be read: {error}")))
}

impl Market {
    fn kept_file(&self) -> PathBuf {
        self.site.data.join("site_cache")
    }

    fn keep(&self, key: &str, value: &Value) -> Result<()> {
        let entry = json!({"time": self.site.clock.now(), "value": value});
        Ok(store::put(self.kept_file(), &[(key.to_owned(), entry)].into_iter().collect(), Put { days: Some(30.0), ..Put::default() })?)
    }

    /// (value, its age in hours) of what the site was asked before
    fn known(&self, key: &str) -> Result<Option<(Value, f64)>> {
        let kept = store::entry(self.kept_file(), key)?;
        Ok(kept.and_then(|mut kept| Some((kept.get_mut("value")?.take(), (self.site.clock.now() - kept["time"].as_f64()?) / 3600.0))))
    }

    /// A value kept between runs; load() is called when it is missing or older than these hours. stale: hours for which the old value is
    /// still better than none when load() fails; site.aged then says so.
    pub fn cached(&mut self, key: &str, hours: f64, stale: f64, load: impl FnOnce(&mut Self) -> Result<Value>) -> Result<Value> {
        self.cached_for(key, |_| hours, stale, load)
    }

    /// The same with hours that depend on the value.
    fn cached_for(&mut self, key: &str, hours: impl Fn(&Value) -> f64, stale: f64, load: impl FnOnce(&mut Self) -> Result<Value>) -> Result<Value> {
        let kept = self.known(key)?;
        if let Some((value, _)) = kept.as_ref().filter(|(value, age)| *age < hours(value)) {
            return Ok(value.clone());
        }
        match (load(self), kept) {
            (Ok(value), _) => {
                self.keep(key, &value)?;
                Ok(value)
            }
            (Err(error @ (Error::Site(_) | Error::Limited { .. })), Some((value, age))) if age < stale => {
                self.site.aged = Some(format!("the rates are {age:.0} h old, new ones could not be read: {error}"));
                Ok(value)
            }
            (Err(error), _) => Err(error),
        }
    }

    fn named(&self, what: &str) -> String {
        format!("{what} {}", self.league)
    }

    pub fn ninja(&mut self) -> Result<Arc<Values>> {
        if self.ninja.is_none() {
            self.ninja = Some(read(self.cached(&self.named("ninja"), NINJA_HOURS, STALE_HOURS, Self::load_ninja)?)?);
        }
        Ok(self.ninja.clone().expect("read just now"))
    }

    /// The prices of poe.ninja that are kept, without asking for new ones, and whether they still count as new.
    pub fn ninja_kept(&self) -> Result<Option<(Values, bool)>> {
        let Some((value, age)) = self.known(&self.named("ninja"))? else { return Ok(None) };
        Ok(serde_json::from_value(value).ok().map(|values| (values, age < NINJA_HOURS)))
    }

    /// Reads the prices of poe.ninja again before they are too old, so that no price check has to wait for that.
    pub fn renew(&mut self) -> Result<()> {
        self.cached(&self.named("ninja"), 0.75, 0.0, Self::load_ninja)?;
        self.cached(&self.named("uniques"), 2.25, 0.0, Self::load_uniques)?;
        Ok(())
    }

    /// (exalted for each unit of the list, its lines that have a price)
    fn overview(&mut self, address: &str, kind: &str) -> Result<(f64, Value)> {
        let url = format!("{address}?league={}&type={kind}", quote(&self.league).replace("%20", "+"));
        let data = self.site.get(&url, None, None)?;
        let rates = data.get("core").and_then(|core| core.get("rates")).ok_or_else(|| Error::Site("poe.ninja answers in another way than before".into()))?;
        Ok((rates["exalted"].as_f64().filter(|&rate| rate != 0.0).unwrap_or(1.0), data))
    }

    fn load_ninja(&mut self) -> Result<Value> {
        let (mut values, mut divine) = (Map::new(), None);
        for kind in NINJA_TYPES {
            let (rate, data) = self.overview(NINJA, kind)?;
            divine.get_or_insert(rate);
            let items: Vec<&Value> = data["items"].as_array().into_iter().flatten().collect();
            for line in data["lines"].as_array().into_iter().flatten() {
                let Some(value) = line["primaryValue"].as_f64() else { continue };
                let info = items.iter().rev().find(|item| item["id"] == line["id"]);
                let names = [Some(&line["id"]), info.map(|i| &i["name"]), info.map(|i| &i["detailsId"])];
                for name in names.into_iter().flatten().filter_map(Value::as_str).filter(|name| !name.is_empty()) {
                    values.insert(name.to_lowercase(), json!(value * rate));
                }
            }
        }
        for (name, value) in [("exalted", 1.0), ("exalted orb", 1.0), ("divine", divine.unwrap_or(1.0)), ("divine orb", divine.unwrap_or(1.0))] {
            values.insert(name.into(), json!(value));
        }
        Ok(values.into())
    }

    pub fn uniques(&mut self) -> Result<Arc<Uniques>> {
        if self.uniques.is_none() {
            self.uniques = Some(read(self.cached(&self.named("uniques"), 3.0, STALE_HOURS, Self::load_uniques)?)?);
        }
        Ok(self.uniques.clone().expect("read just now"))
    }

    fn load_uniques(&mut self) -> Result<Value> {
        let mut values = Uniques::new();
        for kind in UNIQUE_TYPES {
            let (rate, data) = match self.overview(NINJA_UNIQUES, kind) {
                Err(Error::Site(_) | Error::Limited { .. }) => continue, // no such list in this league; the trade search still answers
                found => found?,
            };
            for line in data["lines"].as_array().into_iter().flatten() {
                if let (Some(value), Some(name)) = (line["primaryValue"].as_f64(), line["name"].as_str()) {
                    let price = (value * rate, line["listingCount"].as_u64().unwrap_or(0));
                    let known = values.entry(format!("{name}|{}", line["baseType"].as_str().unwrap_or("")).to_lowercase()).or_insert(price);
                    if price < *known {
                        *known = price; // several variants: the cheapest
                    }
                }
            }
        }
        Ok(json!(values))
    }

    /// [("name|base", price, listings)] of the uniques with this in their name, one called exactly so first.
    pub fn uniques_named(&mut self, name: &str) -> Result<Vec<(String, f64, u64)>> {
        let (name, all) = (name.to_lowercase(), self.uniques()?);
        let own = |key: &str| key.split('|').next().unwrap_or("").to_owned();
        let mut rows: Vec<_> = all.iter().filter(|(key, _)| own(key).contains(&name)).map(|(key, &(price, count))| (key.clone(), price, count)).collect();
        rows.sort_by_key(|(key, ..)| own(key) != name);
        Ok(rows)
    }

    /// The price of a unique from poe.ninja.
    pub fn unique(&mut self, item: &Item) -> Result<Option<Price>> {
        let found = self.uniques()?.get(&format!("{}|{}", item.name, item.base).to_lowercase()).copied();
        Ok(found.map(|(price, count)| Price { matches: Some(count), how: "poe.ninja, any rolls".into(), low: Some(price), typical: Some(price), ..Price::default() }))
    }

    /// The value in exalted by the trade site's currency exchange, None if the listings are not usable.
    fn official(&mut self, name: &str) -> Result<Option<f64>> {
        if let Some((said, _)) = self.known(CLOSED)?.filter(|(_, age)| *age < LOGIN_HOURS) {
            return Err(Error::Site(said.as_str().unwrap_or(CLOSED).into())); // whatever is asked for
        }
        let key = name.to_lowercase();
        let ids = self.cached("currency ids", 168.0, 0.0, |market| {
            let data = market.site.get(&format!("{TRADE}/data/static"), None, Some("data"))?;
            let entries = data["result"].as_array().into_iter().flatten().flat_map(|group| group["entries"].as_array().into_iter().flatten());
            Ok(entries.filter_map(|e| Some((e["text"].as_str()?.to_lowercase(), e["id"].clone()))).collect::<Map<_, _>>().into())
        })?;
        let hours = |answer: &Value| failed(answer).map_or(3.0, |said| if wants_login(said) { LOGIN_HOURS } else { REFUSED_HOURS });
        let id = ids.get(&key).cloned();
        let answer = self.cached_for(&format!("official {} {key}", self.league), hours, 0.0, |market| match market.load_official(id) {
            // an error is an answer too: without keeping it, every use of this price would send the request again
            Err(Error::Site(said)) => {
                if wants_login(&said) {
                    market.keep(CLOSED, &json!(said))?;
                }
                Ok(json!({"failed": said}))
            }
            value => Ok(json!(value?)),
        })?;
        failed(&answer).map_or(Ok(answer.as_f64()), |said| Err(Error::Site(said.into())))
    }

    fn load_official(&mut self, id: Option<Value>) -> Result<Option<f64>> {
        let Some(id) = id else { return Ok(None) };
        let url = crate::games::current::exchange_api(&self.league);
        let query = json!({"query": {"status": {"option": "online"}, "have": ["exalted"], "want": [id]}, "sort": {"have": "asc"}, "engine": "new"});
        let data = self.site.get(&url, Some(&query), Some("exchange"))?;
        let listed = data["result"].as_object().into_iter().flatten().flat_map(|(_, row)| row["listing"]["offers"].as_array().into_iter().flatten());
        let mut offers: Vec<f64> = listed.filter_map(|o| Some(o["exchange"]["amount"].as_f64()? / o["item"]["amount"].as_f64()?)).collect();
        offers.sort_by(f64::total_cmp);
        offers.truncate(12);
        // usable only if the cheap end agrees with the middle and is not at the 1:1 floor
        let middle = offers.get(offers.len() / 2).copied().filter(|_| offers.len() >= 5);
        Ok(middle.filter(|&middle| middle >= 8.0 && offers[2] >= middle / 2.0))
    }

    /// (value in exalted, where it is from) of one stackable, or None.
    pub fn value(&mut self, name: &str) -> Result<Option<(f64, &'static str)>> {
        if let Some(&value) = self.ninja()?.get(&name.to_lowercase()) {
            return Ok(Some((value, "poe.ninja")));
        }
        match self.official(name) {
            // nobody without a login gets an answer: no price is known, which is no failure
            Err(Error::Site(said)) if wants_login(&said) => Ok(None),
            found => Ok(found?.filter(|&value| value != 0.0).map(|value| (value, "trade site"))),
        }
    }

    /// Exalted per Divine Orb.
    pub fn divine(&mut self) -> Result<Option<f64>> {
        Ok(self.value("Divine Orb")?.map(|found| found.0))
    }

    pub fn stackable(&mut self, item: &Item) -> Result<Option<Stack>> {
        let count = f64::from(item.stack);
        if item.base == "Exalted Orb" {
            return Ok(Some(Stack { each: 1.0, total: count, source: "unit" }));
        }
        let name = if item.base.starts_with("Uncut") && item.level > 0 { format!("{} (Level {})", item.base, item.level) } else { item.base.clone() };
        Ok(self.value(&name)?.map(|(each, source)| Stack { each, total: each * count, source }))
    }

    /// Exalted for one of the currency of a listing.
    pub fn rate(&mut self, currency: &str) -> Result<Option<f64>> {
        match currency {
            "exalted" => Ok(Some(1.0)),
            "divine" => self.divine(),
            other => Ok(self.ninja()?.get(&other.to_lowercase()).copied()), // listings in other currencies are rare
        }
    }
}
