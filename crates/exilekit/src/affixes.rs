// SPDX-License-Identifier: AGPL-3.0-only
//! Name, tier and range of the modifiers of an item, as the game shows them.
//!
//! The trade site sends them with each listing, and the game writes them with Ctrl+Alt+C: those are exact. For any other item the tier is
//! worked out from the value, with Path of Building's data; that is marked, because two modifiers may share one line.
use crate::{
    items::{Item, bare, parse},
    store::{self, Put},
    trade::{
        clean,
        rolls::{rolls_on, tags, template},
    },
    util::general,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
};

macro_rules! pattern {
    ($name:ident, $text:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).unwrap());
    };
}
pattern!(MOD, r#"type = "(Prefix|Suffix)", affix = "([^"]*)", (.*?), statOrder = .*?level = (\d+), group = "([^"]*)", weightKey = \{(.*?)\}, weightVal = \{(.*?)\}"#);
pattern!(NUMBER, r"\d+(?:\.\d+)?");
pattern!(RANGE, r"\((-?\d+(?:\.\d+)?)-(-?\d+(?:\.\d+)?)\)|(\d+(?:\.\d+)?)");
pattern!(HEADER, r#"^\{ (.*?)Modifier(?: "([^"]*)")?(?: \(Tier: (\d+)\))?"#);
pattern!(TAG, r" \((implicit|rune|enchant|fractured|crafted|desecrated)\)$");
pattern!(RUNIC, r"^(?:Runeforged|Runemastered|Runefather's) ");
pattern!(MARKUP, r"\[(?:[^\]|]*\|)?([^\]]*)\]");
pattern!(TIER, r"^([PS])(\d+)$");
pattern!(PLACE, r"\{(\d+)\}");
pattern!(QUOTED, r#""([^"]*)""#);
pattern!(DIGITS, r"\d+");
pattern!(SECTION, r"(?m)^-{6,}$");
pattern!(ROLLED, r"(\d)\(-?[\d.]+--?[\d.]+\)");
pattern!(PROPERTY, r"^[A-Z][\w ]+: ");
pattern!(FOIL, r"(?i)relic|foil");

/// Around the words that the site links and the game underlines.
pub const LINK: char = '\u{e000}';
pub const UNLINK: char = '\u{e001}';
/// With the marks that public_tabs::text_of writes.
const FIELDS: [(&str, &str); 7] = [
    ("enchantMods", " (enchant)"),
    ("runeMods", " (rune)"),
    ("implicitMods", " (implicit)"),
    ("fracturedMods", " (fractured)"),
    ("explicitMods", ""),
    ("craftedMods", ""),
    ("desecratedMods", " (desecrated)"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Side {
    Prefix,
    Suffix,
}

/// A prefix or suffix.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub side: Side,
    pub name: String,
    pub tier: u32,
    #[serde(default)]
    pub level: Option<u32>,
    /// How many tiers there are.
    #[serde(default)]
    pub of: Option<usize>,
    /// Worked out from the value.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub guess: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Line,
    Property,
    Skill,
    Implicit,
    Rune,
    Enchant,
    Mod,
    Fractured,
    Crafted,
    Desecrated,
    Affix,
    Bad,
    Plain,
    Flavour,
}

impl Style {
    fn named(name: &str) -> Self {
        match name {
            "implicit" => Style::Implicit,
            "rune" => Style::Rune,
            "enchant" => Style::Enchant,
            "fractured" => Style::Fractured,
            "crafted" => Style::Crafted,
            "desecrated" => Style::Desecrated,
            _ => Style::Mod,
        }
    }

    /// What a modifier of this style is called in the ledger, None for what is no modifier.
    fn kind(self) -> Option<&'static str> {
        Some(match self {
            Style::Implicit => "implicit",
            Style::Rune => "rune",
            Style::Enchant => "enchant",
            Style::Mod => "explicit",
            Style::Fractured => "fractured",
            Style::Crafted => "crafted",
            Style::Desecrated => "desecrated",
            _ => return None,
        })
    }
}

/// A value of a property and the number of its colour.
pub type Coloured = (String, u64);

#[derive(Debug, Clone, PartialEq)]
pub enum Shown {
    Text(String),
    Affix(Part),
    /// The name of a property and its values.
    Values(String, Vec<Coloured>),
}

pub type Rows = Vec<(Style, Shown)>;

/// A line of an item with its ranges, and the affixes that make it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Line {
    pub shown: String,
    pub parts: Vec<Part>,
}

/// What stands on an item besides its modifiers.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Above {
    pub properties: Vec<(String, Vec<Coloured>)>,
    pub requires: Vec<Coloured>,
    pub skills: Vec<(String, Vec<Coloured>)>,
    pub flavour: Vec<String>,
    /// The kind of its frame.
    pub frame: String,
    /// What stands at the ends of the frame.
    pub sign: String,
}

/// An item as the trade site sent it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sent {
    pub above: Above,
    /// By the line as public_tabs::text_of writes it.
    pub lines: HashMap<String, Line>,
}

