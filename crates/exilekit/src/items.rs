// SPDX-License-Identifier: AGPL-3.0-only
//! Parse the text PoE2 puts on the clipboard for an item (Ctrl+C or Ctrl+Alt+C).
use regex::Regex;
use std::{collections::HashMap, fs, io, path::Path, sync::LazyLock};

macro_rules! pattern {
    ($name:ident, $text:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).unwrap());
    };
}
pattern!(MARKER, r"(?m)^=====.*$");
pattern!(CELL, r"^===== (\S+) (\d+),(\d+)( \d+x\d+)? =====");
pattern!(NOTE, r"\n-{6,}\nNote: [^\n]*");
pattern!(LINE, r"(?m)^-{6,}$");
pattern!(NUMBER, r"^\+?(\d[\d,.]*)");
pattern!(UNIDENTIFIED, r"^Unidentified( \(Tier \d+\))?$");
pattern!(NOT_EXPLICIT, r"\((rune|implicit|enchant)\)$");
pattern!(SIGNS, r"\((?:crafted|desecrated|fractured|augmented)\)");
pattern!(ROLL_RANGE, r"(\d)\(-?[\d.]+--?[\d.]+\)"); // advanced copy: "38(36-40)"

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Item {
    pub text: String,
    pub class: String,
    pub rarity: String,
    pub name: String,
    pub base: String,
    pub title: String,
    pub ilvl: u32,
    pub quality: u32,
    pub stack: u32,
    pub level: u32,
    pub sockets: usize,
    pub corrupted: bool,
    pub twice: bool,
    /// Evasion and no armour.
    pub evasion: bool,
    pub unidentified: bool,
    /// The explicit modifiers.
    pub mods: Vec<String>,
    /// Those that cannot be changed any more, also in mods.
    pub fractured: Vec<String>,
    /// The price it is listed for: "~price 2 chaos".
    pub note: String,
}

pub fn is_item(text: &str) -> bool {
    text.starts_with("Item Class:") || text.starts_with("Rarity:")
}

/// Item texts from a collector or scanner file; none when there is no file.
///
/// The scanner marks each block "===== tab row,column =====": a big item appears once per cell, so equal texts in touching cells are
/// one item, unless the marker ends with the size of the item ("2x3"). Each cell of a stackable is its own stack. The same text in the
/// same cell is a tab that was scanned twice.
pub fn read_items(path: &Path) -> io::Result<Vec<String>> {
    let text = match fs::read_to_string(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        text => text?.replace('\u{feff}', "").replace("\r\n", "\n"),
    };
    let markers: Vec<_> = MARKER.find_iter(&text).collect();
    let ends = markers.iter().map(|m| m.start()).chain([text.len()]);
    let starts = [("", 0)].into_iter().chain(markers.iter().map(|m| (m.as_str(), m.end())));
    let (mut found, mut cells) = (vec![], HashMap::<(&str, &str), Vec<(i64, i64)>>::new());
    for ((marker, start), end) in starts.zip(ends) {
        let block = text[start..end].trim();
        if !is_item(block) {
            continue;
        }
        if let Some(cell) = CELL.captures(marker) {
            let tab = cell.get(1).unwrap().as_str();
            if tab.starts_with("gone") {
                continue; // marked in the stash window as no longer in the tab
            }
            let (row, column) = (cell[2].parse().unwrap_or(0), cell[3].parse().unwrap_or(0));
            let reach = if block.contains("Stack Size:") || cell.get(4).is_some() { 0 } else { 1 };
            let seen = cells.entry((tab, block)).or_default();
            let touching = seen.iter().any(|(r, c)| (row - r).abs() + (column - c).abs() <= reach);
            seen.push((row, column));
            if touching {
                continue;
            }
        }
        found.push(block.to_owned());
    }
    Ok(found)
}

/// The text without the price note: the same item before and after it was listed or its price changed.
pub fn bare(text: &str) -> String {
    NOTE.replace_all(&text.replace("\r\n", "\n"), "").trim().to_owned()
}

