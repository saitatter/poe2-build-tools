// SPDX-License-Identifier: AGPL-3.0-only
//! Remnant choice price tags overlay logic and transparent RGBA painter.
use crate::{
    canvas2d::{Canvas2D, draw_rich_price, measure_rich_price},
    look::Rates,
    overlay::{LayeredWindow, ScreenBox},
    price_panel::between,
};
use exilekit::stash_tab::money;
use image::{RgbImage, RgbaImage, imageops};
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

/// Ratios of game window height `(left, top, right, bottom)` for the remnant choice list text column.
pub const TEXT: (f64, f64, f64, f64) = (0.15, 0.14, 0.50, 0.635);
/// The text of a tag whose price is still looked for. A ring is painted in its place.
pub const WAITING: &str = "...";
pub const ASIDE: f64 = 0.048;
pub const MIDDLE: f64 = 0.009;
/// The middle of a row of two lines is this much above that of its name: 26 pixels of 1440.
const ABOVE: f64 = 0.018;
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
    /// The name is on the second line of the row, below its runes.
    pub tall: bool,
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

/// `(x, y, width, height)` of the box of a tag.
type Pill = (f32, f32, f32, f32);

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
    /// How far the spinners have turned, and since when.
    turned: f32,
    turned_at: Option<Instant>,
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
            turned: 0.0,
            turned_at: None,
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

    /// Turns the spinners of the prices that are still looked for.
    pub fn turn(&mut self) {
        if !self.visible || self.turned_at.is_some_and(|at| at.elapsed() < Duration::from_millis(75)) || !self.tags().iter().any(|t| t.spinning) {
            return;
        }
        self.turned_at = Some(Instant::now());
        self.turned = (self.turned + 0.1) % 1.0;
        self.repaint();
    }

    /// No more prices come.
    pub fn stop_waiting(&mut self) {
        self.rows.iter_mut().for_each(|row| row.gathering = false);
        self.loading = false;
        self.repaint();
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
            return if self.loading || row.gathering { (WAITING.into(), true) } else { (if row.name.is_empty() { "not read" } else { "no price" }.into(), false) };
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
            let y = (f64::from(row.top) + (MIDDLE - if row.tall { ABOVE } else { 0.0 }) * h).round() as i32 + self.shift;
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

    fn font_size(&self) -> f32 {
        (0.0125 * f64::from(self.game.h)).round().max(11.0) as f32
    }

    /// The tags with their boxes `(x, y, width, height)` in the window of the game.
    fn placed(&self) -> Vec<(Tag, Pill)> {
        let font_sz = self.font_size();
        let icon_sz = (font_sz + 5.0).round();
        let place = |tag: Tag| {
            let has_icon = tag.icon.as_deref().is_some_and(|p| self.thumbnail(p, icon_sz as u32).is_some());
            let (text_w, text_h) = if tag.text == WAITING { (icon_sz, icon_sz) } else { measure_rich_price(&tag.text, font_sz, &self.orbs) };
            let (w, h) = (if has_icon { icon_sz + 5.0 } else { 0.0 } + text_w + 16.0, text_h.max(if has_icon { icon_sz } else { 0.0 }) + 8.0);
            let x = (tag.x as f32).clamp(0.0, (self.game.w as f32 - w).max(0.0));
            let y = (tag.y as f32 - h / 2.0).clamp(0.0, (self.game.h as f32 - h).max(0.0));
            (tag, (x, y, w, h))
        };
        self.tags().into_iter().map(place).collect()
    }

    /// Paint the click-through RGBA overlay over the whole game:
    /// rounded `#14120f` pill (alpha 235), `2px #d9a441` best border / `1px #8d7446` bronze border,
    /// choice icon PNG + Segoe UI Bold text + inline orb PNG icons, a turning ring for a price that is looked for.
    pub fn paint(&self) -> RgbaImage {
        self.paint_part(&self.placed(), ScreenBox::new(0, 0, self.game.w, self.game.h))
    }

    fn paint_part(&self, placed: &[(Tag, Pill)], part: ScreenBox) -> RgbaImage {
        let mut c = Canvas2D::new(part.w.max(1) as u32, part.h.max(1) as u32);
        let font_sz = self.font_size();
        let icon_sz = (font_sz + 5.0).round() as u32;
        for (tag, (x, y, pill_w, pill_h)) in placed {
            let (x0, y0) = (x - part.x as f32, y - part.y as f32);
            let fill = [0x14, 0x12, 0x0f, 235]; // BOX alpha 235
            let (border, bw) = if tag.best { ([0xd9, 0xa4, 0x41, 255], 2.0) } else { ([0x8d, 0x74, 0x46, 255], 1.0) };
            c.rounded_rect(x0, y0, *pill_w, *pill_h, 3.0, Some(fill), Some((border, bw)));

            let mid_y = y0 + pill_h / 2.0;
            let mut cur_x = x0 + 8.0;
            if let Some(ic) = tag.icon.as_deref().and_then(|p| self.thumbnail(p, icon_sz)) {
                let iy = (mid_y - icon_sz as f32 / 2.0).round() as i32;
                c.draw_image(&ic, cur_x.round() as i32, iy, icon_sz, icon_sz);
                cur_x += icon_sz as f32 + 5.0;
            }
            if tag.text == WAITING {
                let radius = icon_sz as f32 * 0.36;
                self.paint_ring(&mut c, (cur_x + icon_sz as f32 / 2.0, mid_y), radius);
                continue;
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

    fn paint_ring(&self, c: &mut Canvas2D, (x, y): (f32, f32), radius: f32) {
        c.stroke_ellipse(x, y, radius, radius, 2.0, [0x4a, 0x3f, 0x2c, 255]);
        let arc: Vec<(f32, f32)> = (0..=8)
            .map(|n| {
                let angle = (self.turned + n as f32 / 8.0 * 0.3) * std::f32::consts::TAU;
                (x + radius * angle.cos(), y + radius * angle.sin())
            })
            .collect();
        c.stroke_polyline(&arc, 2.5, [0xd9, 0xa4, 0x41, 255], None);
    }

    fn repaint(&self) {
        let Some(win) = &self.window else { return };
        let placed = if self.visible { self.placed() } else { vec![] };
        if placed.is_empty() {
            return win.hide();
        }
        // Only the part with the tags, because the spinners turn many times a second.
        let edge = |of: fn(&Pill) -> f32, pick: fn(f32, f32) -> f32| placed.iter().map(|(_, b)| of(b)).reduce(pick).unwrap_or(0.0);
        let (left, top) = ((edge(|b| b.0, f32::min) - 2.0).max(0.0) as i32, (edge(|b| b.1, f32::min) - 2.0).max(0.0) as i32);
        let (right, bottom) = (edge(|b| b.0 + b.2, f32::max).ceil() as i32 + 2, edge(|b| b.1 + b.3, f32::max).ceil() as i32 + 2);
        let part = ScreenBox::new(left, top, right - left, bottom - top);
        win.show(ScreenBox::new(self.game.x + left, self.game.y + top, part.w, part.h), self.paint_part(&placed, part), false);
    }
}

#[test]
fn thumbnails_retry_missing_files_and_reuse_scaled_pixels_until_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("gem.png");
    let name = path.to_str().unwrap();
    let mut tags = PriceTagsState::default();
    assert!(tags.thumbnail(name, 20).is_none());
    let source = RgbaImage::from_fn(64, 64, |x, y| image::Rgba([x as u8, y as u8, 17, 255]));
    source.save(&path).unwrap();
    let first = tags.thumbnail(name, 20).unwrap();
    assert_eq!(*first, imageops::resize(&source, 20, 20, imageops::FilterType::Lanczos3));
    assert!(Rc::ptr_eq(&first, &tags.thumbnail(name, 20).unwrap()));
    assert_eq!(tags.thumbnail(name, 24).unwrap().dimensions(), (24, 24));
    tags.hide();
    assert!(tags.thumbnails.borrow().is_empty());
}