/// "Adds 5 to 9 Damage" with [(4, 6), (8, 11)] is "Adds 5(4-6) to 9(8-11) Damage". Unchanged when the numbers do not belong together.
fn ranged(text: &str, ranges: &[(f64, f64)]) -> String {
    let mut numbers: Vec<_> = NUMBER.find_iter(text).collect();
    if numbers.len() != ranges.len() {
        // a number that never changes is in the text too
        let fits = |&(low, high): &(f64, f64)| {
            let mut some = numbers.iter().filter(|n| n.as_str().parse::<f64>().is_ok_and(|n| low <= n && n <= high));
            some.next().filter(|_| some.next().is_none()).copied()
        };
        let Some(found) = ranges.iter().map(fits).collect::<Option<Vec<_>>>() else { return text.into() };
        numbers = found;
    }
    let mut places: Vec<(usize, (f64, f64))> = numbers.iter().map(|n| n.end()).zip(ranges.iter().copied()).filter(|(_, (low, high))| low != high).collect();
    places.sort_by_key(|place| std::cmp::Reverse(place.0));
    let mut out = text.to_owned();
    places.iter().for_each(|(end, (low, high))| out.insert_str(*end, &format!("({}-{})", general(*low, 6), general(*high, 6))));
    out
}

/// Text of the site, "[Attack|Attacks]", with LINK and UNLINK around the words.
fn marked(text: &str) -> String {
    MARKUP.replace_all(text, |found: &regex::Captures| format!("{LINK}{}{UNLINK}", &found[1])).into_owned()
}

pub fn bare_words(text: &str) -> String {
    text.replace([LINK, UNLINK], "")
}

fn list<'a>(value: &'a Value, field: &str) -> impl Iterator<Item = &'a Value> {
    value[field].as_array().into_iter().flatten()
}

fn coloured(value: &Value) -> Coloured {
    (marked(&value[0].as_str().map_or_else(|| value[0].to_string(), str::to_owned)), value[1].as_u64().unwrap_or(0))
}

/// A property; "Lasts {0} Seconds" has its values in the name.
fn filled(prop: &Value) -> Option<(String, Vec<Coloured>)> {
    let values: Vec<Coloured> = list(prop, "values").map(coloured).collect();
    let name = marked(prop["name"].as_str().filter(|_| !values.is_empty())?);
    if prop["displayMode"] != 3 {
        return Some((name, values));
    }
    let value = |found: &regex::Captures| found[1].parse().ok().and_then(|n: usize| values.get(n)).map_or(String::new(), |v| v.0.clone());
    Some((PLACE.replace_all(&name, value).into_owned(), vec![]))
}

/// "Level 78", "114 Dex": the game writes the level behind its name and the others before it.
fn needs(need: &Value) -> Option<Coloured> {
    let (name, (value, colour)) = (need["name"].as_str()?, coloured(&need["values"][0]));
    Some((if name == "Level" { format!("Level {value}") } else { format!("{value} {}", marked(name)) }, colour))
}

