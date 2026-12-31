// SPDX-License-Identifier: AGPL-3.0-only
//! Game-accurate item plate layout and anti-aliased renderer matching `poe2/app/plate.py` 1:1.
use crate::{
    canvas2d::{Canvas2D, measure_text_font},
    look::to_render_image,
};
use gpui::{AnyElement, RenderImage, div, img, prelude::*, px};
use image::RgbaImage;
use poe2::{
    affixes::{self, LINK, Part, Shown, Side, Style, UNLINK},
    items::Item,
};
use regex::Regex;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock},
};

pub const LABEL: u32 = 0x858585;
pub const WHITE: u32 = 0xdedcd8;
pub const BLUE: u32 = 0x928df5;
pub const RANGE: u32 = 0x6f6bb5;
pub const CRAFTED: u32 = 0xcbdfee;
pub const FRACTURED: u32 = 0xa19673;
pub const DESECRATED: u32 = 0x928df5;
pub const CORRUPTED: u32 = 0xc83c40;
pub const FLAVOUR: u32 = 0xb8652e;
pub const NOTE_COLOR: u32 = 0xaa9e82;
pub const DIM: u32 = 0x858585;
pub const CARD_BG: u32 = 0x0b0a09;

const AS_IN_GAME: f32 = 1.5;

pub const RARITY_HEX: &[(&str, u32)] =
    &[("Unique", 0xe8803a), ("Rare", 0xf8e392), ("Magic", 0x928df5), ("Normal", 0xdedcd8), ("Currency", 0xaa9e82), ("Gem", 0x1ba29b), ("Foil", 0x82ad6a)];

pub fn rarity_color(rarity: &str) -> u32 {
    RARITY_HEX.iter().find(|(k, _)| *k == rarity).map_or(WHITE, |(_, c)| *c)
}

fn value_color(number: u64) -> u32 {
    match number {
        0 => WHITE,
        1 => BLUE,
        4 => 0xc2492b,
        5 => 0x4f7fc4,
        6 => 0xebd34d,
        7 => 0xd02090,
        _ => WHITE,
    }
}

fn line_color_of(style: Style) -> u32 {
    match style {
        Style::Implicit | Style::Mod | Style::Desecrated | Style::Skill => BLUE,
        Style::Fractured => FRACTURED,
        Style::Rune | Style::Enchant | Style::Crafted => CRAFTED,
        Style::Flavour => FLAVOUR,
        Style::Bad => CORRUPTED,
        Style::Plain | Style::Property | Style::Line | Style::Affix => LABEL,
    }
}

fn band_color_of(style: Style) -> Option<u32> {
    match style {
        Style::Fractured => Some(0xa01c2c),
        Style::Desecrated => Some(0x6f8a14),
        _ => None,
    }
}

fn hex_rgba(c: u32, a: u8) -> [u8; 4] {
    [((c >> 16) & 0xff) as u8, ((c >> 8) & 0xff) as u8, (c & 0xff) as u8, a]
}

fn darker(c: u32, factor: f32) -> u32 {
    let r = (((c >> 16) & 0xff) as f32 / factor).round().clamp(0.0, 255.0) as u32;
    let g = (((c >> 8) & 0xff) as f32 / factor).round().clamp(0.0, 255.0) as u32;
    let b = ((c & 0xff) as f32 / factor).round().clamp(0.0, 255.0) as u32;
    (r << 16) | (g << 8) | b
}

fn lighter(c: u32, factor: f32) -> u32 {
    let r = (((c >> 16) & 0xff) as f32 * factor).round().clamp(0.0, 255.0) as u32;
    let g = (((c >> 8) & 0xff) as f32 * factor).round().clamp(0.0, 255.0) as u32;
    let b = ((c & 0xff) as f32 * factor).round().clamp(0.0, 255.0) as u32;
    (r << 16) | (g << 8) | b
}

static RANGE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(-?[\d.]+--?[\d.]+\)").unwrap());
static LINK_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!("{LINK}([^{UNLINK}]*){UNLINK}")).unwrap());

