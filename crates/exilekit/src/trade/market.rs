// SPDX-License-Identifier: AGPL-3.0-only
//! Approximate prices of gear from the official trade site, by searching for similar items.
//!
//! Three layers: Site (site.rs) sends requests within the limits, rates.rs knows what currency and uniques cost, and this searches for items.
use super::{
    Clock, Error, Result, Site, TRADE, Web, Wire, World,
    rates::{Uniques, Values},
    rolls, sales, worth,
};
use crate::{
    config::Settings,
    items::{Item, bare},
    store::{self, Put},
};
use regex::Regex;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value, json};
use sha1::{Digest, Sha1};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock},
};

/// How long a price is used. The window says how old it is, and Search asks again.
const HOURS: f64 = 24.0;
/// The same for an item worth under 2 exalted, which rarely becomes worth selling.
const CHEAP_HOURS: f64 = 168.0;
/// Exalted; below this poe.ninja's price of a unique can be many times under what the site asks.
const NINJA_FLOOR: f64 = 10.0;
/// Uses of a new tablet.
const FULL: f64 = 10.0;
/// Of 40 rare items with more matches than this, none was listed from more than 2 exalted.
const MANY: u64 = 5000;

#[rustfmt::skip]
const CATEGORIES: [(&str, &str); 33] = [
    ("Bows", "weapon.bow"), ("Crossbows", "weapon.crossbow"), ("Quarterstaves", "weapon.warstaff"), ("Staves", "weapon.staff"), ("Wands", "weapon.wand"),
    ("Sceptres", "weapon.sceptre"), ("Spears", "weapon.spear"), ("One Hand Maces", "weapon.onemace"), ("Two Hand Maces", "weapon.twomace"), ("Talismans", "weapon.talisman"),
    ("Quivers", "armour.quiver"), ("Helmets", "armour.helmet"), ("Body Armours", "armour.chest"), ("Gloves", "armour.gloves"), ("Boots", "armour.boots"),
    ("Shields", "armour.shield"), ("Bucklers", "armour.buckler"), ("Foci", "armour.focus"), ("Rings", "accessory.ring"), ("Amulets", "accessory.amulet"),
    ("Belts", "accessory.belt"), ("Jewels", "jewel"), ("Daggers", "weapon.dagger"), ("Claws", "weapon.claw"), ("Flails", "weapon.flail"),
    ("One Hand Swords", "weapon.onesword"), ("Two Hand Swords", "weapon.twosword"), ("One Hand Axes", "weapon.oneaxe"), ("Two Hand Axes", "weapon.twoaxe"),
    ("Traps", "weapon.trap"), ("Tower Shields", "armour.towershield"), ("Crest Shields", "armour.crestshield"), ("Targes", "armour.targe"),
];
/// Priced by their base and modifiers like gear, but nothing to craft on or to wear a set of.
const MORE: [(&str, &str); 7] = [
    ("Tablet", "map.tablet"),
    ("Tablets", "map.tablet"),
    ("Waystones", "map.waystone"),
    ("Charms", "flask.charm"),
    ("Life Flasks", "flask.life"),
    ("Mana Flasks", "flask.mana"),
    ("Relics", "sanctum.relic"),
];

macro_rules! pattern {
    ($name:ident, $text:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).unwrap());
    };
}
pattern!(BASE, r"[\w']+ (?:Tablet|Charm|Life Flask|Mana Flask|Relic)\b|Waystone \(Tier \d+\)"); // in the name of a magic one
pattern!(USES, r"(?m)^(\d+) uses? remaining");
pattern!(NUMBER, r"\d+(?:\.\d+)?");
pattern!(LOCAL_WEAPON, "damage|attack speed|critical|accuracy");
pattern!(LOCAL_ARMOUR, "evasion|armour|energy shield");

fn of(table: &[(&'static str, &'static str)], class: &str) -> Option<&'static str> {
    table.iter().find(|(name, _)| *name == class).map(|(_, category)| *category)
}

/// The trade site's name for a class of gear.
pub fn category(class: &str) -> Option<&'static str> {
    of(&CATEGORIES, class)
}

/// The same, also for tablets, waystones, charms, flasks and relics.
pub fn searched(class: &str) -> Option<&'static str> {
    category(class).or_else(|| of(&MORE, class))
}