pub fn of_listing(item: &Value) -> Sent {
    let sign = ["desecrated", "mutated"].into_iter().find(|sign| item[*sign] == true).unwrap_or("");
    let above = Above {
        properties: list(item, "properties").filter_map(filled).collect(),
        requires: list(item, "requirements").filter_map(needs).collect(),
        skills: list(item, "grantedSkills").filter_map(filled).collect(),
        flavour: list(item, "flavourText").filter_map(Value::as_str).map(|line| line.trim().to_owned()).collect(),
        frame: item["frameTypeId"].as_str().unwrap_or("").into(),
        sign: sign.into(),
    };
    let mut lines = HashMap::new();
    for (field, tag) in FIELDS {
        for found in list(item, field).filter(|found| list(found, "mods").next().is_some()) {
            let said = found["description"].as_str().unwrap_or("");
            let style = ["fractured", "desecrated", "crafted"].into_iter().find(|kind| found["flags"][*kind] == true);
            let mark = if tag.is_empty() { style.map_or(String::new(), |kind| format!(" ({kind})")) } else { tag.into() };
            let (mut parts, mut ranges) = (vec![], Vec::<(f64, f64)>::new());
            for part in list(found, "mods") {
                let end = |value: &Value| value.as_f64().or_else(|| value.as_str()?.parse().ok()).unwrap_or(0.0).abs();
                let ends = list(part, "magnitudes").map(|m| (end(&m["min"]), end(&m["max"]))).map(|(a, b)| (a.min(b), a.max(b)));
                ranges = if ranges.is_empty() { ends.collect() } else { ranges.iter().zip(ends).map(|((a, b), (c, d))| (a + c, b + d)).collect() };
                if let Some(tier) = TIER.captures(part["tier"].as_str().unwrap_or("")) {
                    let side = if &tier[1] == "P" { Side::Prefix } else { Side::Suffix };
                    let (name, level) = (part["name"].as_str().unwrap_or("").into(), part["level"].as_u64().map(|level| level as u32));
                    parts.push(Part { side, name, tier: tier[2].parse().unwrap_or(0), level, of: None, guess: false });
                }
            }
            let (text, shown) = (clean(said) + &mark, ranged(&marked(said), &ranges));
            for (line, shown) in text.split('\n').zip(shown.split('\n')) {
                lines.insert(line.to_owned(), Line { shown: shown.into(), parts: std::mem::take(&mut parts) });
            }
        }
    }
    Sent { above, lines }
}

/// A modifier in the data of Path of Building.
#[derive(Debug, Clone)]
struct Rolled {
    side: Side,
    name: String,
    level: u32,
    ranges: Vec<(f64, f64)>,
    tier: u32,
    of: usize,
}

#[derive(Debug, Default)]
struct Pool {
    /// By the modifier with # for numbers.
    lines: HashMap<String, Vec<Rolled>>,
    tiers: HashMap<(Side, String, u32), usize>,
}

impl Pool {
    /// The modifiers that this class of item can have. It is read once.
    fn of(class: &str, base: &str, pob: &Path) -> Arc<Pool> {
        type Read = HashMap<(String, String, PathBuf), Arc<Pool>>;
        static READ: LazyLock<Mutex<Read>> = LazyLock::new(Mutex::default);
        let base = if class == "Jewels" { base } else { "" };
        let mut read = READ.lock().unwrap_or_else(|broken| broken.into_inner());
        read.entry((class.into(), base.into(), pob.into())).or_insert_with(|| Arc::new(Pool::read(class, base, pob).unwrap_or_default())).clone()
    }