pub fn parse(text: &str) -> Item {
    let unix = text.replace("\r\n", "\n");
    let sections: Vec<Vec<&str>> = LINE.split(&unix).map(|s| s.split('\n').map(str::trim).filter(|l| !l.is_empty()).collect()).collect();
    let body: Vec<&str> = sections[1..].concat();
    let (mut class, mut rarity, mut names) = ("", "", vec![]);
    for line in &sections[0] {
        match line.split_once(':') {
            Some(("Item Class", value)) => class = value.trim(),
            Some(("Rarity", value)) => rarity = value.trim(),
            _ => names.push(*line),
        }
    }
    let number = |label: &str| {
        let digits = body.iter().find_map(|line| {
            let rest = line.strip_prefix(label)?;
            NUMBER.captures(rest.strip_prefix(": ").or_else(|| rest.strip_prefix(' ').filter(|_| label.contains(':')))?)
        });
        digits.and_then(|found| found[1].replace([',', '.'], "").parse().ok()).unwrap_or(0)
    };
    let begins = |start: &str| body.iter().any(|line| line.starts_with(start));
    let twice = body.contains(&"Twice Corrupted");
    let base = names.last().copied().unwrap_or("?");
    let (mods, fractured) = explicit(&sections, text);
    Item {
        class: class.into(),
        rarity: rarity.into(),
        name: names.first().copied().unwrap_or("?").into(),
        // the game puts it before the base when quality or sockets are above the usual
        base: if rarity == "Normal" { base.strip_prefix("Exceptional ").unwrap_or(base) } else { base }.into(),
        title: if names.is_empty() { "?".into() } else { names.join(", ") },
        ilvl: number("Item Level"),
        quality: number("Quality"),
        stack: number("Stack Size").max(1),
        // "Requires: Level 70, 121 Dex" in the game, "Level: 70" in older texts and for gems
        level: Some(number("Level")).filter(|&level| level > 0).unwrap_or_else(|| number("Requires: Level")),
        sockets: body.iter().filter_map(|line| line.strip_prefix("Sockets:")).map(|s| s.split_whitespace().count()).sum(),
        corrupted: twice || body.contains(&"Corrupted"),
        twice,
        evasion: begins("Evasion Rating:") && !begins("Armour:"),
        unidentified: body.iter().any(|line| UNIDENTIFIED.is_match(line)),
        note: body.iter().find_map(|line| line.strip_prefix("Note: ")).unwrap_or("").into(),
        mods,
        fractured,
        text: text.into(),
    }
}

/// (the explicit modifiers, those of them that are fractured): everything after "Item Level", without implicits, runes and enchants.
fn explicit(sections: &[Vec<&str>], text: &str) -> (Vec<String>, Vec<String>) {
    let (mut mods, mut fractured) = (vec![], vec![]);
    let level = sections.iter().skip(1).position(|s| s.iter().any(|l| l.starts_with("Item Level:")));
    let Some(level) = level else { return (mods, fractured) };
    // advanced copy marks every modifier with a header; anything else there is help or flavour text
    let headed = text.contains("{ ");
    for section in &sections[level + 2..] {
        let mut header = "";
        for &line in section {
            if line.starts_with('{') {
                header = line;
                continue;
            }
            let other = ["Note:", "\"", "Unidentified", "Item Level:"].iter().any(|start| line.starts_with(start))
                || ["Corrupted", "Twice Corrupted", "Mirrored"].contains(&line);
            if other || headed && !header.contains("Modifier") || header.contains("Implicit") || NOT_EXPLICIT.is_match(line) {
                continue;
            }
            let plain = SIGNS.replace_all(line, "");
            let plain = ROLL_RANGE.replace_all(plain.split(" \u{2014} ").next().unwrap_or(""), "$1").trim().to_owned();
            if header.contains("Fractured") || line.contains("(fractured)") {
                fractured.push(plain.clone());
            }
            mods.push(plain);
        }
    }
    (mods, fractured)
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn the_needed_level_is_read_in_every_form() {
        let level = |line: &str| parse(&format!("Item Class: Rings\nRarity: Rare\nDire Loop\nRuby Ring\n--------\n{line}\n--------\nItem Level: 80")).level;
        assert_eq!(["Requires: Level 70, 121 Dex", "Requires: Level 48", "Level: 19", "Requires: 20 Dex"].map(level), [70, 48, 19, 0]);
    }
}
