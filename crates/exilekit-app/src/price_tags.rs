// SPDX-License-Identifier: AGPL-3.0-only
//! Remnant choice price tags overlay logic and transparent RGBA painter.
use crate::{
    canvas2d::{Canvas2D, draw_rich_price, measure_rich_price},
    look::Rates,
    overlay::{LayeredWindow, ScreenBox},
    price_panel::between,
};
use exilekit::stash_tab::money;
use image::{RgbImage, Rgba, RgbaImage, imageops};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// Ratios of game window height `(left, top, right, bottom)` for the remnant choice list text column.
pub const TEXT: (f64, f64, f64, f64) = (0.15, 0.14, 0.50, 0.635);
pub const ASIDE: f64 = 0.048;
pub const MIDDLE: f64 = 0.009;
pub const FARTHEST: f64 = 0.2;
pub const LOST_THRESHOLD: f32 = 14.0;

/// Screen box of the text column of the remnant choice list.
pub fn strip(game_box: ScreenBox) -> ScreenBox {
    let h = f64::from(game_box.h);
    let (a, b, c, d) = TEXT;
    ScreenBox::new(game_box.x + (a * h).round() as i32, game_box.y + (b * h).round() as i32, ((c - a) * h).round() as i32, ((d - b) * h).round() as i32)
}

/// 2D grayscale image downsampled to 1/4 width, full height for fast vertical scroll tracking.
#[derive(Debug, Clone)]
pub struct StripImage {
    pub width: usize,
    pub height: usize,
    pub data: Vec<f32>,
}

pub fn shrink(picture: &RgbImage) -> StripImage {
    let nw = (picture.width() / 4).max(1);
    let nh = picture.height();
    let resized = imageops::resize(picture, nw, nh, imageops::FilterType::Triangle);
    let mut data = Vec::with_capacity((nw * nh) as usize);
    for p in resized.pixels() {
        data.push(0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2]));
    }
    StripImage { width: nw as usize, height: nh as usize, data }
}

/// Compute `(pixels_moved_down, mean_abs_diff)` between two strip snapshots.
pub fn moved(before: &StripImage, now: &StripImage, game_h: i32) -> (i32, f32) {
    if before.width != now.width || before.height != now.height || now.height == 0 || now.width == 0 {
        return (0, 255.0);
    }
    let h = now.height as i32;
    let w = now.width;
    let most = ((FARTHEST * f64::from(game_h)).round() as i32).min(h / 2);

    let unlike = |by: i32, step: usize| -> f32 {
        let overlap = (h - by.abs()) as usize;
        if overlap == 0 {
            return 255.0;
        }
        let a_start = if by >= 0 { 0usize } else { (-by) as usize };
        let b_start = if by >= 0 { by as usize } else { 0usize };
        let mut sum = 0.0f64;
        let mut count = 0usize;
        let mut row = 0usize;
        while row < overlap {
            let off_a = (a_start + row) * w;
            let off_b = (b_start + row) * w;
            for col in 0..w {
                sum += f64::from((before.data[off_a + col] - now.data[off_b + col]).abs());
            }
            count += w;
            row += step;
        }
        if count == 0 { 255.0 } else { (sum / count as f64) as f32 }
    };

    let zero = unlike(0, 1);
    if zero < 1.0 {
        return (0, zero);
    }
    let mut best_by = 0i32;
    let mut best_score = f32::INFINITY;
    for by in -most..=most {
        let score = unlike(by, 5);
        if score < best_score - 1e-6 || ((score - best_score).abs() <= 1e-6 && by.abs() < best_by.abs()) {
            best_score = score;
            best_by = by;
        }
    }
    (best_by, unlike(best_by, 1))
}

#[derive(Debug, Clone)]
pub struct ChoiceRow {
    pub name: String,
    pub count: Option<u32>,
    pub low: Option<f64>,
    pub high: Option<f64>,
    pub top: i32,
    pub edge: i32,
    pub icon: Option<String>,
    pub gathering: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    pub x: i32,
    pub y: i32,
    pub text: String,
    pub best: bool,
    pub spinning: bool,
    pub icon: Option<String>,
    pub dim: bool,
}

pub struct PriceTagsState {
    thumbnails: RefCell<HashMap<String, Rc<RgbaImage>>>,
    pub visible: bool,
    pub game: ScreenBox,
    pub rows: Vec<ChoiceRow>,
    pub rates: Rates,
    pub orbs: HashMap<String, RgbaImage>,
    pub loading: bool,
    pub shift: i32,
    pub lost: bool,
    pub note: String,
    pub window: Option<LayeredWindow>,
}

