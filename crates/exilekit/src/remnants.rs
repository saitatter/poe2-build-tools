// SPDX-License-Identifier: AGPL-3.0-only
//! What each choice in the list of a remnant is worth, from the lines that were read on a picture of the screen. The prices are those of
//! poe.ninja; only for skill and support gems, which it does not have, the trade site is asked, once for each. Nothing is sent to the game.
use crate::{
    trade::{Error, Market, Price, Result, TRADE, asking},
    util::round,
};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    sync::LazyLock,
};

/// The choices end at the same place on the right, give or take this share of the height.
const SAME_EDGE: f64 = 0.012;
/// How much of a name has to be read right.
const ALIKE: f64 = 0.84;
/// Lines ending at one edge that make a list, when no name in it has a price.
const UNPRICED: usize = 3;
/// The distance of two rows beside the height of the game: 63 pixels of 1440.
const ROW: f64 = 0.04375;
/// How much higher a row is when its name stands on a second line, below many runes: 45 pixels of 1440.
const SECOND: f64 = 0.03125;
/// So many letters before "Skill Level 20:" are the rune beside it, read as text.
const RUNE: usize = 12;
/// The list says "Verisium Pile" and not how much is in it; poe.ninja has the price of one.
const PILE: &str = "verisiumpile";
const IMAGES: &str = "https://web.poecdn.com";

macro_rules! pattern {
    ($name:ident, $text:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).unwrap());
    };
}
pattern!(REWARD, r"(?i)^\W*([\dli|]+\s*[x\u{d7}]\s|skill\b|support\b|unique\b|uncut\b)"); // how a choice without a price can begin
pattern!(PREFIX, r"(?i)^\W*(skill|support)(\s+level\s+\d+)?\s*:\W*$");
pattern!(STACK, r"^\W*([\dlI|]*)\s*[xX\u{d7}]\s*([A-Z].*)");
pattern!(COUNTED, r"^\W*[\dlI|]+\s*[xX\u{d7}]");
pattern!(UNCUT, r"^uncut(skill|spirit|support)gem");
pattern!(LEVEL, r"(\d+)\D*$");
pattern!(GEM, r"(?i)^\W*(?:skill|support)(?:\s+level\s+(\d+))?\s*:\s*(.+)");
pattern!(BEGIN, r"(?i)(?:skill|support)(?:\s+level\s+\d+)?\s*:");
pattern!(LEVELS, r"(Level \d+)-\d+");

/// A line of text on a picture, in its pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub top: f64,
    /// Where it ends.
    pub right: f64,
    pub text: String,
    /// The runes of the row are above the name and not beside it.
    pub tall: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub name: String,
    /// None when that could not be read.
    pub count: Option<u32>,
    /// The price for all of a stack in exalted, None when it is not known.
    pub low: Option<f64>,
    pub high: Option<f64>,
    pub top: f64,
    /// The right end of the list.
    pub edge: f64,
    /// The name is the second line of the row, see [`Line`].
    pub tall: bool,
}

fn letters(text: &str) -> String {
    text.to_lowercase().chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).collect()
}

/// (how many or None when that could not be read, name) of a choice. The recognition takes a 1 for an l or an I.
fn split(text: &str) -> (Option<u32>, String) {
    match STACK.captures(text) {
        None => (Some(1), text.trim().into()),
        Some(found) => (found[1].replace(['l', 'I', '|'], "1").parse().ok(), found[2].trim().into()),
    }
}

/// The name of a gem without what the last rune before it was read as, such as "ESkill Level 20: Powered by Verisium".
fn without_rune(text: &str) -> &str {
    BEGIN.find(text).filter(|found| found.start() <= RUNE).map_or(text, |found| &text[found.start()..])
}

fn is_pile(name: &str) -> bool {
    ratio(&letters(name), PILE) >= ALIKE
}

