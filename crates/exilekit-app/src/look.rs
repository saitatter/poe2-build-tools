// SPDX-License-Identifier: AGPL-3.0-only
//! Visual constants, color palette, icons, image conversion, and GPUI widgets.
use exilekit::stash_icons;
use gpui::{AnyElement, AnyView, App, FontWeight, Render, RenderImage, Rgba, Window, div, img, prelude::*, px, rgb, rgba};
use image::{Frame, RgbaImage};
use smallvec::smallvec;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub type Rates = BTreeMap<String, f64>;

/// Offline `exilekit::trade::Rates` adapter backed by a cached rates map.
pub struct LocalRates(pub Rates);

impl exilekit::trade::sales::Rates for LocalRates {
    fn exalted(&mut self, currency: &str) -> exilekit::trade::Result<Option<f64>> {
        if currency == "exalted" || currency == "ex" {
            return Ok(Some(1.0));
        }
        Ok(self.0.get(currency).copied())
    }
}

/// Where Path of Building is, by the settings as they are now.
pub fn pob_install_dir(home: &Path) -> PathBuf {
    let config = exilekit::config::read(&home.join("config.json")).unwrap_or_default();
    let chosen = ["pob_dir", "pob"].iter().filter_map(|key| config.get(*key)?.as_str()).find(|folder| !folder.is_empty());
    exilekit::config::pob_install(chosen.unwrap_or_default())
}

pub const SIDE: u32 = 0x0e0f12;
pub const PANEL: u32 = 0x1c1e23;
pub const FIELD: u32 = 0x2a2d34;
pub const FIELD_HOVER: u32 = 0x3a3e47;
pub const DISABLED_BG: u32 = 0x202228;
pub const EDGE: u32 = 0x353944;
pub const GOLD: u32 = 0xd9a441;
pub const GOLD_HOVER: u32 = 0xefbd5e;
pub const INK: u32 = 0x1a1a1a;
pub const DONE: u32 = 0x6b5322;
pub const OFF: u32 = 0x565b66;
pub const GOOD: u32 = 0x8fdc8f;
pub const BAD: u32 = 0xff9a80;
pub const BACK: u32 = 0x121316;
pub const MUTED: u32 = 0x8d929c;
pub const TEXT: u32 = 0xe4e4e4;
pub const BUSY: u32 = 0x7ab8ff;

pub const NAV_TEXT: u32 = 0xb8bcc6;
pub const NAV_HOVER: u32 = 0x1a1c21;
pub const NAV_ACTIVE: u32 = 0x23211c;
pub const NAV_ACTIVE_TEXT: u32 = 0xfff2c6;

pub const TAB_BG: u32 = 0x35291a;
pub const TAB_HOVER: u32 = 0x4d3c26;
pub const TAB_TEXT: u32 = 0xb9a780;
pub const TAB_ACTIVE_BG: u32 = 0x8a6a36;
pub const TAB_ACTIVE_TEXT: u32 = 0xfff2c6;

/// Windows Segoe Fluent Icons / Segoe MDL2 Assets codepoints.
pub fn glyph_char(name: &str) -> Option<char> {
    let code: u32 = match name {
        "help" => 0xE897,
        "stash" => 0xE7B8,
        "todo" => 0xE9D5,
        "expedition" => 0xE707,
        "wealth" => 0xE9D2,
        "sales" => 0xE8EC,
        "settings" => 0xE713,
        "collect" => 0xE722,
        "price" => 0xE8EF,
        "all" => 0xE8FD,
        "import" => 0xE896,
        "stop" => 0xE71A,
        "copy" => 0xE8C8,
        "web" => 0xE774,
        "filter" => 0xE71C,
        "again" => 0xE72C,
        "sold" => 0xE8FB,
        "undo" => 0xE7A7,
        "off" => 0xE74D,
        "add" => 0xE710,
        "list" => 0xEA37,
        "picture" => 0xE8B9,
        "craft" => 0xE90F,
        "character" => 0xE77B,
        "open" => 0xE8E5,
        "paste" => 0xE77F,
        "plan" => 0xE768,
        "place" => 0xE707,
        "clear" => 0xE75C,
        "check" => 0xE73E,
        "back" => 0xE72B,
        "listed" => 0xE8EC,
        "withdrawn" => 0xE711,
        "menu" => 0xE700,
        "show" => 0xE7B3,
        "save" => 0xE74E,
        "waystones" => 0xE81E,
        "temple" => 0xF0E2,
        _ => return None,
    };
    char::from_u32(code)
}

