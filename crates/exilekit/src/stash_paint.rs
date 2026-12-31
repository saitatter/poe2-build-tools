// SPDX-License-Identifier: AGPL-3.0-only
//! The picture of a stash tab with the prices on its items.
use crate::{
    stash_grid::{self, Grid},
    stash_tab::{Cell, StashItem, listed_price, money, unsure},
    store,
};
use image::{Rgb, RgbImage, RgbaImage, imageops};
use regex::Regex;
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    sync::LazyLock,
};

pub const BACK: [u8; 3] = [0x12, 0x13, 0x16];
pub const TEXT: &str = "#e4e4e4";
pub const MUTED: &str = "#8d929c";
pub const ITEM_BACK: [u8; 3] = [0x0e, 0x0e, 0x2a];
pub const ITEM_EDGE: [u8; 3] = [0x3a, 0x35, 0x50];

static PRICE_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d[\d.]*) (ex|chaos|div)\b").unwrap());

pub type ColorMap = BTreeMap<String, String>;

/// All stash color-coding categories in display order: `(verdict_key, user_label)`.
pub const COLOR_CATEGORIES: &[(&str, &str)] = &[
    ("SELL", "Sell"),
    ("CRAFT", "Craft first"),
    ("EQUIP", "For you"),
    ("CHECK", "Not known yet"),
    ("BASE", "Keep as base"),
    ("SALVAGE", "Salvage"),
    ("DISENCHANT", "Disenchant"),
    ("KEEP", "Little value"),
    ("PENDING", "Not done"),
];

pub fn colour_hex(verdict: Option<&str>) -> &'static str {
    match verdict {
        Some("CRAFT") => "#c58bff",
        Some("SELL") => "#7fd97f",
        Some("EQUIP") => "#5fb8ff",
        Some("CHECK") => "#ffb454",
        Some("BASE") => "#9fb4c8",
        Some("SALVAGE") => "#c49a6c",
        Some("DISENCHANT") => "#a8806a",
        Some("KEEP") => "#78808e",
        _ => MUTED,
    }
}

/// Resolve a verdict's hex colour, honoring user overrides stored in `custom` (`"PENDING"` for `None`).
pub fn colour_hex_custom<'a>(verdict: Option<&str>, custom: &'a ColorMap) -> &'a str {
    let key = verdict.unwrap_or("PENDING");
    custom.get(key).map(String::as_str).filter(|s| s.starts_with('#') && s.len() == 7).unwrap_or_else(|| colour_hex(verdict))
}

pub fn parse_hex(hex: &str) -> [u8; 3] {
    let h = hex.trim_start_matches('#');
    if h.len() == 6
        && let (Ok(r), Ok(g), Ok(b)) = (u8::from_str_radix(&h[0..2], 16), u8::from_str_radix(&h[2..4], 16), u8::from_str_radix(&h[4..6], 16))
    {
        return [r, g, b];
    }
    [0xe4, 0xe4, 0xe4]
}

fn fill_rect(img: &mut RgbImage, x0: i32, y0: i32, x1: i32, y1: i32, color: [u8; 3]) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    for y in y0.max(0)..=y1.min(h - 1) {
        for x in x0.max(0)..=x1.min(w - 1) {
            img.put_pixel(x as u32, y as u32, Rgb(color));
        }
    }
}

fn blend_rect(img: &mut RgbImage, x0: i32, y0: i32, x1: i32, y1: i32, color: [u8; 4]) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let a = color[3] as f32 / 255.0;
    for y in y0.max(0)..=y1.min(h - 1) {
        for x in x0.max(0)..=x1.min(w - 1) {
            let p = img.get_pixel(x as u32, y as u32).0;
            let mix = |bg: u8, fg: u8| (bg as f32 * (1.0 - a) + fg as f32 * a).round() as u8;
            img.put_pixel(x as u32, y as u32, Rgb([mix(p[0], color[0]), mix(p[1], color[1]), mix(p[2], color[2])]));
        }
    }
}

fn stroke_rect(img: &mut RgbImage, x0: i32, y0: i32, x1: i32, y1: i32, width: i32, color: [u8; 3]) {
    for t in 0..width {
        fill_rect(img, x0 + t, y0 + t, x1 - t, y0 + t, color);
        fill_rect(img, x0 + t, y1 - t, x1 - t, y1 - t, color);
        fill_rect(img, x0 + t, y0 + t, x0 + t, y1 - t, color);
        fill_rect(img, x1 - t, y0 + t, x1 - t, y1 - t, color);
    }
}