/// The longest piece that both have, the first of them: (place in a, place in b, length).
fn longest(a: &[char], b: &[char]) -> (usize, usize, usize) {
    let (mut best, mut before) = ((0, 0, 0), vec![0; b.len() + 1]);
    for (i, one) in a.iter().enumerate() {
        let mut now = vec![0; b.len() + 1];
        for (j, _) in b.iter().enumerate().filter(|(_, other)| *other == one) {
            now[j + 1] = before[j] + 1;
            if now[j + 1] > best.2 {
                best = (i + 1 - now[j + 1], j + 1 - now[j + 1], now[j + 1]);
            }
        }
        before = now;
    }
    best
}

/// How alike two words are, 0 to 1: the letters in pieces that both have in the same order.
pub fn ratio(a: &str, b: &str) -> f64 {
    fn same(a: &[char], b: &[char]) -> usize {
        match longest(a, b) {
            (_, _, 0) => 0,
            (i, j, size) => size + same(&a[..i], &b[..j]) + same(&a[i + size..], &b[j + size..]),
        }
    }
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.is_empty() && b.is_empty() { 1.0 } else { 2.0 * same(&a, &b) as f64 / (a.len() + b.len()) as f64 }
}

/// Large first letters, but for the small words.
fn titled(name: &str) -> String {
    let small = |word: &str| ["of", "the", "to"].contains(&word);
    let word = |word: &str| if small(word) { word.into() } else { word.chars().take(1).flat_map(char::to_uppercase).chain(word.chars().skip(1)).collect::<String>() };
    let brackets = |text: &str| text.split('(').map(word).collect::<Vec<_>>().join("(");
    name.split(' ').map(|part| part.split('-').map(brackets).collect::<Vec<_>>().join("-")).collect::<Vec<_>>().join(" ")
}

#[derive(Debug, Clone, PartialEq)]
pub struct Known {
    /// As poe.ninja has it.
    pub name: String,
    /// (lowest, highest) price: that of a gem without its level is a range.
    pub range: Option<(f64, f64)>,
}

/// values: those of poe.ninja, by name in small letters.
pub fn known_price(name: &str, values: &BTreeMap<String, f64>) -> Option<Known> {
    let plain = letters(name);
    if let Some(gem) = UNCUT.captures(&plain) {
        // poe2wiki: what drops from area level 78 on; the list does not say the level
        let usual = if &gem[1] == "support" { (1, 5) } else { (17, 19) };
        let (low, high) = LEVEL.captures(name).and_then(|level| level[1].parse().ok()).map_or(usual, |level: u32| (level, level));
        let prices: Vec<f64> = (low..=high).filter_map(|level| values.get(&format!("uncut {} gem (level {level})", &gem[1])).copied()).collect();
        let level = if low == high { low.to_string() } else { format!("{low}-{high}") };
        let range = prices.iter().copied().reduce(f64::min).zip(prices.iter().copied().reduce(f64::max));
        return Some(Known { name: format!("Uncut {} Gem (Level {level})", titled(&gem[1])), range });
    }
    if let Some(&each) = values.get("verisium").filter(|_| is_pile(name)) {
        return Some(Known { name: "Verisium Pile".into(), range: Some((each, each)) });
    }
    let names: HashMap<String, &String> = values.keys().filter(|key| key.contains(' ')).map(|key| (letters(key), key)).collect();
    // most names are too short, too long or of other letters to be alike, which is told much faster
    let could = |word: &str| {
        let mut left = [0i32; 128];
        plain.bytes().for_each(|b| left[usize::from(b)] += 1);
        let shared = word
            .bytes()
            .filter(|&b| {
                left[usize::from(b)] -= 1;
                left[usize::from(b)] >= 0
            })
            .count();
        2.0 * shared as f64 >= ALIKE * (word.len() + plain.len()) as f64
    };
    let near = names.iter().filter(|(word, _)| could(word)).map(|(word, key)| (ratio(word, &plain), word, *key)).filter(|(same, ..)| *same >= ALIKE);
    let (.., key) = near.max_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(b.1)))?;
    Some(Known { name: titled(key), range: Some((values[key], values[key])) })
}

/// (name of the gem, its level) of a choice such as "Skill Level 20: Repulsion" or "Support: Concussive Runes".
pub fn gem_of(name: &str) -> Option<(String, Option<u32>)> {
    GEM.captures(name).map(|found| (found[2].trim().into(), found.get(1).and_then(|level| level.as_str().parse().ok())))
}