/// Render a monochrome Windows icon font glyph (`Segoe Fluent Icons`,.
pub fn glyph(name: &str, size: f32, color: u32) -> AnyElement {
    let ch = glyph_char(name).map_or_else(String::new, |c| c.to_string());
    div()
        .font_family("Segoe Fluent Icons")
        .text_size(px(size))
        .line_height(px(size))
        .text_color(hex(color))
        .flex()
        .items_center()
        .justify_center()
        .child(ch)
        .into_any_element()
}

pub fn hex(c: u32) -> Rgba {
    rgb(c)
}

pub fn hex_alpha(c: u32, alpha: u8) -> Rgba {
    rgba((c << 8) | u32::from(alpha))
}

/// Convert an `image::RgbaImage` into a GPUI `Arc<RenderImage>` (note: GPUI expects BGRA pixels in `Frame`).
pub fn to_render_image(mut rgba_img: RgbaImage) -> Arc<RenderImage> {
    for px_val in rgba_img.pixels_mut() {
        let [r, g, b, a] = px_val.0;
        px_val.0 = [b, g, r, a];
    }
    Arc::new(RenderImage::new(smallvec![Frame::new(rgba_img)]))
}

/// A square picture with what is painted in its middle: the pictures of the game leave uneven room around it.
fn centred(picture: &RgbaImage) -> RgbaImage {
    let painted = picture.enumerate_pixels().filter(|(_, _, pixel)| pixel[3] > 40);
    let Some((left, top, right, bottom)) = painted.fold(None, |found: Option<(u32, u32, u32, u32)>, (x, y, _)| {
        let (l, t, r, b) = found.unwrap_or((x, y, x, y));
        Some((l.min(x), t.min(y), r.max(x), b.max(y)))
    }) else {
        return picture.clone();
    };
    let (width, height) = (right - left + 1, bottom - top + 1);
    let side = width.max(height);
    let mut square = RgbaImage::new(side, side);
    let part = image::imageops::crop_imm(picture, left, top, width, height).to_image();
    image::imageops::replace(&mut square, &part, i64::from((side - width) / 2), i64::from((side - height) / 2));
    square
}

/// Twice the size of a picture in the menu, so that a screen of any scale gets a smooth one.
const MENU_PICTURE: u32 = 56;

/// A picture of the game for the menu. They are drawn for larger places and brighter ones: made small in one step they turn grainy, and
/// their dark parts vanish in the menu, so that what is left looks out of line with the words.
fn for_menu(picture: &RgbaImage) -> RgbaImage {
    let mut picture = centred(picture);
    for pixel in picture.pixels_mut() {
        let alpha = f32::from(pixel[3]) / 255.0;
        for part in &mut pixel.0[..3] {
            *part = ((f32::from(*part) / 255.0).powf(0.7) * alpha * 255.0).round() as u8;
        }
    }
    let mut small = image::imageops::resize(&picture, MENU_PICTURE, MENU_PICTURE, image::imageops::FilterType::Lanczos3);
    for pixel in small.pixels_mut() {
        let alpha = f32::from(pixel[3]).max(1.0) / 255.0;
        for part in &mut pixel.0[..3] {
            *part = (f32::from(*part) / alpha).min(255.0) as u8;
        }
    }
    small
}