pub fn empty_stash(grid: Grid) -> RgbImage {
    let wide = (2.0 * grid.x + grid.cell * grid.columns as f64).round() as u32;
    let high = (2.0 * grid.y + grid.cell * grid.rows as f64).round() as u32;
    let mut drawn = RgbImage::from_pixel(wide, high, Rgb([0x17, 0x13, 0x10]));
    stroke_rect(&mut drawn, 1, 1, wide as i32 - 2, high as i32 - 2, 3, [0x6e, 0x55, 0x30]);
    stroke_rect(&mut drawn, grid.x as i32 - 4, grid.y as i32 - 4, wide as i32 - grid.x as i32 + 3, high as i32 - grid.y as i32 + 3, 2, [0x3f, 0x31, 0x1c]);
    for row in 0..grid.rows {
        for col in 0..grid.columns {
            let left = (grid.x + col as f64 * grid.cell).round() as i32;
            let top = (grid.y + row as f64 * grid.cell).round() as i32;
            let right = (grid.x + (col + 1) as f64 * grid.cell).round() as i32;
            let bottom = (grid.y + (row + 1) as f64 * grid.cell).round() as i32;
            fill_rect(&mut drawn, left, top, right, bottom, [0x0b, 0x0a, 0x0c]);
            stroke_rect(&mut drawn, left, top, right, bottom, 1, [0x2b, 0x23, 0x1b]);
        }
    }
    drawn
}

pub fn box_of(cell: Cell, grid: Grid, scale: f64, at: (i32, i32)) -> (i32, i32, i32, i32) {
    let (row, col, height, width) = cell;
    (
        (at.0 as f64 + (grid.x + grid.cell * col as f64) * scale + 1.0).round() as i32,
        (at.1 as f64 + (grid.y + grid.cell * row as f64) * scale + 1.0).round() as i32,
        (at.0 as f64 + (grid.x + grid.cell * (col + width) as f64) * scale - 1.0).round() as i32,
        (at.1 as f64 + (grid.y + grid.cell * (row + height) as f64) * scale - 1.0).round() as i32,
    )
}

pub fn tab_picture(path: &Path, items: &[StashItem], explicit_image: Option<&Path>) -> Result<(RgbImage, Grid), String> {
    if let Some(img_path) = explicit_image {
        let full = image::open(img_path).map_err(|e| e.to_string())?.to_rgb8();
        let grid = stash_grid::tab_grid(&full, None);
        return Ok((full, grid));
    }
    let beside = stash_grid::picture_beside(path);
    if beside.exists()
        && let Some(grid) = stash_grid::read_picture_grid(&beside)
        && let Ok(img) = image::open(&beside)
    {
        return Ok((img.to_rgb8(), grid));
    }
    let is_quad = items.iter().any(|i| i.cell.0 + i.cell.2 > 12 || i.cell.1 + i.cell.3 > 12);
    let size = if is_quad { 24 } else { 12 };
    let grid = Grid { x: 12.0, y: 12.0, cell: 840.0 / size as f64, columns: size, rows: size };
    let mut drawn = empty_stash(grid);
    let icons_doc = Path::new(&format!("{}.icons", path.with_extension("").display())).to_path_buf();
    let known = store::load(&icons_doc).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
    let dir = path.parent().unwrap_or(Path::new("."));
    for item in items {
        let (x0, y0, x1, y1) = box_of(item.cell, grid, 1.0, (0, 0));
        fill_rect(&mut drawn, x0, y0, x1, y1, ITEM_BACK);
        stroke_rect(&mut drawn, x0, y0, x1, y1, 1, ITEM_EDGE);
        let key = format!("{},{}", item.cell.0, item.cell.1);
        if let Some(rel) = known.get(&key).and_then(|v| v.as_str())
            && let Ok(art) = image::open(dir.join(rel))
        {
            let art = art.to_rgba8();
            let bw = (x1 - x0).max(1) as u32;
            let bh = (y1 - y0).max(1) as u32;
            let s = (bw as f64 / art.width().max(1) as f64).min(bh as f64 / art.height().max(1) as f64).min(1.0);
            let sw = ((art.width() as f64 * s).round() as u32).max(1);
            let sh = ((art.height() as f64 * s).round() as u32).max(1);
            let small = imageops::resize(&art, sw, sh, imageops::FilterType::Lanczos3);
            let ox = x0 + (bw as i32 - sw as i32) / 2;
            let oy = y0 + (bh as i32 - sh as i32) / 2;
            for py in 0..sh {
                for px in 0..sw {
                    let p = small.get_pixel(px, py).0;
                    if p[3] > 0 {
                        let a = p[3] as f32 / 255.0;
                        let dx = (ox + px as i32) as u32;
                        let dy = (oy + py as i32) as u32;
                        if dx < drawn.width() && dy < drawn.height() {
                            let bg = drawn.get_pixel(dx, dy).0;
                            let mix = |b: u8, f: u8| (b as f32 * (1.0 - a) + f as f32 * a).round() as u8;
                            drawn.put_pixel(dx, dy, Rgb([mix(bg[0], p[0]), mix(bg[1], p[1]), mix(bg[2], p[2])]));
                        }
                    }
                }
            }
        }
    }
    Ok((drawn, grid))
}