/// (what the cheapest listings of this gem ask in exalted, the address of its picture or ""). name: a choice as gem_of() knows it.
pub fn gem_price(market: &mut Market, name: &str) -> Result<(Option<f64>, String)> {
    let (wanted, level) = gem_of(name).ok_or_else(|| Error::Wrong(format!("{name} is no gem")))?;
    let names = market.cached("gem names", 168.0, 0.0, |market| {
        let data = market.site.get(&format!("{TRADE}/data/items"), None, Some("data"))?;
        let gems = data["result"].as_array().into_iter().flatten().filter(|group| group["label"] == "Gems");
        Ok(gems.flat_map(|group| group["entries"].as_array().into_iter().flatten()).map(|entry| entry["type"].clone()).collect())
    })?;
    // the site minds the capitals
    let Some(kind) = names.as_array().into_iter().flatten().filter_map(Value::as_str).find(|name| letters(name) == letters(&wanted)) else {
        return Ok((None, String::new()));
    };
    let key = format!("gem with picture {kind} {}", level.map_or("None".into(), |level| level.to_string()));
    let found = market.remember(&key, |market| {
        let mut query = json!({"status": {"option": "securable"}, "type": kind, "stats": [{"type": "and", "filters": []}]});
        if let Some(level) = level {
            query["filters"] = json!({"misc_filters": {"filters": {"gem_level": {"min": level, "max": level}}}});
        }
        let result = market.search(&query)?;
        let listed = market.listings(&result, None)?;
        let mut values: Vec<f64> = listed.iter().map(|l| l.worth).collect();
        values.sort_by(f64::total_cmp);
        let total = result["total"].as_u64().unwrap_or(values.len() as u64);
        let icon = listed.iter().find_map(|l| l.entry["item"]["icon"].as_str()).unwrap_or("").to_owned();
        Ok(Some(Price { matches: Some(total), typical: asking(&values, total), how: "gems of this name".into(), icon: Some(icon), ..Price::default() }))
    })?;
    Ok(found.map_or((None, String::new()), |price| (price.typical, price.icon.unwrap_or_default())))
}

/// The address of the picture the trade site shows for a thing it trades by name, or "".
pub fn picture_address(market: &mut Market, name: &str) -> Result<String> {
    let pictures = market.cached("static pictures", 168.0, 0.0, |market| {
        let data = market.site.get(&format!("{TRADE}/data/static"), None, Some("data"))?;
        let entries = data["result"].as_array().into_iter().flatten().flat_map(|group| group["entries"].as_array().into_iter().flatten());
        Ok(entries.filter_map(|e| Some((letters(e["text"].as_str()?), json!(e["image"].as_str()?)))).collect::<Map<_, _>>().into())
    })?;
    // the list says neither how much of it nor the level of a gem
    let name = LEVELS.replace(name.strip_suffix(" Pile").unwrap_or(name), "$1");
    let address = pictures[letters(&name)].as_str().unwrap_or("");
    Ok(if address.starts_with('/') { format!("{IMAGES}{address}") } else { address.into() })
}

/// The first of the edges with the largest number of rows beside it.
fn widest(edges: impl Iterator<Item = f64>, count: impl Fn(f64) -> usize) -> Option<f64> {
    edges.fold(None, |best: Option<(usize, f64)>, edge| Some((count(edge), edge)).filter(|(n, _)| best.is_none_or(|(most, _)| *n > most)).or(best)).map(|(_, edge)| edge)
}