#[test]
fn a_menu_picture_keeps_its_colour_and_gets_lighter() {
    let small = for_menu(&RgbaImage::from_fn(128, 99, |x, _| image::Rgba(if x < 64 { [60, 30, 20, 255] } else { [60, 30, 20, 0] })));
    assert_eq!(small.dimensions(), (MENU_PICTURE, MENU_PICTURE));
    let middle = small.get_pixel(28, 28);
    assert!(middle[0] > 80 && middle[0] > middle[1] && middle[1] > middle[2] && middle[3] == 255, "{middle:?}");
}

#[test]
fn a_page_icon_is_centred_by_what_is_painted() {
    let mut picture = RgbaImage::new(40, 40);
    for (x, y) in (10..20).flat_map(|x| (0..4).map(move |y| (x, y))) {
        picture.put_pixel(x, y, image::Rgba([9, 9, 9, 255]));
    }
    let square = centred(&picture);
    assert_eq!(square.dimensions(), (10, 10));
    assert!(square.get_pixel(0, 3)[3] == 255 && square.get_pixel(9, 6)[3] == 255 && square.get_pixel(5, 2)[3] == 0);
    assert_eq!(centred(&RgbaImage::new(4, 4)).dimensions(), (4, 4));
}

/// The pictures of the orbs (`ex`, `chaos`, `div`) and of the pages in the menu (`page_stash` and so on).
#[derive(Default, Clone)]
pub struct IconBank {
    pub images: HashMap<String, Arc<RenderImage>>,
    pub raw_orbs: HashMap<String, RgbaImage>,
}

impl IconBank {
    pub fn load(folder: &Path) -> Self {
        let mut bank = IconBank::default();
        for name in stash_icons::names() {
            let p = folder.join(format!("{name}.png"));
            if let Ok(dyn_img) = image::open(&p) {
                let mut rgba_img = dyn_img.to_rgba8();
                if name.starts_with("page_") {
                    rgba_img = for_menu(&rgba_img);
                }
                if matches!(name, "ex" | "chaos" | "div") {
                    bank.raw_orbs.insert(name.to_owned(), rgba_img.clone());
                }
                bank.images.insert(name.to_owned(), to_render_image(rgba_img));
            }
        }
        bank
    }

    pub fn get(&self, name: &str) -> Option<Arc<RenderImage>> {
        self.images.get(name).cloned()
    }
}

/// Render text containing currency tokens (`ex`, `chaos`, `div`) with inline orb PNG icons when available.
pub fn price_inline(text: &str, icons: &IconBank, font_size: f32, text_color: u32, bold: bool) -> AnyElement {
    price_inline_gap(text, icons, font_size, text_color, bold, 4.0, 1.0)
}

/// The price on an item in the stash: bold and close together, with a larger orb.
pub fn badge_inline(text: &str, icons: &IconBank, font_size: f32, text_color: u32) -> AnyElement {
    price_inline_gap(text, icons, font_size, text_color, true, 3.0, 1.35)
}