/// {modifier text: id}. The site has some texts twice, such as "# to Spirit": the first is the modifier that rolls on items (compared with
/// the ids in Path of Building on 2026-12-28). Critical hit chance is the exception: the second one is that of the weapon itself.
pub fn by_text(entries: &[Value]) -> HashMap<String, String> {
    let mut stats = HashMap::new();
    for (text, id) in entries.iter().filter_map(|e| Some((e["text"].as_str()?.to_lowercase(), e["id"].as_str()?))) {
        if id == "explicit.stat_2375316951" {
            stats.insert(format!("{text} (local)"), id.into());
        }
        stats.entry(text).or_insert_with(|| id.into());
    }
    stats
}

/// The price to ask, from the cheapest listings (sorted) of "total" matches: the middle of those that were read, but never from above the
/// cheapest quarter of all. With 12 matches the 10 that are read are nearly all of them, the dear ones too.
pub fn asking(values: &[f64], total: u64) -> Option<f64> {
    let last = values.len().checked_sub(1)?;
    Some(values[(values.len() / 2).min((total as usize / 4).max(1)).min(last)])
}

/// Keys of the trials. They look like currency, but are sold as items: no exchange has them, and what one costs depends on its level.
const TRIAL_KEYS: [&str; 2] = ["Djinn Barya", "Inscribed Ultimatum"];

pub fn trial_key(item: &Item) -> bool {
    TRIAL_KEYS.contains(&item.base.as_str())
}

/// The part of its uses that a tablet still has, 0 to 1, or None for what has none.
pub fn uses_left(item: &Item) -> Option<f64> {
    let left = USES.captures(&item.text).filter(|_| item.class.starts_with("Tablet"))?;
    Some((left[1].parse::<f64>().ok()? / FULL).min(1.0))
}

/// The stat group that asks for unused tablets. Of 97,000 listed ones 99.5% were unused: used ones have hardly anything to be compared with,
/// so their price is the part of an unused one's that is left (see summed).
pub fn unused(item: &Item) -> Option<Value> {
    uses_left(item).map(|_| json!({"type": "and", "filters": [{"id": "pseudo.pseudo_number_of_uses_remaining", "value": {"min": FULL as u32}}]}))
}

/// The search for items of this kind, without modifiers; None for what the trade site has no kind for.
pub fn base_query(item: &Item) -> Option<Value> {
    let mut query = json!({"status": {"option": "securable"}, "stats": [{"type": "and", "filters": []}]});
    if item.rarity == "Unique" {
        query["name"] = json!(item.name);
        query["type"] = json!(item.base);
        return Some(query);
    }
    if trial_key(item) {
        query["type"] = json!(item.base);
        query["filters"] = json!({"type_filters": {"filters": {"ilvl": {"min": item.ilvl}}}});
        return Some(query);
    }
    query["filters"] = json!({"type_filters": {"filters": {"category": {"option": searched(&item.class)?}, "rarity": {"option": "nonunique"}}}});
    if of(&MORE, &item.class).is_some() {
        // a Breach Tablet is not compared with an Abyss Tablet
        query["type"] = json!(BASE.find(&item.base).map_or(item.base.as_str(), |base| base.as_str()));
    }
    Some(query)
}

/// One of the cheapest listings, as the app shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Offer {
    /// In exalted.
    pub worth: f64,
    pub amount: f64,
    pub currency: String,
    #[serde(default)]
    pub ilvl: Option<u32>,
    #[serde(default)]
    pub seller: String,
    /// When it was listed.
    #[serde(default)]
    pub listed: String,
}

/// What similar items are listed for, in exalted.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Price {
    pub matches: Option<u64>,
    /// How it compares, or where the price is from.
    #[serde(deserialize_with = "or_empty")]
    pub how: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub offers: Vec<Offer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub low: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub typical: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub high: Option<f64>,
    /// When it was asked: the app says how old a price is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<f64>,
    /// There were so many matches that the listings were not read.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub skimmed: bool,
    /// Worked out from earlier prices: "sold", "same" or "cheap".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history: Option<String>,
    /// The picture of a gem.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