/// The choices from the top down. high: the height of the picture. The list is told from all other words by its right edge.
pub fn choices(lines: &[Line], values: &BTreeMap<String, f64>, high: f64) -> Vec<Row> {
    let (same, mut lines) = (high * SAME_EDGE, lines.to_vec());
    lines.iter_mut().for_each(|line| line.text = without_rune(&line.text).to_owned());
    // sometimes "Skill:" is read apart from the name
    for before in lines.clone().iter().filter(|line| PREFIX.is_match(&line.text)) {
        lines.retain(|line| line != before);
        for line in lines.iter_mut().filter(|line| (line.top - before.top).abs() <= same && line.right > before.right) {
            line.text = format!("{} {}", before.text, line.text);
        }
    }
    struct Read<'a> {
        line: &'a Line,
        count: Option<u32>,
        name: String,
        known: Option<Known>,
    }
    let read: Vec<Read> = lines
        .iter()
        .map(|line| {
            let (count, name) = split(&line.text);
            let count = count.filter(|_| !is_pile(&name));
            Read { line, count, known: known_price(&name, values), name }
        })
        .collect();
    let beside = |rows: &[&Read], edge: f64| rows.iter().filter(|r| (r.line.right - edge).abs() <= same).count();
    let all: Vec<&Read> = read.iter().collect();
    let mut known: Vec<&Read> = read.iter().filter(|r| r.known.is_some()).collect();
    if known.is_empty() {
        // skills, supports and the like: then the shape of the list tells it
        let edges = read.iter().filter(|r| REWARD.is_match(&r.line.text)).map(|r| r.line.right);
        if let Some(edge) = widest(edges, |edge| beside(&all, edge)).filter(|&edge| beside(&all, edge) >= UNPRICED) {
            known = read.iter().filter(|r| (r.line.right - edge).abs() <= same).collect();
        }
    }
    let mut edges: Vec<f64> = known.iter().map(|r| r.line.right).collect();
    edges.sort_by(|a, b| b.total_cmp(a));
    let Some(edge) = widest(edges.into_iter(), |edge| beside(&known, edge)) else { return vec![] };
    let near: Vec<&Read> = known.into_iter().filter(|r| (r.line.right - edge).abs() <= same).collect();
    let shaped = all.iter().filter(|r| (r.line.right - edge).abs() <= same && REWARD.is_match(&r.line.text)).count();
    if near.len() == 1 && !COUNTED.is_match(&near[0].line.text) && shaped + 1 < UNPRICED {
        return vec![]; // the name of a single orb is on the screen for many reasons
    }
    // Include every reward-shaped line (Skill Level..., Support:..., Nx...) aligned on the same right edge
    // so a single poe.ninja item at the bottom of a skill/support list still includes all skill rows above it.
    let aligned = all.iter().filter(|r| (r.line.right - edge).abs() <= same && (r.known.is_some() || REWARD.is_match(&r.line.text)));
    let (first, last) = aligned.fold((f64::MAX, f64::MIN), |(first, last), r| (first.min(r.line.top), last.max(r.line.top)));
    let room = high * 0.05; // one line above and below the known ones may be a choice without a price
    let inside = |r: &&&Read| (r.line.right - edge).abs() <= same && (first - room..=last + room).contains(&r.line.top) && letters(&r.name).len() >= 4;
    // Of several readings of a row the one with a price counts, then the longest.
    let mut best: Vec<&Read> = vec![];
    for r in all.iter().filter(inside) {
        let worth = |r: &Read| (r.known.is_some(), letters(&r.line.text).len());
        match best.iter_mut().find(|old| (old.line.top - r.line.top).abs() <= high * 0.015) {
            Some(old) if worth(r) > worth(old) => *old = r,
            Some(_) => {}
            None => best.push(r),
        }
    }
    let mut rows: Vec<Row> = best
        .iter()
        .map(|r| {
            let (name, range) = r.known.as_ref().map_or((&r.name, None), |known| (&known.name, known.range));
            let stack = f64::from(r.count.unwrap_or(1).max(1));
            let (low, high) = range.map(|(low, high)| (round(low * stack, 9), round(high * stack, 9))).unzip();
            Row { name: name.clone(), count: r.count, low, high, top: r.line.top, edge, tall: r.line.tall }
        })
        .collect();
    rows.sort_by(|a, b| a.top.total_cmp(&b.top));
    rows
}