fn price_inline_gap(text: &str, icons: &IconBank, font_size: f32, text_color: u32, bold: bool, gap: f32, larger: f32) -> AnyElement {
    let mut row = div().flex().flex_row().items_center().justify_center().gap(px(gap));
    let mut tokens = text.split_whitespace().peekable();
    let mut buf = String::new();
    let flush = |row: gpui::Div, buf: &mut String| -> gpui::Div {
        if buf.is_empty() {
            return row;
        }
        let mut d = div().text_size(px(font_size)).line_height(px(font_size + 2.0)).text_color(hex(text_color)).whitespace_nowrap().child(std::mem::take(buf));
        if bold {
            d = d.font_weight(FontWeight::SEMIBOLD);
        }
        row.child(d)
    };
    while let Some(tok) = tokens.next() {
        let clean = tok.trim_end_matches([',', '.', '?', ')', ';']);
        let suffix = &tok[clean.len()..];
        let orb_key = match clean {
            "ex" | "exalted" => Some("ex"),
            "chaos" => Some("chaos"),
            "div" | "divine" => Some("div"),
            _ => None,
        };
        if let Some(key) = orb_key
            && let Some(ic) = icons.get(key)
        {
            row = flush(row, &mut buf);
            let icon_sz = ((font_size + 2.0) * larger).round().max(13.0);
            row = row.child(img(ic).w(px(icon_sz)).h(px(icon_sz)));
            if !suffix.is_empty() {
                buf.push_str(suffix);
            }
        } else {
            if !buf.is_empty() {
                buf.push(' ');
            }
            buf.push_str(tok);
        }
        if tokens.peek().is_none() {
            row = flush(row, &mut buf);
        }
    }
    row.into_any_element()
}

/// Progress bar.
#[derive(Debug, Clone, Default)]
pub struct ProgressBar {
    pub words: String,
    pub share: f32,
    pub color: u32,
}

impl ProgressBar {
    pub fn show(&mut self, words: impl Into<String>, done: f64, total: f64) {
        self.words = words.into();
        self.share = if total > 0.0 { (done / total).clamp(0.0, 1.0) as f32 } else { 0.0 };
    }

    pub fn set_color(&mut self, color: u32) {
        self.color = color;
    }

    pub fn render(&self) -> AnyElement {
        self.render_inline("")
    }

    /// Inline progress bar on the free space of the action row.
    pub fn render_inline(&self, idle_text: &str) -> AnyElement {
        let words = if !self.words.is_empty() { self.words.as_str() } else { idle_text };
        let pct = (self.share * 100.0).clamp(0.0, 100.0);
        let fill_col = if self.color != 0 { self.color } else { DONE };
        let text_col = if self.color != 0 && self.share == 0.0 { self.color } else { TEXT };
        let mut bar = div().flex_1().min_w(px(140.0)).h(px(32.0)).rounded(px(4.0)).relative().overflow_hidden().flex().items_center();
        if self.share > 0.0 {
            bar = bar.bg(hex(FIELD)).child(div().absolute().top_0().left_0().bottom_0().w(gpui::relative(pct / 100.0)).rounded(px(4.0)).bg(hex(fill_col)));
        }
        bar.child(div().relative().px(px(9.0)).text_size(px(12.0)).text_color(hex(text_col)).whitespace_nowrap().overflow_hidden().child(words.to_owned()))
            .into_any_element()
    }
}

pub fn render_icon_button(label: &str, icon_glyph: Option<&str>, primary: bool, active: bool, enabled: bool) -> gpui::Div {
    let (bg, hover_bg, fg, border) = if !enabled {
        (DISABLED_BG, DISABLED_BG, OFF, DISABLED_BG)
    } else if primary {
        (GOLD, GOLD_HOVER, INK, GOLD)
    } else if active {
        (DONE, DONE, TEXT, GOLD)
    } else {
        (FIELD, FIELD_HOVER, TEXT, FIELD)
    };
    let h_pad = if label.is_empty() { 9.0 } else { 11.0 };
    let mut el = div()
        .px(px(h_pad))
        .py(px(5.5))
        .rounded(px(4.0))
        .bg(hex(bg))
        .border_1()
        .border_color(hex(border))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .text_size(px(13.0))
        .text_color(hex(fg));
    if let Some(g) = icon_glyph {
        el = el.child(glyph(g, 14.0, fg));
    }
    if !label.is_empty() {
        el = el.child(label.to_owned());
    }
    if primary {
        el = el.font_weight(FontWeight::SEMIBOLD);
    }
    if enabled {
        el = el.cursor_pointer().hover(move |s| s.bg(hex(hover_bg)));
    }
    el
}