/// Insert ZWNJ after `f` before `i`, `l`, or `f` so Fontin-SmallCaps does not collapse ligatures
/// it lacks glyphs for (`"Suffix of Life"` -> `"Suf\u{200c}f\u{200c}ix of Life"`).
pub fn whole(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 4);
    for i in 0..chars.len() {
        out.push(chars[i]);
        if chars[i] == 'f'
            && let Some(&next) = chars.get(i + 1)
            && matches!(next, 'f' | 'i' | 'l')
        {
            out.push('\u{200c}');
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub color: u32,
    pub linked: bool,
}

impl Span {
    pub fn new(text: impl Into<String>, color: u32, linked: bool) -> Self {
        Span { text: text.into(), color, linked }
    }
}

fn split_ranges(piece: &str, color: u32, linked: bool, out: &mut Vec<Span>) {
    if color != BLUE {
        if !piece.is_empty() {
            out.push(Span::new(piece, color, linked));
        }
        return;
    }
    let mut last = 0;
    for m in RANGE_RE.find_iter(piece) {
        // Match plate.py: (?<=\d)\(-?[\d.]+--?[\d.]+\)
        let preceded_by_digit = m.start() > 0 && piece[..m.start()].chars().next_back().is_some_and(|c| c.is_ascii_digit());
        if !preceded_by_digit {
            continue;
        }
        if m.start() > last {
            out.push(Span::new(&piece[last..m.start()], color, linked));
        }
        out.push(Span::new(m.as_str(), RANGE, linked));
        last = m.end();
    }
    if last < piece.len() {
        out.push(Span::new(&piece[last..], color, linked));
    }
}

/// Split a modifier line into colored spans, coloring `(min-max)` ranges in `RANGE`
/// and marking `\u{e000}...\u{e001}` segments as `linked = true`.
pub fn spans(text: &str, color: u32) -> Vec<Span> {
    let mut out = vec![];
    let mut last = 0;
    for cap in LINK_RE.captures_iter(text) {
        let m = cap.get(0).unwrap();
        if m.start() > last {
            split_ranges(&text[last..m.start()], color, false, &mut out);
        }
        split_ranges(&cap[1], color, true, &mut out);
        last = m.end();
    }
    if last < text.len() {
        split_ranges(&text[last..], color, false, &mut out);
    }
    out
}

pub fn plain(parts: &[Span]) -> String {
    let mut out = String::new();
    for s in parts {
        out.push_str(&s.text);
    }
    out
}

/// Break `parts` into lines no wider than `max_width`, breaking between words while keeping
/// each span's color and `linked` flag. Trailing/separating space at a break is dropped.
pub fn wrap<F>(parts: &[Span], mut width_of: F, max_width: f64) -> Vec<Vec<Span>>
where
    F: FnMut(&str) -> f64,
{
    let mut tokens: Vec<Span> = vec![];
    for s in parts {
        let mut start = 0;
        let bytes = s.text.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b' ' {
                if i > start {
                    tokens.push(Span::new(&s.text[start..i], s.color, s.linked));
                }
                tokens.push(Span::new(" ", s.color, s.linked));
                start = i + 1;
            }
            i += 1;
        }
        if start < bytes.len() {
            tokens.push(Span::new(&s.text[start..], s.color, s.linked));
        }
    }

    let mut lines: Vec<Vec<Span>> = vec![];
    let mut cur: Vec<Span> = vec![];
    let mut cur_w = 0.0;
    let mut pending_space: Option<Span> = None;

    for tok in tokens {
        if tok.text == " " {
            if !cur.is_empty() {
                pending_space = Some(tok);
            }
            continue;
        }
        let tw = width_of(&tok.text);
        let sw = pending_space.as_ref().map_or(0.0, |sp| width_of(&sp.text));
        if !cur.is_empty() && cur_w + sw + tw > max_width {
            lines.push(std::mem::take(&mut cur));
            cur_w = 0.0;
            pending_space = None;
        }
        if let Some(sp) = pending_space.take() {
            cur_w += width_of(&sp.text);
            cur.push(sp);
        }
        cur_w += tw;
        cur.push(tok);
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    if lines.is_empty() {
        lines.push(vec![]);
    }
    lines
}

/// Asset names for PoB item header (left, middle, right). Falls back from runic to rarity when any piece is missing.
/// Matches `poe2/app/plate.py::PICTURES`: Rare/Magic/Unique/Foil/Gem, everything else (Normal/Currency) uses `"white"`.
pub fn header_assets<F>(rarity: &str, runic: bool, mut has_asset: F) -> Option<[String; 3]>
where
    F: FnMut(&str) -> bool,
{
    let r_key = match rarity {
        "Rare" | "rare" => "rare",
        "Magic" | "magic" => "magic",
        "Unique" | "unique" => "unique",
        "Foil" | "foil" => "foil",
        "Gem" | "gem" => "gem",
        _ => "white",
    };
    let try_prefix = |prefix: &str, check: &mut F| -> Option<[String; 3]> {
        let names = [format!("{prefix}left"), format!("{prefix}middle"), format!("{prefix}right")];
        names.iter().all(|n| check(n)).then_some(names)
    };
    if runic && let Some(found) = try_prefix(&format!("runicitemsheader{r_key}"), &mut has_asset) {
        return Some(found);
    }
    try_prefix(&format!("itemsheader{r_key}"), &mut has_asset)
}

pub fn pob_asset(pob_dir: &Path, name: &str) -> Option<PathBuf> {
    let p = pob_dir.join("Assets").join(format!("{name}.png"));
    p.is_file().then_some(p)
}

fn load_font_bytes(paths: &[PathBuf]) -> Option<Arc<Vec<u8>>> {
    for p in paths {
        if let Ok(bytes) = std::fs::read(p) {
            return Some(Arc::new(bytes));
        }
    }
    None
}

/// Cached Path of Building item-frame PNG textures (`itemsheader*.png`, `itemsseparator*.png`, `hovermodbgabyss.png`)
/// and Fontin-SmallCaps / fallback TrueType font bytes for pixel-accurate `Plate` rendering.
#[derive(Clone)]
pub struct PlateAssets {
    pub raw: HashMap<String, Arc<RgbaImage>>,
    pub images: HashMap<String, Arc<RenderImage>>,
    pub game_font: Option<Arc<Vec<u8>>>,
    pub game_font_is_fontin: bool,
    pub italic_font: Option<Arc<Vec<u8>>>,
    pub ui_font: Option<Arc<Vec<u8>>>,
}

impl Default for PlateAssets {
    fn default() -> Self {
        let ui_font = load_font_bytes(&[PathBuf::from(r"C:\Windows\Fonts\segoeui.ttf"), PathBuf::from(r"C:\Windows\Fonts\arial.ttf")]);
        let italic_font = load_font_bytes(&[PathBuf::from(r"C:\Windows\Fonts\palai.ttf"), PathBuf::from(r"C:\Windows\Fonts\segoeuii.ttf")]);
        let game_font = load_font_bytes(&[PathBuf::from(r"C:\Windows\Fonts\pala.ttf"), PathBuf::from(r"C:\Windows\Fonts\segoeui.ttf")]);
        PlateAssets { raw: HashMap::new(), images: HashMap::new(), game_font, game_font_is_fontin: false, italic_font, ui_font }
    }
}

impl PlateAssets {
    pub fn load(pob_dir: &Path) -> Self {
        Self::load_with_home(pob_dir, &poe2::program::home())
    }

    pub fn load_with_home(pob_dir: &Path, home: &Path) -> Self {
        let mut raw = HashMap::new();
        let mut images = HashMap::new();
        for rarity in ["unique", "rare", "magic", "foil", "gem", "white"] {
            for prefix in ["itemsheader", "runicitemsheader"] {
                for part in ["left", "middle", "right"] {
                    let name = format!("{prefix}{rarity}{part}");
                    if let Some(p) = pob_asset(pob_dir, &name)
                        && let Ok(img) = image::open(&p)
                    {
                        let rgba = img.to_rgba8();
                        images.insert(name.clone(), to_render_image(rgba.clone()));
                        raw.insert(name, Arc::new(rgba));
                    }
                }
            }
            let sep = format!("itemsseparator{rarity}");
            if let Some(p) = pob_asset(pob_dir, &sep)
                && let Ok(img) = image::open(&p)
            {
                let rgba = img.to_rgba8();
                images.insert(sep.clone(), to_render_image(rgba.clone()));
                raw.insert(sep, Arc::new(rgba));
            }
        }
        for extra in ["hovermodbgabyss", "veileditemsymbol", "vaalitemicon"] {
            if let Some(p) = pob_asset(pob_dir, extra)
                && let Ok(img) = image::open(&p)
            {
                let rgba = img.to_rgba8();
                images.insert(extra.to_owned(), to_render_image(rgba.clone()));
                raw.insert(extra.to_owned(), Arc::new(rgba));
            }
        }

        let fontin = home.join("data").join("fonts").join("Fontin-SmallCaps.ttf");
        let (game_font, game_font_is_fontin) = if let Ok(bytes) = std::fs::read(&fontin) {
            (Some(Arc::new(bytes)), true)
        } else {
            (load_font_bytes(&[PathBuf::from(r"C:\Windows\Fonts\pala.ttf"), PathBuf::from(r"C:\Windows\Fonts\segoeui.ttf")]), false)
        };
        let italic_font = load_font_bytes(&[
            home.join("data").join("fonts").join("Fontin-Italic.ttf"),
            PathBuf::from(r"C:\Windows\Fonts\palai.ttf"),
            PathBuf::from(r"C:\Windows\Fonts\segoeuii.ttf"),
        ]);
        let ui_font = load_font_bytes(&[PathBuf::from(r"C:\Windows\Fonts\segoeui.ttf"), PathBuf::from(r"C:\Windows\Fonts\arial.ttf")]);

        PlateAssets { raw, images, game_font, game_font_is_fontin, italic_font, ui_font }
    }

    pub fn header_raw(&self, rarity: &str, runic: bool) -> Option<[Arc<RgbaImage>; 3]> {
        let names = header_assets(rarity, runic, |n| self.raw.contains_key(n))?;
        Some([self.raw.get(&names[0])?.clone(), self.raw.get(&names[1])?.clone(), self.raw.get(&names[2])?.clone()])
    }

    pub fn separator_raw(&self, rarity: &str) -> Option<Arc<RgbaImage>> {
        let r_key = match rarity {
            "Rare" | "rare" => "rare",
            "Magic" | "magic" => "magic",
            "Unique" | "unique" => "unique",
            "Foil" | "foil" => "foil",
            "Gem" | "gem" => "gem",
            _ => "white",
        };
        self.raw.get(&format!("itemsseparator{r_key}")).or_else(|| self.raw.get("itemsseparatorwhite")).cloned()
    }

    pub fn header_for(&self, rarity: &str, runic: bool) -> Option<[Arc<RenderImage>; 3]> {
        let names = header_assets(rarity, runic, |n| self.images.contains_key(n))?;
        Some([self.images.get(&names[0])?.clone(), self.images.get(&names[1])?.clone(), self.images.get(&names[2])?.clone()])
    }

    pub fn separator_for(&self, rarity: &str) -> Option<Arc<RenderImage>> {
        let r_key = match rarity {
            "Rare" | "rare" => "rare",
            "Magic" | "magic" => "magic",
            "Unique" | "unique" => "unique",
            "Foil" | "foil" => "foil",
            "Gem" | "gem" => "gem",
            _ => "white",
        };
        self.images.get(&format!("itemsseparator{r_key}")).or_else(|| self.images.get("itemsseparatorwhite")).cloned()
    }

    fn font_bytes(&self) -> &[u8] {
        self.game_font.as_deref().or(self.ui_font.as_deref()).map(Vec::as_slice).unwrap_or(&[])
    }

    fn italic_bytes(&self) -> &[u8] {
        self.italic_font.as_deref().or(self.game_font.as_deref()).or(self.ui_font.as_deref()).map(Vec::as_slice).unwrap_or(&[])
    }

    fn ui_bytes(&self) -> &[u8] {
        self.ui_font.as_deref().or(self.game_font.as_deref()).map(Vec::as_slice).unwrap_or(&[])
    }
}

fn singular_class(class: &str) -> String {
    match class {
        "Gloves" => "Gloves".into(),
        "Boots" => "Boots".into(),
        "Staves" => "Staff".into(),
        "Quarterstaves" => "Quarterstaff".into(),
        "Foci" => "Focus".into(),
        other => other.strip_suffix('s').unwrap_or(other).to_owned(),
    }
}

fn tier_spans(parts: &[Part]) -> Vec<Span> {
    let mut out = vec![];
    for part in parts {
        if !out.is_empty() {
            out.push(Span::new("+", LABEL, false));
        }
        let prefix = if part.guess { "~" } else { "" };
        out.push(Span::new(format!("{prefix}T{}", part.tier), if part.tier == 1 { 0xe2b64c } else { 0xc8c8c8 }, false));
        if let Some(of) = part.of {
            out.push(Span::new(format!("/{of}"), LABEL, false));
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct SectionRow {
    pub side: String,
    pub line: Vec<Span>,
    pub tier: Vec<Span>,
    pub band: Option<u32>,
    pub flavour: bool,
}

/// Group `affixes::rows()` into Plate sections matching `poe2/app/plate.py::sections()` 1:1.
pub fn sections(item: &Item, rows: &affixes::Rows) -> Vec<Vec<SectionRow>> {
    let kind = singular_class(&item.class);
    let mut head_line = vec![Span::new(format!("{kind}{}", if item.ilvl > 0 { ": " } else { "" }), LABEL, false)];
    if item.ilvl > 0 {
        head_line.push(Span::new(format!("Item Level {}", item.ilvl), WHITE, false));
    }
    let mut out: Vec<Vec<SectionRow>> = vec![vec![SectionRow { side: String::new(), line: head_line, tier: vec![], band: None, flavour: false }]];
    let mut parts: Vec<Part> = vec![];
    let mut first = true;

    for (style, shown) in rows {
        match (style, shown) {
            (Style::Line, _) => {
                if !first {
                    out.push(vec![]);
                }
                first = false;
            }
            (Style::Affix, Shown::Affix(part)) => {
                parts.push(part.clone());
            }
            (_, Shown::Values(name, values)) => {
                let mut line = spans(&format!("{name}{}", if !values.is_empty() && !name.is_empty() { ": " } else { "" }), LABEL);
                for (n, (text, number)) in values.iter().enumerate() {
                    if n > 0 {
                        line.push(Span::new(", ", LABEL, false));
                    }
                    line.extend(spans(text, value_color(*number)));
                }
                if let Some(sec) = out.last_mut() {
                    sec.push(SectionRow { side: String::new(), line, tier: vec![], band: None, flavour: false });
                }
            }
            (Style::Property, Shown::Text(what)) => {
                if !what.starts_with("Item Level: ")
                    && let Some((name, val)) = what.split_once(": ")
                    && let Some(sec) = out.last_mut()
                {
                    sec.push(SectionRow {
                        side: String::new(),
                        line: vec![Span::new(format!("{name}: "), LABEL, false), Span::new(val, WHITE, false)],
                        tier: vec![],
                        band: None,
                        flavour: false,
                    });
                }
            }
            (style, Shown::Text(what)) => {
                let side = if let Some(p0) = parts.first() {
                    match p0.side {
                        Side::Prefix => "Prefix".to_owned(),
                        Side::Suffix => "Suffix".to_owned(),
                    }
                } else if *style == Style::Implicit {
                    "Implicit".to_owned()
                } else {
                    String::new()
                };
                let tier = tier_spans(&parts);
                parts.clear();
                let line = spans(what, line_color_of(*style));
                if let Some(sec) = out.last_mut() {
                    sec.push(SectionRow { side, line, tier, band: band_color_of(*style), flavour: *style == Style::Flavour });
                }
            }
            _ => {}
        }
    }

    for section in &mut out {
        section.sort_by_key(|row| match row.side.as_str() {
            "Prefix" => 0u8,
            "Suffix" => 1,
            _ => 2,
        });
    }
    out.into_iter().filter(|s| !s.is_empty()).collect()
}

#[derive(Debug, Clone)]
pub struct PlacedLine {
    pub y: f32,
    pub height: f32,
    pub broken: Vec<Vec<Span>>,
    pub side: String,
    pub tier: Vec<Span>,
    pub band: Option<u32>,
    pub flavour: bool,
    pub plain_text: String,
}

#[derive(Debug, Clone)]
pub struct PlateLayout {
    pub names: Vec<String>,
    pub rarity: String,
    pub runic: bool,
    pub sign: String,
    pub scale: f32,
    pub aside: f32,
    pub width: f32,
    pub height: f32,
    pub head: f32,
    pub rules: Vec<f32>,
    pub placed: Vec<PlacedLine>,
}

impl PlateLayout {
    /// Compute the exact 1:1 `poe2/app/plate.py::Plate.show_item()` geometry.
    pub fn build(item: &Item, rows: &affixes::Rows, look: &affixes::Look, scale: f32, widest: f32, aside: Option<f32>, assets: &PlateAssets) -> Self {
        let aside_px = aside.unwrap_or(0.0);
        let names: Vec<String> = item.title.split(", ").map(str::to_owned).collect();
        let parts = sections(item, rows);

        let game_bytes = assets.font_bytes();
        let ui_bytes = assets.ui_bytes();
        let has_tilde = parts.iter().flatten().any(|r| plain(&r.tier).contains('~'));
        let small_bytes = if assets.game_font_is_fontin && has_tilde { ui_bytes } else { game_bytes };

        let name_sz = (19.0 * scale).round().max(7.0);
        let body_sz = (16.0 * scale).round().max(7.0);
        let small_sz = (11.0 * scale).round().max(7.0);

        let fit = |bytes: &[u8], sz: f32, pieces: &[Span]| -> f32 { measure_text_font(&whole(&plain(pieces)), sz, bytes).0 };

        let mut max_edge = 0.0_f32;
        for sec in &parts {
            for r in sec {
                max_edge = max_edge.max(measure_text_font(&whole(&r.side), small_sz, small_bytes).0);
                max_edge = max_edge.max(fit(small_bytes, small_sz, &r.tier));
            }
        }
        let edge = max_edge + 12.0 * scale + aside_px;
        let inside = (widest - 2.0 * edge).max(80.0);

        let mut max_line_w = 0.0_f32;
        for sec in &parts {
            for r in sec {
                max_line_w = max_line_w.max(fit(game_bytes, body_sz, &r.line).min(inside));
            }
        }
        let max_name_w = names.iter().map(|n| measure_text_font(&whole(n), name_sz, game_bytes).0).fold(0.0_f32, f32::max);
        let mut wide = (max_line_w + 2.0 * edge).max(max_name_w + 110.0 * scale).max(330.0 * scale).min(widest);
        if aside.is_some() {
            wide = widest;
        }

        let double = names.len() > 1 || matches!(look.rarity.as_str(), "Rare" | "Unique" | "Foil");
        let head = ((if double { 54.0 } else { 34.0 }) * scale).round();

        let mut placed = vec![];
        let mut rules = vec![];
        let mut y = head + 8.0 * scale;
        let wrap_w = (wide - 2.0 * edge).max(60.0) as f64;

        for (sec_idx, sec) in parts.into_iter().enumerate() {
            if sec_idx > 0 {
                rules.push(y + 4.0 * scale);
                y += 9.0 * scale;
            }
            let mut last_side: Option<String> = None;
            for r in sec {
                let f_bytes = if r.flavour { assets.italic_bytes() } else { game_bytes };
                let broken = wrap(&r.line, |s| measure_text_font(&whole(s), body_sz, f_bytes).0 as f64, wrap_w);
                let line_h = 20.0 * scale * broken.len().max(1) as f32;
                let shown_side = if last_side.as_deref() == Some(r.side.as_str()) { String::new() } else { r.side.clone() };
                last_side = Some(r.side);
                let plain_text = broken.iter().map(|b| plain(b).trim().to_owned()).collect::<Vec<_>>().join(" ");
                placed.push(PlacedLine { y, height: line_h, broken, side: shown_side, tier: r.tier, band: r.band, flavour: r.flavour, plain_text });
                y += line_h;
            }
        }

        PlateLayout {
            names,
            rarity: look.rarity.clone(),
            runic: look.runic,
            sign: look.sign.clone(),
            scale,
            aside: aside_px,
            width: wide.round(),
            height: (y + 7.0 * scale).round(),
            head,
            rules,
            placed,
        }
    }

    /// `[(plain_text, top_y, height)]` of each laid-out line, matching `plate.py::Plate.lines()`.
    pub fn lines(&self) -> Vec<(String, f32, f32)> {
        self.placed.iter().map(|p| (p.plain_text.clone(), p.y, p.height)).collect()
    }

    /// Line index hit by local Y coordinate, if any.
    pub fn hit_line(&self, y: f32) -> Option<usize> {
        self.placed.iter().position(|p| y >= p.y && y < p.y + p.height)
    }

    /// Render the complete `Plate` into an RGBA image matching `poe2/app/plate.py::Plate.paintEvent()` 1:1.
    pub fn paint(&self, marked: &HashSet<usize>, assets: &PlateAssets) -> RgbaImage {
        let w = self.width.round().max(1.0) as u32;
        let h = self.height.round().max(1.0) as u32;
        let s = self.scale;
        let wide = self.width;
        let mut canvas = Canvas2D::new(w, h);
        canvas.fill_rect(0.0, 0.0, wide, self.height, hex_rgba(CARD_BG, 255));

        self.paint_frame(&mut canvas, assets);

        // Separators between sections
        let sep = assets.separator_raw(&self.rarity);
        for &ry in &self.rules {
            if let Some(ref pic) = sep {
                let lw = (pic.width() as f32 * s / AS_IN_GAME).round().max(1.0);
                let lh = (pic.height() as f32 * s / AS_IN_GAME).round().max(1.0);
                canvas.draw_image(pic, ((wide - lw) / 2.0).round() as i32, (ry - lh / 2.0).round() as i32, lw as u32, lh as u32);
            } else {
                let rx = wide * 0.2;
                let rw = wide * 0.6;
                let rh = (1.3 * s).max(1.0);
                canvas.fill_rect_gradient(
                    rx,
                    ry,
                    rw,
                    rh,
                    rx,
                    ry,
                    rx + rw,
                    ry,
                    &[(0.0, [0xa8, 0x7b, 0x3e, 0]), (0.5, [0xb9, 0x8a, 0x48, 255]), (1.0, [0xa8, 0x7b, 0x3e, 0])],
                );
            }
        }

        let game_bytes = assets.font_bytes();
        let italic_bytes = assets.italic_bytes();
        let ui_bytes = assets.ui_bytes();
        let has_tilde = self.placed.iter().any(|p| plain(&p.tier).contains('~'));
        let small_bytes = if assets.game_font_is_fontin && has_tilde { ui_bytes } else { game_bytes };

        let body_sz = (16.0 * s).round().max(7.0);
        let small_sz = (11.0 * s).round().max(7.0);
        let row_h = 20.0 * s;

        for (idx, pl) in self.placed.iter().enumerate() {
            // Marked line highlight behind the words ONLY (plate.py lines 158-160)
            if marked.contains(&idx) {
                let f_bytes = if pl.flavour { italic_bytes } else { game_bytes };
                for (n, line) in pl.broken.iter().enumerate() {
                    let long = measure_text_font(&whole(&plain(line)), body_sz, f_bytes).0 + 10.0 * s;
                    canvas.fill_rect((wide - long) / 2.0, pl.y + n as f32 * row_h + 1.0, long, row_h - 2.0, [92, 92, 104, 150]);
                }
            }

            // Desecrated / fractured side bands
            if let Some(band) = pl.band {
                let total_h = row_h * pl.broken.len().max(1) as f32;
                if band == 0x6f8a14
                    && let Some(ends) = assets.raw.get("hovermodbgabyss")
                {
                    let half = (wide / 2.0).min((ends.width() as f32 / 2.0) * s / AS_IN_GAME).round().max(1.0) as u32;
                    let ew_half = (ends.width() / 2).max(1);
                    canvas.draw_image_sub(ends, 0, 0, ew_half, ends.height(), 0, pl.y.round() as i32, half, total_h.round().max(1.0) as u32);
                    canvas.draw_image_sub(
                        ends,
                        ew_half,
                        0,
                        ends.width() - ew_half,
                        ends.height(),
                        (wide - half as f32).round() as i32,
                        pl.y.round() as i32,
                        half,
                        total_h.round().max(1.0) as u32,
                    );
                } else {
                    let strong = hex_rgba(band, 105);
                    let none = hex_rgba(band, 0);
                    let bw = wide * 0.24;
                    canvas.fill_rect_gradient(0.0, pl.y, bw, total_h, 0.0, pl.y, bw, pl.y, &[(0.0, strong), (1.0, none)]);
                    canvas.fill_rect_gradient(wide - bw, pl.y, bw, total_h, wide, pl.y, wide - bw, pl.y, &[(0.0, strong), (1.0, none)]);
                }
            }

            // Centered body spans
            let f_bytes = if pl.flavour { italic_bytes } else { game_bytes };
            for (n, line) in pl.broken.iter().enumerate() {
                self.write_spans(&mut canvas, f_bytes, body_sz, line, pl.y + n as f32 * row_h, row_h, None);
            }

            // Left Prefix/Suffix/Implicit label
            if !pl.side.is_empty() {
                let (_, asc, desc) = measure_text_font("Ag", small_sz, small_bytes);
                let base = pl.y + (row_h + asc - desc) / 2.0;
                canvas.draw_text_font(&whole(&pl.side), 6.0 * s, base, small_sz, hex_rgba(0xb4b4b4, 255), small_bytes);
            }

            // Right tier badge (~T3/8)
            if !pl.tier.is_empty() {
                self.write_spans(&mut canvas, small_bytes, small_sz, &pl.tier, pl.y, row_h, Some(wide - 6.0 * s - self.aside));
            }
        }

        canvas.into_rgba()
    }

    #[allow(clippy::too_many_arguments)]
    fn write_spans(&self, canvas: &mut Canvas2D, font_bytes: &[u8], size: f32, line: &[Span], y: f32, high: f32, right: Option<f32>) {
        let joined = whole(&plain(line));
        let (long, asc, desc) = measure_text_font(&joined, size, font_bytes);
        let mut x = match right {
            Some(r) => r - long,
            None => (self.width - long) / 2.0,
        };
        let base = y + (high + asc - desc) / 2.0;
        for sp in line {
            let text = whole(&sp.text);
            let step = canvas.draw_text_font(&text, x, base, size, hex_rgba(sp.color, 255), font_bytes);
            if sp.linked {
                let uy = base + 3.0 * self.scale;
                canvas.stroke_line(x, uy, x + step, uy, (0.9 * self.scale).max(1.0), hex_rgba(darker(sp.color, 1.25), 255), None);
            }
            x += step;
        }
    }

    fn paint_frame(&self, canvas: &mut Canvas2D, assets: &PlateAssets) {
        let s = self.scale;
        let wide = self.width;
        let high = self.head;

        if let Some([left, middle, right]) = assets.header_raw(&self.rarity, self.runic) {
            let side = ((high * left.width() as f32 / left.height().max(1) as f32).round() as u32).max(1);
            let high_u = high.round().max(1.0) as u32;
            let mid_w = (wide.round() as u32).saturating_sub(side * 2);
            if mid_w > 0 {
                canvas.draw_image_tiled_x(&middle, side as i32, 0, mid_w, high_u);
            }
            canvas.draw_image(&left, 0, 0, side, high_u);
            canvas.draw_image(&right, (wide.round() as i32) - side as i32, 0, side, high_u);
        } else {
            self.paint_drawn_frame(canvas);
        }

        let sign_name = match self.sign.as_str() {
            "desecrated" => Some("veileditemsymbol"),
            "mutated" => Some("vaalitemicon"),
            _ => None,
        };
        if let Some(sn) = sign_name
            && let Some(pic) = assets.raw.get(sn)
        {
            let sz = (high / 2.0).round().max(1.0) as u32;
            let sy = (high / 4.0).round() as i32;
            canvas.draw_image(pic, (2.0 * s).round() as i32, sy, sz, sz);
            canvas.draw_image(pic, (wide - high / 2.0 - 2.0 * s).round() as i32, sy, sz, sz);
        }

        let colour = rarity_color(&self.rarity);
        let name_sz = (19.0 * s).round().max(7.0);
        let top = (high - 21.0 * s * self.names.len().max(1) as f32) / 2.0;
        let game_bytes = assets.font_bytes();
        for (n, name) in self.names.iter().enumerate() {
            let line = [Span::new(name.clone(), colour, false)];
            self.write_spans(canvas, game_bytes, name_sz, &line, top + 21.0 * n as f32 * s, 21.0 * s, None);
        }
    }

    fn paint_drawn_frame(&self, canvas: &mut Canvas2D) {
        let s = self.scale;
        let wide = self.width;
        let high = self.head;
        let (bright, dark) = match self.rarity.as_str() {
            "Rare" => (0xe2c56c, 0x7a5d28),
            "Magic" => (0x93a0e0, 0x3b4683),
            "Unique" => (0xd58446, 0x6b3617),
            _ => (0xc4c4c4, 0x565656),
        };
        canvas.fill_rect(0.0, 0.0, wide, high, hex_rgba(0x0d0a06, 255));
        canvas.fill_rect(s, s, wide - 2.0 * s, high - 2.0 * s, hex_rgba(darker(dark, 1.7), 255));
        canvas.fill_rect_gradient(
            3.0 * s,
            3.0 * s,
            wide - 6.0 * s,
            high - 6.0 * s,
            0.0,
            0.0,
            0.0,
            high,
            &[
                (0.0, hex_rgba(0x16120c, 255)),
                (0.3, hex_rgba(0x332a1f, 255)),
                (0.49, hex_rgba(0x2d251c, 255)),
                (0.5, hex_rgba(0x17120c, 255)),
                (1.0, hex_rgba(0x0c0906, 255)),
            ],
        );
        canvas.stroke_rect(s, s, wide - 2.0 * s, high - 2.0 * s, 1.6 * s, hex_rgba(bright, 255));
        canvas.rounded_rect(3.0 * s, 3.0 * s, wide - 6.0 * s, high - 6.0 * s, 14.0 * s, None, Some((hex_rgba(dark, 255), 1.4 * s)));
        let mid = high / 2.0;
        let gem_fill = hex_rgba(lighter(bright, 1.1), 255);
        let gem_stroke = hex_rgba(0x1a1208, 255);
        for side in [1.0_f32, -1.0] {
            let at = |x: f32| if side > 0.0 { x * s } else { wide - x * s };
            for poly in [
                [(21.0, 0.0), (27.0, -4.0), (41.0, 0.0), (27.0, 4.0)],
                [(22.0, -1.0), (17.0, -7.0), (25.0, -12.0), (30.0, -5.0)],
                [(22.0, 1.0), (17.0, 7.0), (25.0, 12.0), (30.0, 5.0)],
            ] {
                let pts: Vec<(f32, f32)> = poly.iter().map(|&(x, y)| (at(x), mid + y * s)).collect();
                canvas.fill_polygon(&pts, Some(gem_fill), Some((gem_stroke, 0.8 * s)));
            }
            canvas.stroke_ellipse(at(16.0), mid, 5.0 * s, 5.0 * s, 2.0 * s, gem_fill);
        }
    }
}

#[derive(Debug, Clone)]
pub struct PlateRow {
    pub kind: String,
    pub text: String,
    pub tier: Option<String>,
}

/// Convert `poe2::affixes::Rows` into `PlateRow`s (kept for compatibility).
pub fn rows_from_affixes(rows: &poe2::affixes::Rows) -> Vec<PlateRow> {
    let mut out = vec![];
    for (style, shown) in rows {
        let kind = match style {
            Style::Implicit => "implicit",
            Style::Enchant => "enchant",
            Style::Rune => "rune",
            Style::Crafted => "crafted",
            Style::Fractured => "fractured",
            Style::Desecrated => "desecrated",
            Style::Bad => "corrupted",
            Style::Flavour => "flavour",
            Style::Property | Style::Skill | Style::Plain | Style::Line => "prop",
            Style::Mod | Style::Affix => "mod",
        };
        match shown {
            Shown::Text(t) => out.push(PlateRow { kind: kind.into(), text: t.clone(), tier: None }),
            Shown::Values(name, vals) => {
                let joined = vals.iter().map(|(v, _)| v.as_str()).collect::<Vec<_>>().join(", ");
                let text = if joined.is_empty() { name.clone() } else { format!("{name}: {joined}") };
                out.push(PlateRow { kind: kind.into(), text, tier: None });
            }
            Shown::Affix(part) => {
                let side = match part.side {
                    Side::Prefix => "Prefix",
                    Side::Suffix => "Suffix",
                };
                let tier = match part.of {
                    Some(of) => Some(format!("{side} T{}/{of}", part.tier)),
                    None => Some(format!("{side} T{}", part.tier)),
                };
                out.push(PlateRow { kind: kind.into(), text: part.name.clone(), tier });
            }
        }
    }
    out
}

/// Render a 1:1 `poe2/app/plate.py` item plate for any raw item text as a GPUI image element.
pub fn render_item_plate(
    item_text: &str,
    sent: Option<&serde_json::Value>,
    pob_dir: &Path,
    widest: f32,
    aside: Option<f32>,
    marked: &HashSet<usize>,
    assets: &PlateAssets,
) -> (AnyElement, PlateLayout) {
    let parsed = poe2::items::parse(item_text);
    let known = sent.map(affixes::of_listing);
    let rows = affixes::rows(item_text, known.as_ref(), pob_dir);
    let look = affixes::look(&parsed, &rows, known.as_ref());
    let layout = PlateLayout::build(&parsed, &rows, &look, 1.0, widest, aside, assets);
    let rgba = layout.paint(marked, assets);
    let w = layout.width;
    let h = layout.height;
    let ri = to_render_image(rgba);
    let el = div().w(px(w)).h(px(h)).child(img(ri).w(px(w)).h(px(h))).into_any_element();
    (el, layout)
}
