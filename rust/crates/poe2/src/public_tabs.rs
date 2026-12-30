//! The public stash tabs of an account, read from the trade site: what is in them, with its price if it has one. Nothing is sent to the game.
//! Making tabs of the app from them is not ported yet.
use crate::{
    trade::{Error, KINDS, Market, Result, TRADE, clean, mods, quality},
    util::{general, quote},
};
use regex::Regex;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
    sync::LazyLock,
};

/// Listings in one answer of the site.
const PAGE: usize = 10;
const RULE: &str = "\n--------\n";
/// The key is the name in older versions of Path of Building; in newer ones it is an id and the name is the first field.
static BASE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"itemBases\["([^"]+)"\]\s*=\s*\{\s*(?:name = "([^"]+)",\s*)?type = "([^"]+)"(?:,\s*subType = "([^"]+)")?"#).unwrap());
/// Other searches for the same, which name other listings.
const ORDERS: [(&str, &str); 3] = [("price", "desc"), ("indexed", "asc"), ("indexed", "desc")];

/// The item class for the kind of item the site names, which is written like Path of Building's.
pub fn class_of(kind: &str) -> &str {
    if kind == "Shield" { "Shields" } else { KINDS.iter().rev().find(|k| k.item == kind).map_or(kind, |k| k.class) }
}

/// {base type: item class as the game writes it}
pub type Bases = HashMap<String, String>;

/// From the data of Path of Building; empty without it.
pub fn bases(pob: &Path) -> Bases {
    let mut found = Bases::new();
    for file in fs::read_dir(pob.join("Data").join("Bases")).into_iter().flatten().flatten() {
        let text = fs::read_to_string(file.path()).unwrap_or_default();
        for base in BASE.captures_iter(&text) {
            let sub = base.get(4).map_or("", |sub| sub.as_str());
            let class = if &base[3] == "Flask" && ["Life", "Mana"].contains(&sub) { format!("{sub} Flasks") } else { class_of(&base[3]).into() };
            found.insert(base.get(2).unwrap_or(base.get(1).expect("a key")).as_str().into(), class);
        }
    }
    found
}

fn words(value: &Value) -> Option<&str> {
    value.as_str().filter(|text| !text.is_empty())
}

/// A listing as the text the game copies.
pub fn text_of(entry: &Value, known: &Bases) -> String {
    let (item, price, currency) = (&entry["item"], &entry["listing"]["price"], entry["item"]["frameType"] == 5);
    let properties: Vec<&Value> = item["properties"].as_array().into_iter().flatten().collect();
    let kind = || clean(properties.iter().rev().find(|p| p["type"] == 109).and_then(|p| p["name"].as_str()).unwrap_or(""));
    let class = if currency {
        "Stackable Currency".into()
    } else {
        item["baseType"].as_str().and_then(|base| known.get(base).cloned()).unwrap_or_else(|| class_of(&kind()).into())
    };
    let mut head = vec![format!("Item Class: {class}"), format!("Rarity: {}", item["rarity"].as_str().unwrap_or(if currency { "Currency" } else { "Normal" }))];
    head.extend([words(&item["name"]), words(&item["typeLine"]).or(words(&item["baseType"]))].into_iter().flatten().map(str::to_owned));
    let mut stats: Vec<String> = item["stackSize"].as_u64().filter(|&count| count > 0).map(|count| format!("Stack Size: {count}")).into_iter().collect();
    stats.extend(Some(quality(item)).filter(|&quality| quality > 0).map(|quality| format!("Quality: +{quality}%")));
    for prop in &properties {
        let name = clean(prop["name"].as_str().unwrap_or(""));
        if let (true, Some(shown)) = (["Evasion Rating", "Armour", "Energy Shield"].contains(&name.as_str()), prop["values"][0][0].as_str()) {
            stats.push(format!("{name}: {shown}"));
        }
    }
    let mut sections = vec![head, stats];
    sections.push(item["sockets"].as_array().filter(|s| !s.is_empty()).map(|s| format!("Sockets: {}", vec!["S"; s.len()].join(" "))).into_iter().collect());
    sections.push(item["ilvl"].as_u64().filter(|&level| level > 0).map(|level| format!("Item Level: {level}")).into_iter().collect());
    let tagged = |field: &str, tag: &str| mods(item, field).into_iter().map(|line| line + tag).collect::<Vec<_>>();
    sections.extend([("enchantMods", " (enchant)"), ("runeMods", " (rune)"), ("implicitMods", " (implicit)")].map(|(field, tag)| tagged(field, tag)));
    let mark = |line: &Value| ["fractured", "desecrated", "crafted"].iter().find(|kind| line["flags"][**kind] == true).map_or(String::new(), |kind| format!(" ({kind})"));
    let marks: Vec<String> = item["explicitMods"].as_array().into_iter().flatten().map(mark).collect();
    let explicit = mods(item, "explicitMods").into_iter().zip(marks).map(|(line, mark)| line + &mark).collect();
    sections.push([tagged("fracturedMods", " (fractured)"), explicit, tagged("craftedMods", ""), tagged("desecratedMods", " (desecrated)")].concat());
    let when = |said: bool, line: &str| if said { vec![line.to_owned()] } else { vec![] };
    sections.push(when(item["identified"] == false, "Unidentified"));
    sections.push(when(item["corrupted"] == true, "Corrupted"));
    if let (Some(amount), Some(unit)) = (price["amount"].as_f64(), price["currency"].as_str()) {
        sections.push(vec![format!("Note: {} {} {unit}", words(&price["type"]).unwrap_or("~price"), general(amount, 6))]);
    }
    sections.iter().filter(|lines| !lines.is_empty()).map(|lines| lines.join("\n")).collect::<Vec<_>>().join(RULE)
}

/// How far the reading is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    /// The site refuses for so many seconds, which are waited out.
    Limit { wait: f64 },
    /// So many of the listings are named.
    Listing { done: usize, total: usize },
    /// So many of them are read.
    Public { done: usize, total: usize },
}

/// {listing: (when it was read, its price)}
pub type Seen = HashMap<String, (f64, Value)>;

struct Reading<'a> {
    market: &'a mut Market,
    say: &'a mut dyn FnMut(Step),
    account: &'a str,
    ids: Vec<String>,
    named: HashSet<String>,
    total: usize,
    last: String,
}