impl Default for PriceTagsState {
    fn default() -> Self {
        PriceTagsState {
            thumbnails: RefCell::default(),
            visible: false,
            game: ScreenBox::new(0, 0, 2560, 1440),
            rows: vec![],
            rates: Rates::new(),
            orbs: HashMap::new(),
            loading: false,
            shift: 0,
            lost: false,
            note: String::new(),
            window: None,
        }
    }
}

impl PriceTagsState {
    pub fn with_overlay() -> Self {
        PriceTagsState { window: Some(LayeredWindow::new("price_tags")), ..Self::default() }
    }

    pub fn place(&mut self, game_box: ScreenBox) {
        self.game = game_box;
    }

    pub fn show_choices(&mut self, rows: Vec<ChoiceRow>, rates: Rates, loading: bool, shift: i32) {
        self.rows = rows;
        self.rates = rates;
        self.loading = loading;
        self.shift = shift;
        self.lost = false;
        self.note.clear();
        self.visible = true;
        self.repaint();
    }

    pub fn show_reading(&mut self) {
        self.rows.clear();
        self.loading = true;
        self.note.clear();
        self.shift = 0;
        self.lost = false;
        self.visible = true;
        self.repaint();
    }

    pub fn show_nothing(&mut self, words: &str) {
        self.rows.clear();
        self.loading = false;
        self.note = words.to_owned();
        self.shift = 0;
        self.lost = false;
        self.visible = true;
        self.repaint();
    }

    pub fn move_to(&mut self, shift: i32, lost: bool) {
        if (self.shift, self.lost) != (shift, lost) {
            self.shift = shift;
            self.lost = lost;
            self.repaint();
        }
    }

    // Icon filenames are hashes of their URLs. A new overlay size replaces the old thumbnail.
    fn thumbnail(&self, path: &str, size: u32) -> Option<Rc<RgbaImage>> {
        let mut cache = self.thumbnails.borrow_mut();
        if let Some(icon) = cache.get(path)
            && icon.width() == size
        {
            return Some(icon.clone());
        }
        let source = image::open(path).ok()?.into_rgba8();
        let icon = Rc::new(imageops::resize(&source, size, size, imageops::FilterType::Lanczos3));
        if cache.len() >= 64 {
            cache.clear();
        }
        cache.insert(path.to_owned(), icon.clone());
        Some(icon)
    }

    pub fn hide(&mut self) {
        self.thumbnails.get_mut().clear();
        self.visible = false;
        if let Some(w) = &self.window {
            w.hide();
        }
    }

    pub fn price_text(&self, row: &ChoiceRow) -> (String, bool) {
        let Some(low) = row.low else {
            return if self.loading || row.gathering { ("...".into(), true) } else { ("no price".into(), false) };
        };
        let high = row.high.unwrap_or(low);
        let core = if high < 0.1 {
            format!("{low:.2} ex")
        } else if (low - high).abs() < 1e-9 {
            money(Some(low), &self.rates, true)
        } else {
            between(low, Some(high), low, &self.rates)
        };
        let each = if row.count.is_none() { " each" } else { "" };
        (format!("{core}{each}"), self.loading)
    }

    /// Positioned tags in game-window pixels.
    pub fn tags(&self) -> Vec<Tag> {
        let h = f64::from(self.game.h);
        if self.lost {
            return vec![];
        }
        if self.rows.is_empty() {
            if !self.note.is_empty() {
                return vec![Tag {
                    x: ((TEXT.2 + ASIDE) * h).round() as i32,
                    y: ((TEXT.1 + 0.02) * h).round() as i32,
                    text: self.note.clone(),
                    best: false,
                    spinning: false,
                    icon: None,
                    dim: true,
                }];
            }
            if self.loading {
                return vec![Tag {
                    x: ((TEXT.2 + ASIDE) * h).round() as i32,
                    y: ((TEXT.1 + 0.02) * h).round() as i32,
                    text: "Reading...".into(),
                    best: false,
                    spinning: true,
                    icon: None,
                    dim: true,
                }];
            }
            return vec![];
        }
        let best = self.rows.iter().filter_map(|r| r.low).fold(None::<f64>, |acc, v| Some(acc.map_or(v, |a| a.max(v))));
        let mut out = vec![];
        for row in &self.rows {
            let y = (f64::from(row.top) + MIDDLE * h).round() as i32 + self.shift;
            if (f64::from(y) < TEXT.1 * h) || (f64::from(y) > TEXT.3 * h) {
                continue;
            }
            let (text, spinning) = self.price_text(row);
            let is_best = row.low.is_some() && row.low == best;
            let dim = row.low.is_none() && !spinning;
            out.push(Tag { x: (f64::from(row.edge) + ASIDE * h).round() as i32, y, text, best: is_best, spinning, icon: row.icon.clone(), dim });
        }
        out
    }

    pub fn text(&self) -> String {
        self.tags().into_iter().map(|t| t.text).collect::<Vec<_>>().join("\n")
    }