    fn read(class: &str, base: &str, pob: &Path) -> Option<Pool> {
        let (file, tags): (&str, Vec<&str>) = match class {
            "Jewels" => (
                "ModJewel.lua",
                [("Ruby", "strjewel"), ("Emerald", "dexjewel"), ("Sapphire", "intjewel")]
                    .iter()
                    .filter(|(name, _)| *name == base)
                    .map(|(_, tag)| *tag)
                    .chain(["jewel"])
                    .collect(),
            ),
            "Life Flasks" => ("ModFlask.lua", vec!["flask", "life_flask"]),
            "Mana Flasks" => ("ModFlask.lua", vec!["flask", "mana_flask"]),
            "Charms" => ("ModCharm.lua", vec!["utility_flask", "charm"]),
            _ => ("ModItem.lua", tags(class)?.to_vec()),
        };
        let text = fs::read_to_string(pob.join("Data").join(file)).ok()?;
        let (mut groups, mut places) = (Vec::<(String, Vec<Rolled>)>::new(), HashMap::new());
        for found in MOD.captures_iter(&text) {
            let quoted = |n: usize| QUOTED.captures_iter(found.get(n).map_or("", |m| m.as_str())).filter_map(|c| c.get(1)).map(|m| m.as_str()).collect::<Vec<_>>();
            let weights: Vec<f64> = DIGITS.find_iter(&found[7]).filter_map(|w| w.as_str().parse().ok()).collect();
            let ([line], true) = (&quoted(3)[..], rolls_on(&tags, &quoted(6), &weights)) else { continue };
            let ranges = RANGE
                .captures_iter(line)
                .filter_map(|c| {
                    let end = |n: usize| c.get(n).or(c.get(3))?.as_str().parse::<f64>().ok().map(f64::abs);
                    Some((end(1)?.min(end(2)?), end(1)?.max(end(2)?)))
                })
                .collect();
            let side = if &found[1] == "Prefix" { Side::Prefix } else { Side::Suffix };
            let place = *places.entry((template(line), side, found[5].to_owned())).or_insert(groups.len());
            if place == groups.len() {
                groups.push((template(line), vec![]));
            }
            groups[place].1.push(Rolled { side, name: found[2].into(), level: found[4].parse().unwrap_or(0), ranges, tier: 0, of: 0 });
        }
        let mut pool = Pool::default();
        for (line, mut tiers) in groups {
            tiers.sort_by_key(|t| std::cmp::Reverse(t.level));
            let of = tiers.len();
            tiers.iter_mut().zip(1..).for_each(|(rolled, tier)| (rolled.tier, rolled.of) = (tier, of));
            tiers.iter().for_each(|t| {
                pool.tiers.entry((t.side, t.name.clone(), t.tier)).or_insert(of);
            });
            pool.lines.entry(line).or_default().extend(tiers);
        }
        Some(pool)
    }

    /// The line as of_listing() has it, worked out from the value; None when it fits no modifier, or several.
    fn estimate(&self, line: &str) -> Option<Line> {
        let numbers: Vec<f64> = NUMBER.find_iter(line).filter_map(|n| n.as_str().parse().ok()).collect();
        let fits = |m: &&Rolled| m.ranges.len() == numbers.len() && numbers.iter().zip(&m.ranges).all(|(n, (low, high))| low <= n && n <= high);
        let mut fits = self.lines.get(&template(line))?.iter().filter(fits);
        let Rolled { side, name, level, ranges, tier, of } = fits.next().filter(|_| fits.next().is_none())?;
        Some(Line { shown: ranged(line, ranges), parts: vec![Part { side: *side, name: name.clone(), tier: *tier, of: Some(*of), level: Some(*level), guess: true }] })
    }

    /// With how many tiers there are, when Path of Building numbers this one as the site does.
    fn counted(&self, part: Part) -> Part {
        let of = part.of.or_else(|| self.tiers.get(&(part.side, part.name.clone(), part.tier)).copied());
        Part { of, ..part }
    }
}