pub fn badge(item: &StashItem, rates: &BTreeMap<String, f64>) -> Vec<(String, &'static str)> {
    let mark_state = item.mark.as_ref().map(|m| m.state.as_str());
    let state = if item.state.is_empty() { "done" } else { item.state.as_str() };
    if mark_state == Some("sold") {
        let got = item.mark.as_ref().and_then(|m| m.got);
        let label = got.map_or_else(|| "SOLD".into(), |g| format!("SOLD {}", money(Some(g), rates, true)));
        return vec![(label, colour_hex(Some("SELL")))];
    }
    if state != "done" && item.worth.is_none() && !item.unidentified {
        let asked = listed_price(item);
        if let Some(a) = asked
            && state == "waiting"
        {
            return vec![(format!("listed {}", money(Some(a), rates, true)), colour_hex(Some("EQUIP")))];
        }
        let label = match state {
            "working" => "pricing",
            "failed" => "failed",
            _ if item.likely.as_deref() == Some("cheap") => "cheap?",
            _ => "waiting",
        };
        let color = if state == "working" { "#ffffff" } else { colour_hex(Some("CHECK")) };
        return vec![(label.into(), color)];
    }
    let price_text = match item.worth {
        Some(w) => format!("{}{}", money(Some(w), rates, true), if unsure(item) { "?" } else { "" }),
        None => match item.verdict.as_deref() {
            Some("SALVAGE") => "salvage".into(),
            Some("DISENCHANT") => "disench.".into(),
            Some("BASE") => "base".into(),
            _ => "no price".into(),
        },
    };
    let mut lines = if item.unidentified {
        vec![("identify".into(), colour_hex(Some("CHECK")))]
    } else {
        vec![(price_text, if item.worth.is_some_and(|w| w > 0.0) { "#ffffff" } else { colour_hex(Some("CHECK")) })]
    };
    let asked = listed_price(item);
    if asked.is_some() || mark_state == Some("listed") {
        let label = asked.map_or_else(|| "listed".into(), |a| format!("listed {}", money(Some(a), rates, true)));
        lines.push((label, colour_hex(Some("EQUIP"))));
    }
    if let Some(best) = item.uses.iter().max_by(|a, b| a.warning.cmp(&b.warning).then(a.value.unwrap_or(0.0).total_cmp(&b.value.unwrap_or(0.0)))) {
        lines.push((best.tag.clone(), colour_hex(Some("CHECK"))));
    }
    if let Some(net) = item.craft.as_ref().and_then(|c| c["net"].as_f64()) {
        lines.push((format!("craft +{}", money(Some(net), rates, true)), colour_hex(Some("CRAFT"))));
    }
    lines
}

pub fn with_icon(text: &str, icons: &HashMap<String, RgbaImage>) -> Option<(String, String, String)> {
    let cap = PRICE_WORD.captures(text)?;
    let orb = cap.get(2)?.as_str();
    let tail = &text[cap.get(0)?.end()..];
    if tail.starts_with(" damage") || tail.starts_with(" Resist") || !icons.contains_key(orb) {
        return None;
    }
    Some((text[..cap.get(1)?.end()].to_owned(), orb.to_owned(), tail.to_owned()))
}

fn blend_rgba_onto_rgb(dst: &mut RgbImage, src: &RgbaImage, ox: i32, oy: i32) {
    let (dw, dh) = (dst.width() as i32, dst.height() as i32);
    for py in 0..src.height() {
        let dy = oy + py as i32;
        if dy < 0 || dy >= dh {
            continue;
        }
        for px in 0..src.width() {
            let dx = ox + px as i32;
            if dx < 0 || dx >= dw {
                continue;
            }
            let p = src.get_pixel(px, py).0;
            if p[3] == 0 {
                continue;
            }
            let a = f32::from(p[3]) / 255.0;
            let bg = dst.get_pixel(dx as u32, dy as u32).0;
            let mix = |b: u8, f: u8| (f32::from(b) * (1.0 - a) + f32::from(f) * a).round() as u8;
            dst.put_pixel(dx as u32, dy as u32, Rgb([mix(bg[0], p[0]), mix(bg[1], p[1]), mix(bg[2], p[2])]));
        }
    }
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x06, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '?' => [0x0E, 0x11, 0x02, 0x04, 0x04, 0x00, 0x04],
        _ => [0x00; 7],
    }
}