pub(super) fn or_empty<'de, D: Deserializer<'de>>(given: D) -> std::result::Result<String, D::Error> {
    Ok(Option::deserialize(given)?.unwrap_or_default())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Cached {
    time: f64,
    price: Option<Price>,
}

/// A listing with its value in exalted.
#[derive(Debug, Clone)]
pub struct Listed {
    pub entry: Value,
    pub worth: f64,
}

/// (stat id of the trade site, value of the roll)
pub type Filter = (String, Option<f64>);

pub struct Market {
    pub site: Site,
    pub league: String,
    /// The folder of Path of Building.
    pub pob: PathBuf,
    /// For whole tabs: the listings of what has MANY matches are not downloaded, which saves every tenth request.
    pub skim: bool,
    /// Seconds the caller is willing to wait out a rate limit during multi-search upgrade runs.
    pub patience: f64,
    pub(super) ninja: Option<Arc<Values>>,
    pub(super) uniques: Option<Arc<Uniques>>,
    stats: Option<Arc<HashMap<String, String>>>,
    sources: Option<HashSet<String>>,
    cache: HashMap<String, Cached>,
}

impl Market {
    pub fn new(data: &Path, league: &str, pob: &Path, wire: Arc<dyn Wire>, clock: Arc<dyn Clock>) -> Result<Self> {
        let site = Site::new(data, wire, clock)?;
        let mut market = Market {
            site,
            league: league.into(),
            pob: pob.into(),
            skim: false,
            patience: 0.0,
            ninja: None,
            uniques: None,
            stats: None,
            sources: None,
            cache: HashMap::new(),
        };
        market.cache = market.cached_prices()?;
        Ok(market)
    }

    pub fn open(settings: &Settings) -> Result<Self> {
        let pob = crate::config::pob_install(&settings.pob_dir);
        Market::new(&settings.home.join("data"), &settings.league, &pob, Arc::new(Web::new()), Arc::new(World))
    }

    fn cache_file(&self) -> PathBuf {
        self.site.data.join("price_cache")
    }

    fn cached_prices(&self) -> Result<HashMap<String, Cached>> {
        Ok(store::entries(self.cache_file(), "")?.into_iter().filter_map(|(key, entry)| Some((key, serde_json::from_value(entry).ok()?))).collect())
    }

    /// The entries of a list of the trade site; group: only those of this one.
    fn stat_entries(&mut self, group: Option<&str>) -> Result<Vec<Value>> {
        let data = self.site.get(&format!("{TRADE}/data/stats"), None, Some("data"))?;
        let groups = data["result"].as_array().into_iter().flatten().filter(|g| group.is_none_or(|name| g["id"] == name));
        Ok(groups.flat_map(|g| g["entries"].as_array().into_iter().flatten()).cloned().collect())
    }

    fn stat_ids(&mut self) -> Result<Arc<HashMap<String, String>>> {
        if self.stats.is_none() {
            let found = self.cached("stat ids, first of a name", 168.0, 0.0, |market| Ok(json!(by_text(&market.stat_entries(Some("explicit"))?))))?;
            self.stats = Some(Arc::new(serde_json::from_value(found).map_err(|error| Error::Site(format!("the list of modifiers cannot be read: {error}")))?));
        }
        Ok(self.stats.clone().expect("read just now"))
    }

    /// Whether the site has this modifier id; asking for an unknown one makes it refuse the search.
    pub fn has_stat(&mut self, stat: &str) -> Result<bool> {
        if self.sources.is_none() {
            let found = self.cached("all stat ids", 168.0, 0.0, |market| Ok(market.stat_entries(None)?.iter().map(|e| e["id"].clone()).collect()))?;
            self.sources = Some(found.as_array().into_iter().flatten().filter_map(|id| id.as_str().map(str::to_owned)).collect());
        }
        Ok(self.sources.as_ref().is_some_and(|known| known.contains(stat)))
    }

    /// (what to filter for, the modifiers that the site has no filter for)
    pub fn filters(&mut self, class: &str, mods: &[String]) -> Result<(Vec<Filter>, Vec<String>)> {
        let (stats, mut found, mut unknown) = (self.stat_ids()?, vec![], vec![]);
        let kind = category(class).unwrap_or("");
        for text in mods {
            let numbers: Vec<f64> = NUMBER.find_iter(text).take(2).filter_map(|n| n.as_str().parse().ok()).collect();
            let turned = text.replace("reduced", "increased");
            let id = [(text, 1.0), (&turned, -1.0)].into_iter().find_map(|(form, sign)| {
                let template = NUMBER.replace_all(form, "#").to_lowercase();
                [template.replace("+#", "#"), template].into_iter().find_map(|name| {
                    let local = kind.starts_with("weapon") && LOCAL_WEAPON.is_match(&name) || kind.starts_with("armour") && LOCAL_ARMOUR.is_match(&name);
                    stats.get(&format!("{name} (local)")).filter(|_| local).or_else(|| stats.get(&name)).map(|id| (id.clone(), sign))
                })
            });
            match id {
                Some((id, sign)) => found.push((id, (!numbers.is_empty()).then(|| numbers.iter().sum::<f64>() / numbers.len() as f64 * sign))),
                None => unknown.push(text.clone()),
            }
        }
        Ok((found, unknown))
    }

    /// {"id", "total", "result": ids of the listings, the cheapest first}
    pub fn search(&mut self, query: &Value) -> Result<Value> {
        let url = crate::games::current::search_api(&self.league);
        self.site.get(&url, Some(&json!({"query": query, "sort": {"price": "asc"}})), Some("search"))
    }

    /// The first listings of a search that have a price. item: what the search was for; the listings are then kept to learn what modifiers are worth.
    pub fn listings(&mut self, result: &Value, item: Option<&Item>) -> Result<Vec<Listed>> {
        let ids: Vec<&str> = result["result"].as_array().into_iter().flatten().filter_map(Value::as_str).take(10).collect();
        if ids.is_empty() {
            return Ok(vec![]);
        }
        let url = format!("{TRADE}/fetch/{}?query={}", ids.join(","), result["id"].as_str().unwrap_or(""));
        let mut data = self.site.get(&url, None, Some("fetch"))?;
        let entries = data["result"].as_array_mut().map(std::mem::take).unwrap_or_default();
        if let Some(item) = item.filter(|item| item.rarity != "Unique") {
            worth::note(self, &item.class, &entries, Some(&sales::identity(item)), None)?;
        }
        let mut found = vec![];
        for entry in entries {
            if let Some(worth) = self.worth(&entry)? {
                found.push(Listed { entry, worth });
            }
        }
        Ok(found)
    }

    /// What a listing asks in exalted, None without a price that can be compared.
    pub fn worth(&mut self, entry: &Value) -> Result<Option<f64>> {
        let price = &entry["listing"]["price"];
        let Some(amount) = price["amount"].as_f64() else { return Ok(None) };
        Ok(self.rate(price["currency"].as_str().unwrap_or(""))?.filter(|&rate| rate != 0.0).map(|rate| amount * rate))
    }

    /// The name under which a price is kept. Change it with the way of searching, or old prices stay for days.
    pub fn gear_key(item: &Item) -> String {
        let how =
            if item.rarity == "Unique" { "by key modifiers, from the cheap quarter, cheap uniques on the site " } else { "by key modifiers, from the cheap quarter " };
        how.to_owned() + &bare(&item.text)
    }

    /// Estimate from the cheapest instant-buyout listings with similar modifiers; a unique from poe.ninja unless it is cheap there.
    pub fn gear(&mut self, item: &Item) -> Result<Option<Price>> {
        self.remember(&Self::gear_key(item), |market| if item.rarity == "Unique" { market.unique_price(item) } else { market.estimate(item) })
    }

    fn unique_price(&mut self, item: &Item) -> Result<Option<Price>> {
        let known = self.unique(item)?;
        if known.as_ref().and_then(|k| k.typical).is_some_and(|typical| typical >= NINJA_FLOOR) {
            return Ok(known);
        }
        let asked = self.estimate(item)?;
        Ok(if asked.as_ref().is_some_and(|a| a.typical.is_some()) { asked } else { known.or(asked) })
    }

    fn key(&self, name: &str) -> String {
        hash(&format!("{}{name}", self.league))
    }

    fn fresh(&self, name: &str) -> Option<&Cached> {
        self.cache.get(&self.key(name)).filter(|kept| {
            let cheap = kept.price.as_ref().and_then(|p| p.typical).is_some_and(|typical| typical < 2.0);
            self.site.clock.now() - kept.time < if cheap { CHEAP_HOURS } else { HOURS } * 3600.0
        })
    }

    pub fn remembers(&self, name: &str) -> bool {
        self.fresh(name).is_some()
    }

    /// The price that was kept last under this name, however old.
    pub fn kept_price(&self, name: &str) -> Option<&Price> {
        self.cache.get(&self.key(name))?.price.as_ref()
    }

    /// The next remember() of this name asks again.
    pub fn forget(&mut self, name: &str) {
        self.cache.remove(&self.key(name));
    }

    /// The price kept under this name, or the one load() finds, which is kept for some hours.
    pub fn remember(&mut self, name: &str, load: impl FnOnce(&mut Self) -> Result<Option<Price>>) -> Result<Option<Price>> {
        if let Some(kept) = self.fresh(name).filter(|kept| self.skim || !kept.price.as_ref().is_some_and(|p| p.skimmed)) {
            return Ok(kept.price.clone());
        }
        let now = self.site.clock.now();
        let price = load(self)?.map(|price| Price { at: Some(now), ..price });
        let entry = json!({"time": self.site.clock.now(), "price": price});
        store::put(self.cache_file(), &Map::from_iter([(self.key(name), entry)]), Put { days: Some(CHEAP_HOURS / 24.0), ..Put::default() })?;
        self.cache = self.cached_prices()?; // with what other programs have found since
        Ok(price)
    }

    fn estimate(&mut self, item: &Item) -> Result<Option<Price>> {
        let Some(query) = base_query(item) else { return Ok(None) };
        let mut attempts = vec![];
        if item.rarity == "Unique" {
            attempts.push((query, "same unique, any rolls".to_owned()));
        } else if trial_key(item) {
            attempts.push((query, format!("the same key, item level {} or higher", item.ilvl)));
        } else {
            let best = rolls::best_rolls(&item.class, &self.pob);
            let (mut steps, unknown) = rolls::similar(self, item, 0.8, &best)?;
            let count = |step: &rolls::Step| step.stats[0]["filters"].as_array().map_or(0, Vec::len);
            if count(&steps[0]) == 0 {
                if of(&MORE, &item.class).is_none() {
                    return Ok(None);
                }
                steps.truncate(1);
                steps[0].how = "the same base, any modifiers".into();
            }
            // with many mods an exact match is rare, so start with the next step: fewer searches against the limit
            if count(&steps[0]) >= 5 && steps.len() > 1 {
                steps.remove(0);
            }
            for step in steps {
                let mut query = query.clone();
                query["stats"] = step.stats.into_iter().chain(unused(item)).collect();
                attempts.push((query, if unknown.is_empty() { step.how } else { format!("{}; {} not searchable", step.how, unknown.len()) }));
            }
        }
        let last = attempts.len() - 1;
        for (n, (query, how)) in attempts.into_iter().enumerate() {
            let result = self.search(&query)?;
            let total = result["total"].as_u64().unwrap_or(0);
            if total < 4 && n < last {
                continue;
            }
            if self.skim && item.rarity != "Unique" && total > MANY {
                let how = how + "; so many that they were not read";
                return Ok(Some(Price { matches: Some(total), how, low: Some(1.0), typical: Some(1.0), skimmed: true, ..Price::default() }));
            }
            return self.summed(&result, how, item).map(Some);
        }
        Ok(None)
    }

    /// What the cheapest listings of a search ask.
    pub fn summed(&mut self, result: &Value, mut how: String, item: &Item) -> Result<Price> {
        let listed = self.listings(result, Some(item))?;
        let part = uses_left(item).unwrap_or(1.0);
        let mut values: Vec<f64> = listed.iter().map(|l| l.worth * part).collect();
        values.sort_by(f64::total_cmp);
        let total = result["total"].as_u64().unwrap_or(values.len() as u64);
        if part < 1.0 && !values.is_empty() {
            how += &format!("; unused ones, of which it has {:.0}% of the uses left", part * 100.0);
        }
        let Some(typical) = asking(&values, total) else { return Ok(Price { matches: Some(0), how, ..Price::default() }) };
        if item.rarity != "Unique" {
            worth::keep_whole(self, &item.class, &listed.iter().map(|l| (l.entry.clone(), l.worth)).collect::<Vec<_>>(), typical);
        }
        let offers = listed
            .iter()
            .map(|Listed { entry, worth }| {
                let (listing, price) = (&entry["listing"], &entry["listing"]["price"]);
                let text = |value: &Value| value.as_str().unwrap_or("").to_owned();
                Offer {
                    worth: *worth,
                    amount: price["amount"].as_f64().unwrap_or(0.0),
                    currency: text(&price["currency"]),
                    ilvl: entry["item"]["ilvl"].as_u64().map(|l| l as u32),
                    seller: text(&listing["account"]["name"]),
                    listed: text(&listing["indexed"]),
                }
            })
            .collect();
        Ok(Price {
            matches: Some(total),
            how,
            offers,
            low: values.get(1).or(values.first()).copied(),
            typical: Some(typical),
            high: values.last().copied(),
            ..Price::default()
        })
    }
}

/// The same text gives the same name, here and in the Python version.
pub(super) fn hash(text: &str) -> String {
    Sha1::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}