/// The item as the game shows it. known: what of_listing() gave for this item; pob: the folder of Path of Building.
pub fn rows(text: &str, known: Option<&Sent>, pob: &Path) -> Rows {
    let (item, mut out) = (parse(text), Rows::new());
    let pool = Pool::of(&item.class, &item.base, pob);
    let (rule, said) = (|| (Style::Line, Shown::Text(String::new())), |style: Style, words: &str| (style, Shown::Text(words.into())));
    if let Some(above) = known.map(|known| &known.above) {
        out.push(rule());
        out.extend(above.properties.iter().map(|(name, values)| (Style::Property, Shown::Values(name.clone(), values.clone()))));
        if !above.requires.is_empty() {
            out.extend([rule(), (Style::Property, Shown::Values("Requires".into(), above.requires.clone()))]);
        }
        if !above.skills.is_empty() {
            out.push(rule());
            let all = |values: &[Coloured]| values.iter().map(|(value, _)| bare_words(value)).collect::<Vec<_>>().join(", ");
            out.extend(above.skills.iter().map(|(name, values)| said(Style::Skill, &format!("{name}: {LINK}{}{UNLINK}", all(values)))));
        }
    }
    for section in SECTION.split(&bare(text)).skip(1) {
        let (started, mut header) = (out.len(), None);
        for line in section.lines().map(str::trim).filter(|line| !line.is_empty()) {
            if let Some(found) = HEADER.captures(line) {
                let words: Vec<&str> = found[1].split_whitespace().collect();
                let kind = words.iter().find(|word| ["Implicit", "Fractured", "Crafted", "Desecrated"].contains(word));
                header = Some(kind.map_or(Style::Mod, |kind| Style::named(&kind.to_lowercase())));
                let side = words.iter().find_map(|word| match *word {
                    "Prefix" => Some(Side::Prefix),
                    "Suffix" => Some(Side::Suffix),
                    _ => None,
                });
                if let (Some(side), Some(tier)) = (side, found.get(3).and_then(|tier| tier.as_str().parse().ok())) {
                    let part = Part { side, name: found.get(2).map_or("", |name| name.as_str()).into(), tier, level: None, of: None, guess: false };
                    out.push((Style::Affix, Shown::Affix(pool.counted(part))));
                }
                continue;
            }
            let tag = TAG.captures(line);
            let words = tag.as_ref().map_or(line, |tag| &line[..line.len() - tag[0].len()]);
            let plain = ROLLED.replace_all(words, "$1");
            let style = tag.map(|tag| Style::named(&tag[1])).or(header).or_else(|| item.mods.iter().any(|known| *known == plain).then_some(Style::Mod));
            if let Some(style) = style {
                let guess = || pool.estimate(words).filter(|_| header.is_none() && matches!(style, Style::Mod | Style::Fractured));
                let info = known.and_then(|known| known.lines.get(line)).cloned().or_else(guess).unwrap_or_else(|| Line { shown: words.into(), parts: vec![] });
                out.extend(info.parts.into_iter().map(|part| (Style::Affix, Shown::Affix(pool.counted(part)))));
                out.push((style, Shown::Text(info.shown)));
            } else if PROPERTY.is_match(line) {
                if known.is_none() {
                    out.push(said(Style::Property, line));
                }
            } else {
                out.push(said(if ["Corrupted", "Twice Corrupted", "Unidentified"].contains(&line) { Style::Bad } else { Style::Plain }, line));
            }
        }
        if out.len() > started {
            out.insert(started, rule());
        }
    }
    if let Some(above) = known.map(|known| &known.above).filter(|above| !above.flavour.is_empty()) {
        out.push(rule());
        out.extend(above.flavour.iter().map(|line| said(Style::Flavour, line)));
    }
    out
}

/// A modifier, to learn from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Affixed {
    pub kind: String,
    /// With its ranges.
    pub line: String,
    pub parts: Vec<Part>,
}

/// The modifiers one by one. sent: the item as the trade site sent it.
pub fn structured(text: &str, sent: Option<&Value>, pob: &Path) -> Vec<Affixed> {
    let (mut found, mut parts) = (vec![], vec![]);
    for (style, shown) in rows(text, sent.map(of_listing).as_ref(), pob) {
        match (shown, style.kind()) {
            (Shown::Affix(part), _) => parts.push(part),
            (Shown::Text(line), Some(kind)) => found.push(Affixed { kind: kind.into(), line: bare_words(&line), parts: std::mem::take(&mut parts) }),
            _ => {}
        }
    }
    found
}

/// How the frame of an item is drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub rarity: String,
    /// Whether it is the frame of runeforged items.
    pub runic: bool,
    /// The sign at its ends.
    pub sign: String,
}

pub fn look(item: &Item, rows: &[(Style, Shown)], known: Option<&Sent>) -> Look {
    let (frame, sign) = known.map_or(("", ""), |known| (&known.above.frame, &known.above.sign));
    let base = item.title.rsplit(", ").next().unwrap_or("");
    let rarity = if FOIL.is_match(frame) {
        "Foil"
    } else if frame == "Gem" || item.class.contains("Gems") {
        "Gem"
    } else {
        &item.rarity
    };
    let sign = if sign.is_empty() && rows.iter().any(|(style, _)| *style == Style::Desecrated) { "desecrated" } else { sign };
    Look { rarity: rarity.into(), runic: frame.starts_with("Runic") || RUNIC.is_match(base), sign: sign.into() }
}

/// found: [(text of the item, the item as the site sent it)], whole, so that nothing has to be asked for again when more of it is shown.
/// data: the folder with the database; partial: beside what is there already.
pub fn keep(data: &Path, found: &[(String, Value)], partial: bool) -> store::Result<()> {
    let new: Map<String, Value> = found.iter().map(|(text, item)| (bare(text), item.clone())).collect();
    store::put(data.join("public_items"), &new, Put { replace: !partial, ..Put::default() })
}

/// The item as the site sent it.
pub fn sent(data: &Path, text: &str) -> store::Result<Option<Value>> {
    store::entry(data.join("public_items"), &bare(text))
}