fn draw_text_rgb(dst: &mut RgbImage, mut x: i32, y: i32, max_x: i32, text: &str, color: [u8; 3]) -> i32 {
    let (dw, dh) = (dst.width() as i32, dst.height() as i32);
    for ch in text.chars() {
        if x + 5 > max_x {
            break;
        }
        let g = glyph_5x7(ch);
        for (row, bits) in g.iter().enumerate() {
            let py = y + row as i32;
            if py < 0 || py >= dh {
                continue;
            }
            for col in 0..5 {
                if (bits >> (4 - col)) & 1 != 0 {
                    let px = x + col;
                    if px >= 0 && px < dw {
                        dst.put_pixel(px as u32, py as u32, Rgb(color));
                    }
                }
            }
        }
        x += 6;
    }
    x
}

#[allow(clippy::too_many_arguments)]
pub fn paint(
    picture: &RgbImage,
    grid: Grid,
    items: &[StashItem],
    rates: &BTreeMap<String, f64>,
    size: (u32, u32),
    shown: impl Fn(&StashItem) -> bool,
    marked: Option<usize>,
    empty: &[Cell],
    icons: &HashMap<String, RgbaImage>,
) -> (RgbImage, f64, (i32, i32)) {
    let empty_colors = ColorMap::new();
    paint_inner(picture, grid, items, rates, size, shown, marked, empty, icons, &empty_colors, true)
}

/// Paints the stash grid, item artwork, dimming, and verdict borders without bitmap text badges
/// (used by the GPUI app which renders native crisp DirectWrite badges and orb icons on top).
#[allow(clippy::too_many_arguments)]
pub fn paint_frames(
    picture: &RgbImage,
    grid: Grid,
    items: &[StashItem],
    rates: &BTreeMap<String, f64>,
    size: (u32, u32),
    shown: impl Fn(&StashItem) -> bool,
    marked: Option<usize>,
    empty: &[Cell],
) -> (RgbImage, f64, (i32, i32)) {
    let empty_colors = ColorMap::new();
    paint_frames_colored(picture, grid, items, rates, size, shown, marked, empty, &empty_colors)
}

/// Same as `paint_frames`, applying user-customized verdict colours and subtle cell tints.
#[allow(clippy::too_many_arguments)]
pub fn paint_frames_colored(
    picture: &RgbImage,
    grid: Grid,
    items: &[StashItem],
    rates: &BTreeMap<String, f64>,
    size: (u32, u32),
    shown: impl Fn(&StashItem) -> bool,
    marked: Option<usize>,
    empty: &[Cell],
    colors: &ColorMap,
) -> (RgbImage, f64, (i32, i32)) {
    let none = HashMap::new();
    paint_inner(picture, grid, items, rates, size, shown, marked, empty, &none, colors, false)
}

#[allow(clippy::too_many_arguments)]
fn paint_inner(
    picture: &RgbImage,
    grid: Grid,
    items: &[StashItem],
    rates: &BTreeMap<String, f64>,
    size: (u32, u32),
    shown: impl Fn(&StashItem) -> bool,
    marked: Option<usize>,
    empty: &[Cell],
    icons: &HashMap<String, RgbaImage>,
    colors: &ColorMap,
    draw_badges: bool,
) -> (RgbImage, f64, (i32, i32)) {
    let base = TabBackground::new(picture, grid, size);
    let view = base.render(items.iter(), rates, shown, marked, empty, icons, colors, draw_badges);
    (view, base.scale, base.at)
}

/// A fitted item image that can be reused across search, pin and colour changes.
pub struct TabBackground {
    picture: RgbImage,
    pub grid: Grid,
    pub scale: f64,
    pub at: (i32, i32),
}

impl TabBackground {
    pub fn new(picture: &RgbImage, grid: Grid, size: (u32, u32)) -> Self {
        let scale = (size.0 as f64 / picture.width().max(1) as f64).min(size.1 as f64 / picture.height().max(1) as f64);
        let fw = ((picture.width() as f64 * scale).round() as u32).max(1);
        let fh = ((picture.height() as f64 * scale).round() as u32).max(1);
        let fitted = imageops::resize(picture, fw, fh, imageops::FilterType::Lanczos3);
        let at = ((size.0 as i32 - fw as i32) / 2, (size.1 as i32 - fh as i32) / 2);
        let mut view = RgbImage::from_pixel(size.0, size.1, Rgb(BACK));
        imageops::overlay(&mut view, &fitted, at.0 as i64, at.1 as i64);
        Self { picture: view, grid, scale, at }
    }