impl Reading<'_> {
    fn patient(&mut self, url: &str, body: Option<&Value>, policy: &str) -> Result<Value> {
        loop {
            match self.market.site.get(url, body, Some(policy)) {
                Err(Error::Limited { wait, .. }) => {
                    (self.say)(Step::Limit { wait });
                    self.market.site.clock.sleep(wait + 1.0);
                }
                answer => return answer,
            }
        }
    }

    /// (how many there are, how many of them were named)
    fn search(&mut self, levels: Option<(u32, u32)>, order: (&str, &str)) -> Result<(usize, usize)> {
        // without "sale_type" the site shows only what has a price
        let mut filters = json!({"trade_filters": {"filters": {"account": {"input": self.account}, "sale_type": {"option": "any"}}}});
        if let Some((low, high)) = levels {
            filters["type_filters"] = json!({"filters": {"ilvl": {"min": low, "max": high}}});
        }
        let query = json!({"query": {"status": {"option": "any"}, "stats": [{"type": "and", "filters": []}], "filters": filters}, "sort": {order.0: order.1}});
        let url = format!("{TRADE}/search/poe2/{}", quote(&self.market.league));
        let result = self.patient(&url, Some(&query), "search")?;
        let found: Vec<String> = result["result"].as_array().into_iter().flatten().filter_map(|id| id.as_str().map(str::to_owned)).collect();
        let (count, named) = (result["total"].as_u64().unwrap_or(0) as usize, found.len());
        for id in found {
            if self.named.insert(id.clone()) {
                self.ids.push(id);
            }
        }
        if let Some(id) = words(&result["id"]) {
            self.last = id.into();
        }
        (self.say)(Step::Listing { done: self.ids.len(), total: self.total.max(count) });
        Ok((count, named))
    }

    /// A search names only so many listings: the item levels are halved until each half fits.
    fn narrow(&mut self, low: u32, high: u32) -> Result<()> {
        let (count, named) = self.search(Some((low, high)), ("price", "asc"))?;
        if count <= named {
            return Ok(());
        }
        if low < high {
            let middle = (low + high) / 2;
            self.narrow(low, middle)?;
            return self.narrow(middle + 1, high);
        }
        // one item level with more than fit: from other ends
        ORDERS.iter().try_for_each(|&order| self.search(Some((low, high)), order).map(drop))
    }
}

/// (what the site shows of this account, how many it says there are). Waits out the limits. The listings that are not in seen are read
/// first, then those read longest ago, so that what is new shows soon and a stopped import goes on where it was. got: is told each answer.
pub fn listings(market: &mut Market, account: &str, seen: &mut Seen, say: &mut dyn FnMut(Step), got: &mut dyn FnMut(&[Value])) -> Result<(Vec<Value>, usize)> {
    let mut reading = Reading { market, say, account, ids: vec![], named: HashSet::new(), total: 0, last: String::new() };
    let (total, named) = reading.search(None, ("price", "asc"))?;
    reading.total = total;
    if total > named {
        reading.narrow(1, 100)?;
        for order in ORDERS {
            // what has no item level, as currency
            if reading.ids.len() >= total {
                break;
            }
            reading.search(None, order)?;
        }
    }
    let mut wanted = reading.ids.clone();
    wanted.sort_by(|a, b| [a, b].map(|id| seen.get(id).map_or(0.0, |s| s.0)).into_iter().reduce(|a, b| a - b).unwrap_or(0.0).total_cmp(&0.0));
    let mut found = HashMap::new();
    for asked in wanted.chunks(PAGE) {
        (reading.say)(Step::Public { done: found.len(), total: wanted.len() });
        let url = format!("{TRADE}/fetch/{}?query={}", asked.join(","), reading.last);
        let mut page = reading.patient(&url, None, "fetch")?;
        let entries = page["result"].as_array_mut().map(std::mem::take).unwrap_or_default();
        let there: Vec<(&String, Value)> = asked.iter().zip(entries).filter(|(_, entry)| !entry.is_null()).collect(); // null for one that is gone by now
        for (name, entry) in &there {
            seen.insert((*name).clone(), (reading.market.site.clock.now(), entry["listing"]["price"].clone()));
        }
        got(&there.iter().map(|(_, entry)| entry.clone()).collect::<Vec<_>>());
        found.extend(there);
    }
    let count = wanted.len().max(total);
    Ok((reading.ids.iter().filter_map(|id| found.remove(id)).collect(), count))
}