    /// Paint the click-through RGBA overlay:
    /// rounded `#14120f` pill (alpha 235), `2px #d9a441` best border / `1px #8d7446` bronze border,
    /// choice icon PNG + Segoe UI Bold text + inline orb PNG icons.
    pub fn paint(&self) -> RgbaImage {
        let w = self.game.w.max(1) as u32;
        let h = self.game.h.max(1) as u32;
        let mut c = Canvas2D::new(w, h);
        let font_sz = (0.0125 * f64::from(self.game.h)).round().max(11.0) as f32;
        let choice_icon_sz = (font_sz + 5.0).round() as u32;

        for tag in self.tags() {
            let choice_img = tag.icon.as_deref().and_then(|p| self.thumbnail(p, choice_icon_sz));
            let icon_w = if choice_img.is_some() { choice_icon_sz as f32 + 5.0 } else { 0.0 };
            let (tw, th) = measure_rich_price(&tag.text, font_sz, &self.orbs);
            let content_h = th.max(if choice_img.is_some() { choice_icon_sz as f32 } else { 0.0 });
            let pill_w = icon_w + tw + 16.0;
            let pill_h = content_h + 8.0;
            let x0 = (tag.x as f32).clamp(0.0, (self.game.w as f32 - pill_w).max(0.0));
            let y0 = (tag.y as f32 - pill_h / 2.0).clamp(0.0, (self.game.h as f32 - pill_h).max(0.0));

            let fill = [0x14, 0x12, 0x0f, 235]; // BOX alpha 235
            let (border, bw) = if tag.best { ([0xd9, 0xa4, 0x41, 255], 2.0) } else { ([0x8d, 0x74, 0x46, 255], 1.0) };
            c.rounded_rect(x0, y0, pill_w, pill_h, 3.0, Some(fill), Some((border, bw)));

            let mid_y = y0 + pill_h / 2.0;
            let mut cur_x = x0 + 8.0;
            if let Some(ic) = choice_img {
                let iy = (mid_y - choice_icon_sz as f32 / 2.0).round() as i32;
                c.draw_image(&ic, cur_x.round() as i32, iy, choice_icon_sz, choice_icon_sz);
                cur_x += choice_icon_sz as f32 + 5.0;
            }
            let text_col = if tag.dim {
                [0x93, 0x8a, 0x7a, 255] // DIM
            } else if tag.best {
                [0xd9, 0xa4, 0x41, 255] // GOLD
            } else {
                [0xe6, 0xdc, 0xc6, 255] // WORDS
            };
            draw_rich_price(&mut c, &tag.text, cur_x, mid_y, font_sz, text_col, &self.orbs);
        }
        c.into_rgba()
    }

    fn repaint(&self) {
        if let Some(win) = &self.window {
            if self.visible {
                win.show(self.game, self.paint(), false);
            } else {
                win.hide();
            }
        }
    }
}

/// Minimal 5x7 crisp bitmap font renderer for transparent Win32 layered overlays (`PriceTags` & `MapMarks`).
pub fn draw_bitmap_text(img: &mut RgbaImage, mut x: i32, y: i32, text: &str, color: Rgba<u8>) {
    for ch in text.chars() {
        let glyph = glyph_5x7(ch);
        for (row, bits) in glyph.iter().enumerate() {
            for col in 0..5 {
                if (bits >> (4 - col)) & 1 != 0 {
                    let px = x + col;
                    let py = y + row as i32;
                    if px >= 0 && py >= 0 && (px as u32) < img.width() && (py as u32) < img.height() {
                        img.put_pixel(px as u32, py as u32, color);
                    }
                }
            }
        }
        x += 6;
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
        ',' => [0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08],
        ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '?' => [0x0E, 0x11, 0x02, 0x04, 0x04, 0x00, 0x04],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        _ => [0x00; 7],
    }
}

#[test]
fn thumbnails_retry_missing_files_and_reuse_scaled_pixels_until_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("gem.png");
    let name = path.to_str().unwrap();
    let mut tags = PriceTagsState::default();
    assert!(tags.thumbnail(name, 20).is_none());
    let source = RgbaImage::from_fn(64, 64, |x, y| Rgba([x as u8, y as u8, 17, 255]));
    source.save(&path).unwrap();
    let first = tags.thumbnail(name, 20).unwrap();
    assert_eq!(*first, imageops::resize(&source, 20, 20, imageops::FilterType::Lanczos3));
    assert!(Rc::ptr_eq(&first, &tags.thumbnail(name, 20).unwrap()));
    assert_eq!(tags.thumbnail(name, 24).unwrap().dimensions(), (24, 24));
    tags.hide();
    assert!(tags.thumbnails.borrow().is_empty());
}