    pub fn frames<'a>(&self, items: impl Iterator<Item = &'a StashItem>, shown: impl Fn(&StashItem) -> bool, marked: Option<usize>, colors: &ColorMap) -> RgbImage {
        self.render(items, &BTreeMap::new(), shown, marked, &[], &HashMap::new(), colors, false)
    }

    #[allow(clippy::too_many_arguments)]
    fn render<'a>(
        &self,
        items: impl Iterator<Item = &'a StashItem>,
        rates: &BTreeMap<String, f64>,
        shown: impl Fn(&StashItem) -> bool,
        marked: Option<usize>,
        empty: &[Cell],
        icons: &HashMap<String, RgbaImage>,
        colors: &ColorMap,
        draw_badges: bool,
    ) -> RgbImage {
        let (grid, scale, at) = (self.grid, self.scale, self.at);
        let mut view = self.picture.clone();
        for &cell in empty {
            let (x0, y0, x1, y1) = box_of(cell, grid, scale, at);
            fill_rect(&mut view, x0, y0, x1, y1, [14, 15, 18]);
        }
        let high = ((grid.cell * scale * 0.2).round() as i32).clamp(11, 18);
        let icon_sz = (high - 2).clamp(9, 16) as u32;
        let scaled_icons: HashMap<String, RgbaImage> = if draw_badges {
            icons.iter().map(|(k, img)| (k.clone(), imageops::resize(img, icon_sz, icon_sz, imageops::FilterType::Lanczos3))).collect()
        } else {
            HashMap::new()
        };
        for (idx, item) in items.enumerate() {
            let (x0, y0, x1, y1) = box_of(item.cell, grid, scale, at);
            if !shown(item) {
                blend_rect(&mut view, x0, y0, x1, y1, [12, 13, 16, 200]);
                continue;
            }
            let working = item.state == "working";
            let color = if working { [255, 255, 255] } else { parse_hex(colour_hex_custom(item.verdict.as_deref(), colors)) };
            if !working && item.verdict.is_some() {
                blend_rect(&mut view, x0 + 2, y0 + 2, x1 - 2, y1 - 2, [color[0], color[1], color[2], 24]);
            }
            let w = if marked == Some(idx) || working { 4 } else { 2 };
            stroke_rect(&mut view, x0, y0, x1, y1, w, color);
            if !draw_badges {
                continue;
            }
            let lines = badge(item, rates);
            for (n, (text, hex_col)) in lines.iter().rev().enumerate() {
                let bottom = y1 - high * n as i32 - 2;
                let top = y1 - high * (n as i32 + 1) - 1;
                if top > y0 {
                    blend_rect(&mut view, x0 + 2, top, x1 - 2, bottom, [0, 0, 0, 195]);
                    let fg = parse_hex(hex_col);
                    let ty = top + ((bottom - top) - 7).max(0) / 2;
                    let max_x = x1 - 3;
                    if let Some((before, orb, tail)) = with_icon(text, &scaled_icons) {
                        let content_w = (before.len() as i32) * 6 + icon_sz as i32 + 2 + (tail.len() as i32) * 6;
                        let start_x = ((x0 + x1 - content_w) / 2).max(x0 + 3);
                        let mut cx = draw_text_rgb(&mut view, start_x, ty, max_x, &before, fg);
                        if let Some(ic) = scaled_icons.get(&orb)
                            && cx + icon_sz as i32 <= max_x + 2
                        {
                            let iy = top + ((bottom - top) - icon_sz as i32).max(0) / 2;
                            blend_rgba_onto_rgb(&mut view, ic, cx + 1, iy);
                            cx += icon_sz as i32 + 2;
                        }
                        if !tail.is_empty() {
                            draw_text_rgb(&mut view, cx, ty, max_x, &tail, fg);
                        }
                    } else {
                        let content_w = (text.len() as i32) * 6;
                        let start_x = ((x0 + x1 - content_w) / 2).max(x0 + 3);
                        draw_text_rgb(&mut view, start_x, ty, max_x, text, fg);
                    }
                }
            }
        }
        view
    }
}

pub fn item_at(items: &[StashItem], grid: Grid, scale: f64, at: (i32, i32), x: i32, y: i32) -> Option<usize> {
    items.iter().position(|item| {
        let (l, t, r, b) = box_of(item.cell, grid, scale, at);
        x >= l && x <= r && y >= t && y <= b
    })
}