pub fn render_button_visual(label: &str, primary: bool, active: bool, enabled: bool) -> gpui::Div {
    render_icon_button(label, None, primary, active, enabled)
}

pub fn section_head(title: &str) -> AnyElement {
    div().text_size(px(11.0)).font_weight(FontWeight::SEMIBOLD).text_color(hex(GOLD)).pt(px(8.0)).pb(px(3.0)).child(title.to_uppercase()).into_any_element()
}

/// Compact, cleanly wrapped floating hover tooltip (never overflows its box).
struct TooltipCard {
    text: String,
    keys: String,
}

impl Render for TooltipCard {
    fn render(&mut self, _window: &mut Window, _cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let wide = self.text.len() > 38;
        let mut card = div()
            .px(px(8.0))
            .py(px(5.0))
            .bg(hex(0x232730))
            .border_1()
            .border_color(hex(0x4b5160))
            .rounded(px(4.0))
            .overflow_hidden()
            .flex()
            .flex_row()
            .items_start()
            .gap(px(6.0));
        if wide {
            card = card.w(px(260.0));
        }
        card.child(div().flex_1().min_w_0().text_size(px(11.5)).line_height(px(15.0)).text_color(hex(TEXT)).child(self.text.clone())).when(!self.keys.is_empty(), |el| {
            el.child(div().flex_shrink_0().px(px(4.0)).py(px(1.0)).rounded(px(3.0)).bg(hex(FIELD)).text_size(px(10.5)).text_color(hex(GOLD)).child(self.keys.clone()))
        })
    }
}

pub fn tooltip_view(title: impl Into<String>, text: impl Into<String>, keys: impl Into<String>, cx: &mut App) -> AnyView {
    let title = title.into();
    let text = text.into();
    let body = if text.is_empty() { title } else { text };
    let keys = keys.into();
    cx.new(|_| TooltipCard { text: body, keys }).into()
}

/// Custom checkbox (gold center dot when checked).
pub fn checkbox_visual(label: &str, checked: bool) -> gpui::Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .cursor_pointer()
        .child(
            div()
                .w(px(16.0))
                .h(px(16.0))
                .rounded(px(3.0))
                .bg(hex(FIELD))
                .border_1()
                .border_color(hex(if checked { GOLD } else { 0x5b6170 }))
                .flex()
                .items_center()
                .justify_center()
                .when(checked, |el| el.child(div().w(px(8.0)).h(px(8.0)).rounded(px(4.0)).bg(hex(GOLD)))),
        )
        .child(div().text_size(px(13.0)).text_color(hex(TEXT)).child(label.to_owned()))
}

/// Horizontal slider (5px groove, DONE fill, 14px GOLD circle handle).
pub fn slider_visual(value: u8, width: f32) -> gpui::Div {
    let share = (f32::from(value.min(100)) / 100.0).clamp(0.0, 1.0);
    let handle_x = (share * (width - 14.0)).clamp(0.0, width - 14.0);
    let fill_w = (handle_x + 7.0).clamp(0.0, width);
    div()
        .w(px(width))
        .h(px(20.0))
        .relative()
        .cursor_pointer()
        .flex()
        .items_center()
        .child(div().w_full().h(px(5.0)).rounded(px(2.5)).bg(hex(FIELD)))
        .child(div().absolute().left_0().w(px(fill_w)).h(px(5.0)).rounded(px(2.5)).bg(hex(DONE)))
        .child(div().absolute().left(px(handle_x)).w(px(14.0)).h(px(14.0)).rounded(px(7.0)).bg(hex(GOLD)))
}

pub fn load_fontin_font(cx: &mut gpui::App, home: &Path) {
    let path = home.join("data").join("fonts").join("Fontin-SmallCaps.ttf");
    if let Ok(bytes) = std::fs::read(&path) {
        let _ = cx.text_system().add_fonts(vec![std::borrow::Cow::Owned(bytes)]);
    }
}