/// A line of words `(top, right edge, text)`. The frame of the list is at times read as an apostrophe or a dash after the last word:
/// such marks are left out, because they would move the right edge by which the choices are found.
pub fn line_of(words: &[(f64, f64, String)]) -> Option<Line> {
    let end = words.iter().rposition(|(.., text)| text.chars().any(char::is_alphanumeric))?;
    let text = words[..=end].iter().map(|(.., text)| text.as_str()).collect::<Vec<_>>().join(" ");
    Some(Line { top: words[0].0, right: words[end].1, text, tall: false })
}

/// Adds what another picture of the same list shows: one reading can miss a line or the end of it, or take the frame for a part of it.
/// So readings that differ are all kept, and [`choices`] takes the best one of every row.
pub fn join_lines(lines: &mut Vec<Line>, more: Vec<Line>, high: f64) {
    let same = high * SAME_EDGE;
    for line in more {
        let again = |old: &Line| (old.top - line.top).abs() <= same && (old.right - line.right).abs() <= same && letters(&old.text) == letters(&line.text);
        if !lines.iter().any(again) {
            lines.push(line);
        }
    }
}

/// Whether the runes of a row are above its name, in a picture that begins at the left edge of the game: the first rune of every
/// other row is beside the name, and there is nothing but paper here. The contrast is about 10 then, and 43 to 57 on a rune.
pub fn is_tall(picture: &image::RgbImage, top: f64, high: f64) -> bool {
    const PAPER: f64 = 25.0;
    let at = |share: f64| (share * high).round().max(0.0) as u32;
    let middle = top / high + 0.009;
    let (mut n, mut sum, mut squares) = (0.0, 0.0, 0.0);
    for y in at(middle - 0.011)..at(middle + 0.011).min(picture.height()) {
        for x in at(0.0556)..at(0.0826).min(picture.width()) {
            let [r, g, b] = picture.get_pixel(x, y).0.map(f64::from);
            let light = 0.3 * r + 0.59 * g + 0.11 * b;
            (n, sum, squares) = (n + 1.0, sum + light, squares + light * light);
        }
    }
    n > 0.0 && (squares / n - (sum / n).powi(2)).max(0.0).sqrt() < PAPER
}

/// Where rows of a list are missing: the rows have the same distance from each other, in most lists [`ROW`]. rows: where each name
/// begins and whether it is on the second line of its row.
pub fn gaps(rows: &[(f64, bool)], high: f64) -> Vec<f64> {
    let far = |pair: &[(f64, bool)]| pair[1].0 - pair[0].0 - if pair[1].1 { high * SECOND } else { 0.0 };
    let steps = || rows.windows(2).map(far);
    let Some(step) = steps().filter(|step| *step > high * 0.025).reduce(f64::min) else { return vec![] };
    // Two rows alone do not tell that one between them is missing. Below a choice with many runes, whose name is on a second line,
    // the next name is a little nearer than usual: that is no step of the list.
    let usual = high * ROW;
    let step = if (step / usual - 2.0).abs() < 0.1 || (step / usual - 1.0).abs() < 0.2 { usual } else { step };
    let between = |pair: &[(f64, bool)]| {
        let times = far(pair) / step;
        let missing = if (1.5..6.5).contains(&times) && (times - times.round()).abs() < 0.15 { times.round() as usize - 1 } else { 0 };
        let first = pair[0].0;
        (1..=missing).map(move |n| first + step * n as f64)
    };
    rows.windows(2).flat_map(between).collect()
}

/// The part of the screen with the list, without its frame, which is read as letters at times; a picture that was cut out already stays whole.
pub fn part_of(image: &image::RgbImage) -> image::RgbImage {
    let (w, h) = (image.width(), image.height());
    if (w as f64) > (h as f64) * 1.3 {
        let crop_w = ((h as f64 * 0.505).round() as u32).min(w).max(1);
        image::imageops::crop_imm(image, 0, 0, crop_w, h).to_image()
    } else {
        image.clone()
    }
}

/// Persistent Windows text recognition reader (runs Windows.Media.Ocr once and answers picture paths).
pub struct Reader {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    stdout: std::io::BufReader<std::process::ChildStdout>,
}

