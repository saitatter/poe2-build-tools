// SPDX-License-Identifier: AGPL-3.0-only
//! The public stash tabs of an account, read from the trade site: what is in them, with its price if it has one. Nothing is sent to the game.
//! Making tabs of the app from them is not ported yet.
use crate::{
    trade::{Error, KINDS, Market, Result, TRADE, clean, mods, quality},
    util::general,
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
        let base = item["baseType"].as_str().unwrap_or("");
        // the history of the sales names no kind for a waystone
        known.get(base).cloned().unwrap_or_else(|| if base.starts_with("Waystone (") { "Waystones".into() } else { class_of(&kind()).into() })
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
                    self.market.site.sleep(wait + 1.0);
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
        let url = crate::games::current::search_api(&self.market.league);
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
pub fn listings(
    market: &mut Market,
    account: &str,
    seen: &mut Seen,
    say: &mut dyn FnMut(Step),
    got: &mut dyn FnMut(&mut Market, &[Value]),
) -> Result<(Vec<Value>, usize)> {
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
        got(reading.market, &there.iter().map(|(_, entry)| entry.clone()).collect::<Vec<_>>());
        found.extend(there);
    }
    let count = wanted.len().max(total);
    Ok((reading.ids.iter().filter_map(|id| found.remove(id)).collect(), count))
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LeftEntry {
    pub title: String,
    pub text: String,
    pub tab: String,
    pub asked: Option<f64>,
    pub time: f64,
}

pub fn tab_name(entry: &Value) -> String {
    let raw = entry["listing"]["stash"]["name"].as_str().unwrap_or("");
    let clean: String = raw.chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')).collect();
    let trimmed: String = clean.trim().chars().take(20).collect();
    format!("public {}", if trimmed.is_empty() { "tab" } else { &trimmed })
}

/// (the items that are not in the public tabs any more, public tabs that the site no longer shows). Ask before save().
pub fn changes(open_path: &Path, entries: &[Value], known: &Bases, now: f64) -> crate::store::Result<(Vec<LeftEntry>, Vec<String>)> {
    use crate::{
        items::parse,
        stash_jobs,
        stash_tab::{self, SameKey},
        store,
    };
    let now_set: HashSet<SameKey> = entries.iter().map(|entry| stash_tab::same_item(&parse(&text_of(entry, known)))).collect();
    let shown: HashSet<String> = entries.iter().map(tab_name).collect();
    let (mut left, mut missing) = (vec![], vec![]);
    for (name, (path, prices)) in stash_jobs::tabs(open_path) {
        if !name.starts_with("public ") {
            continue;
        }
        if !shown.contains(&name) {
            missing.push(name);
            continue;
        }
        let rates: std::collections::BTreeMap<String, f64> = prices
            .and_then(|p| store::load(p).ok())
            .and_then(|v| v["rates"].as_object().cloned())
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| Some((k, v.as_f64()?)))
            .collect();
        for (_, _, _, _, text) in stash_tab::read_scan(&path).unwrap_or_default() {
            let item = parse(&text);
            if !now_set.contains(&stash_tab::same_item(&item)) {
                left.push(LeftEntry { title: item.title, text: item.text, tab: name.clone(), asked: stash_tab::noted(&item.note, &rates), time: now });
            }
        }
    }
    let file = stash_tab::left_file(open_path);
    let mut waiting: Vec<Value> = store::load(&file)?["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|e| !now_set.contains(&stash_tab::same_item(&parse(e["text"].as_str().unwrap_or("")))))
        .collect();
    let existing: HashSet<SameKey> = waiting.iter().map(|e| stash_tab::same_item(&parse(e["text"].as_str().unwrap_or("")))).collect();
    for entry in &left {
        if !existing.contains(&stash_tab::same_item(&parse(&entry.text))) {
            waiting.push(json!(entry));
        }
    }
    store::save(file, &json!({"items": waiting}))?;
    Ok((left, missing))
}

/// Writes each stash tab as a tab of the window. Returns {name of the tab: number of items}.
pub fn save(
    market: &mut Market,
    open_path: &Path,
    entries: &[Value],
    known: &Bases,
    get: &dyn Fn(&str) -> Option<Vec<u8>>,
    say: &mut dyn FnMut(Value),
    partial: bool,
) -> Result<HashMap<String, usize>> {
    use crate::{
        affixes,
        items::{bare, parse},
        stash_icons, stash_jobs,
        stash_tab::{self, SameKey, ScanRow},
        store,
        trade::sales,
        triage,
    };
    let dir = open_path.parent().unwrap_or(Path::new("."));
    let folder = dir.join("tabs");
    let icons_dir = dir.join("icons").join("items");
    let mut addresses: Vec<String> = entries.iter().filter_map(|e| e["item"]["icon"].as_str().map(str::to_owned)).collect();
    addresses.sort();
    addresses.dedup();
    let mut art = HashMap::new();
    for (n, address) in addresses.iter().enumerate() {
        let path = stash_icons::item_picture(address, &icons_dir, get);
        art.insert(address.clone(), path);
        say(json!({"phase": "pictures", "done": n + 1, "total": addresses.len()}));
    }

    let mut tabs: HashMap<String, Vec<ScanRow>> = HashMap::new();
    let mut pictures: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut sent = vec![];
    for entry in entries {
        let stash = &entry["listing"]["stash"];
        let name = tab_name(entry);
        let y = stash["y"].as_u64().unwrap_or(0) as usize;
        let x = stash["x"].as_u64().unwrap_or(0) as usize;
        let h = entry["item"]["h"].as_u64().unwrap_or(1) as usize;
        let w = entry["item"]["w"].as_u64().unwrap_or(1) as usize;
        let text = text_of(entry, known);
        sent.push((text.clone(), entry["item"].clone()));
        tabs.entry(name.clone()).or_default().push((y, x, h, w, text));
        if let Some(Some(pic)) = entry["item"]["icon"].as_str().and_then(|addr| art.get(addr)) {
            let rel = pic.strip_prefix(dir).map_or_else(|_| pic.to_string_lossy().into_owned(), |r| format!("../{}", r.to_string_lossy().replace('\\', "/")));
            pictures.entry(name).or_default().insert(format!("{y},{x}"), rel);
        }
    }
    let _ = fs::create_dir_all(&folder);
    affixes::keep(dir, &sent, partial)?;
    sales::keep_items(dir, &market.league, &sent)?;
    let rates = match (market.divine(), market.rate("chaos")) {
        (Ok(Some(d)), Ok(Some(c))) => json!({"divine": d, "chaos": c}),
        (Ok(Some(d)), _) => json!({"divine": d}),
        _ => json!({}),
    };

    let mut elsewhere: HashMap<String, HashSet<SameKey>> = HashMap::new();
    if partial {
        let have: HashMap<String, HashSet<SameKey>> = stash_jobs::tabs(open_path)
            .into_iter()
            .filter(|(n, _)| n.starts_with("public "))
            .map(|(n, (p, _))| {
                let set = stash_tab::read_scan(&p).unwrap_or_default().into_iter().map(|r| stash_tab::same_item(&parse(&r.4))).collect();
                (n, set)
            })
            .collect();
        for name in tabs.keys() {
            let other: HashSet<SameKey> = have.iter().filter(|(k, _)| *k != name).flat_map(|(_, set)| set.iter().cloned()).collect();
            elsewhere.insert(name.clone(), other);
        }
    }

    let now = market.site.clock.now();
    let mut counts = HashMap::new();
    for (name, mut items) in tabs {
        items.sort_by(|a, b| (a.0, a.1, a.2, a.3, &a.4).cmp(&(b.0, b.1, b.2, b.3, &b.4)));
        let path = folder.join(&name);
        let txt_path = folder.join(format!("{name}.txt"));
        let icons_doc = folder.join(format!("{name}.icons"));
        if partial {
            let empty = HashSet::new();
            let added = stash_tab::add(&txt_path, &items, elsewhere.get(&name).unwrap_or(&empty)).map_err(|e| Error::Store(e.to_string()))?;
            let mut cur_icons = store::load(&icons_doc)?;
            if !cur_icons.is_object() {
                cur_icons = json!({});
            }
            if let Some(tab_pics) = pictures.get(&name) {
                for (r, c) in added {
                    let k = format!("{r},{c}");
                    if let Some(v) = tab_pics.get(&k) {
                        cur_icons[k] = json!(v);
                    }
                }
            }
            store::save(&icons_doc, &cur_icons)?;
            items = stash_tab::read_scan(&txt_path).unwrap_or_default();
        } else {
            store::save(&icons_doc, &json!(pictures.get(&name).cloned().unwrap_or_default()))?;
            let body: String = items.iter().map(|(r, c, h, w, t)| format!("===== public {r},{c} {h}x{w} =====\n{t}\n")).collect();
            fs::write(&txt_path, body).map_err(|e| Error::Store(e.to_string()))?;
        }
        let priced = store::load(&path)?;
        let here: HashSet<String> = items.iter().map(|i| bare(&i.4)).collect();
        let now_by_same: HashMap<SameKey, String> = here.iter().map(|t| (stash_tab::same_item(&parse(t)), t.clone())).collect();
        let mut kept: Vec<Value> = vec![];
        for mut old_entry in priced["items"].as_array().cloned().unwrap_or_default() {
            let old_text = old_entry["text"].as_str().unwrap_or("");
            let old_bare = bare(old_text);
            if !here.contains(&old_bare)
                && let Some(new_text) = now_by_same.get(&stash_tab::same_item(&parse(old_text)))
                && !parse(new_text).mods.is_empty()
            {
                old_entry["text"] = json!(new_text);
                old_entry["craft"] = Value::Null;
            }
            if here.contains(&bare(old_entry["text"].as_str().unwrap_or(""))) {
                kept.push(old_entry);
            }
        }
        let old_set: HashSet<String> = kept.iter().filter_map(|d| d["text"].as_str().map(bare)).collect();
        for item in &items {
            if !old_set.contains(&bare(&item.4)) {
                let parsed = parse(&item.4);
                let mut d = triage::detail(Some(market), None, &parsed, None, None, None, "", None, 1.0, None, &[], now);
                d["state"] = json!("waiting");
                kept.push(d);
            }
        }
        let left = kept.iter().filter(|d| d["state"].as_str() != Some("done")).count();
        store::save(&path, &json!({"time": now, "rates": rates, "problem": Value::Null, "left": left, "items": kept}))?;
        counts.insert(name, items.len());
    }
    Ok(counts)
}