const OCR_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Storage.StorageFile, Windows.Storage, ContentType=WindowsRuntime]
$null = [Windows.Media.Ocr.OcrEngine, Windows.Foundation, ContentType=WindowsRuntime]
$null = [Windows.Graphics.Imaging.BitmapDecoder, Windows.Graphics, ContentType=WindowsRuntime]
$null = [Windows.Globalization.Language, Windows.Globalization, ContentType=WindowsRuntime]
$task = @([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0]
function Get-Answer($asked, $kind) { $run = $task.MakeGenericMethod($kind).Invoke($null, @($asked)); $run.Wait(); $run.Result }
$engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromLanguage([Windows.Globalization.Language]::new('en-US'))
if (-not $engine) { $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages() }
if (-not $engine) { exit 1 }
while ($asked = [Console]::In.ReadLine()) {
  try {
    $path = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($asked))
    $file = Get-Answer ([Windows.Storage.StorageFile]::GetFileFromPathAsync($path)) ([Windows.Storage.StorageFile])
    $stream = Get-Answer ($file.OpenAsync([Windows.Storage.FileAccessMode]::Read)) ([Windows.Storage.Streams.IRandomAccessStream])
    $decoder = Get-Answer ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder])
    $picture = Get-Answer ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])
    $found = Get-Answer ($engine.RecognizeAsync($picture)) ([Windows.Media.Ocr.OcrResult])
    $lines = @(foreach ($line in $found.Lines) {
      $words = @(foreach ($word in $line.Words) { $word })
      ,@(foreach ($word in $words) { ,@([double]$word.BoundingRect.Y, [double]($word.BoundingRect.X + $word.BoundingRect.Width), $word.Text) })
    })
    $stream.Dispose()
    [Console]::Out.WriteLine((ConvertTo-Json -InputObject $lines -Compress -Depth 4))
  } catch {
    [Console]::Out.WriteLine('null')
  }
}
"#;

fn b64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 63) as usize] as char } else { '=' });
    }
    out
}

impl Reader {
    pub fn start() -> std::result::Result<Self, String> {
        #[cfg(not(windows))]
        {
            return Err("pictures can be read on Windows only".into());
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            use std::process::{Command, Stdio};
            let utf16: Vec<u8> = OCR_SCRIPT.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let mut child = Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &b64(&utf16)])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
                .spawn()
                .map_err(|e| e.to_string())?;
            let stdin = child.stdin.take().ok_or("no stdin")?;
            let stdout = std::io::BufReader::new(child.stdout.take().ok_or("no stdout")?);
            Ok(Reader { child, stdin, stdout })
        }
    }

    pub fn lines(&mut self, image: &image::RgbImage) -> std::result::Result<Vec<Line>, String> {
        use std::io::{BufRead, Write};
        const LARGER: f64 = 1.5;
        let nw = ((image.width() as f64 * LARGER).round() as u32).max(1);
        let nh = ((image.height() as f64 * LARGER).round() as u32).max(1);
        let big = image::imageops::resize(image, nw, nh, image::imageops::FilterType::Lanczos3);
        let ns = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let path = std::env::temp_dir().join(format!("exilekit-ocr-{}-{ns}.png", std::process::id()));
        big.save(&path).map_err(|e| e.to_string())?;
        let encoded = b64(path.to_string_lossy().as_bytes());
        let write_res = writeln!(self.stdin, "{encoded}").and_then(|()| self.stdin.flush());
        let mut line = String::new();
        let read_res = write_res.and_then(|()| self.stdout.read_line(&mut line));
        let _ = std::fs::remove_file(&path);
        read_res.map_err(|e| e.to_string())?;
        let parsed: serde_json::Value = serde_json::from_str(line.trim()).unwrap_or(serde_json::Value::Null);
        let Some(arr) = parsed.as_array() else {
            return Err("Windows could not read the picture; is a language with text recognition installed?".into());
        };
        let word = |word: &serde_json::Value| Some((word[0].as_f64()? / LARGER, word[1].as_f64()? / LARGER, word[2].as_str()?.to_owned()));
        Ok(arr.iter().filter_map(|line| line_of(&line.as_array()?.iter().filter_map(word).collect::<Vec<_>>())).collect())
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
