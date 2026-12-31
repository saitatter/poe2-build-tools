//! Visual constants, color palette, icons, image conversion, and GPUI widgets matching `poe2/app/look.py`.
use gpui::{AnyElement, FontWeight, Hsla, RenderImage, Rgba, div, img, prelude::*, px, rgb, rgba};
use image::{Frame, RgbaImage};
use smallvec::smallvec;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub type Rates = BTreeMap<String, f64>;

/// Real wall-clock implementation of `poe2::trade::Clock`.
pub struct AppClock;

impl poe2::trade::Clock for AppClock {
    fn now(&self) -> f64 {
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64()
    }

    fn sleep(&self, seconds: f64) {
        if seconds > 0.0 {
            std::thread::sleep(Duration::from_secs_f64(seconds));
        }
    }
}

/// Offline `poe2::trade::Rates` adapter backed by a cached rates map.
pub struct LocalRates(pub Rates);

impl poe2::trade::sales::Rates for LocalRates {
    fn exalted(&mut self, currency: &str) -> poe2::trade::Result<Option<f64>> {
        if currency == "exalted" || currency == "ex" {
            return Ok(Some(1.0));
        }
        Ok(self.0.get(currency).copied())
    }
}

/// Resolve the Path of Building 2 installation directory from `config.json` or standard Windows locations.
pub fn pob_install_dir(home: &Path) -> PathBuf {
    if let Ok(cfg) = poe2::config::read(&home.join("config.json"))
        && let Some(p) = cfg.get("pob").and_then(|v| v.as_str()).filter(|s| !s.is_empty())
    {
        return PathBuf::from(p);
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let p = PathBuf::from(local).join("Programs").join("Path of Building Community (PoE2)");
        if p.is_dir() {
            return p;
        }
    }
    PathBuf::from(r"C:\Program Files\Path of Building Community (PoE2)")
}

/// Path to the shared window options document (`data/window`).
pub fn options_path(data_dir: &Path) -> PathBuf {
    data_dir.join("window")
}

pub const SIDE: u32 = 0x0e0f12;
pub const PANEL: u32 = 0x1c1e23;
pub const FIELD: u32 = 0x2a2d34;
pub const EDGE: u32 = 0x353944;
pub const GOLD: u32 = 0xd9a441;
pub const INK: u32 = 0x1a1a1a;
pub const DONE: u32 = 0x6b5322;
pub const OFF: u32 = 0x565b66;
pub const GOOD: u32 = 0x8fdc8f;
pub const BAD: u32 = 0xff9a80;
pub const BACK: u32 = 0x16181c;
pub const MUTED: u32 = 0x969aa3;
pub const TEXT: u32 = 0xe4e6eb;
pub const BUSY: u32 = 0x7ab8ff;

pub const VERDICT_COLORS: &[(&str, u32)] = &[
    ("SELL", 0x8fdc8f),
    ("CRAFT", 0xd9a441),
    ("CHECK", 0x7ab8ff),
    ("HOLD", 0xd4a5ff),
    ("VENDOR", 0x969aa3),
    ("SALVAGE", 0x969aa3),
    ("DISENCHANT", 0x969aa3),
    ("UNDERPRICED", 0xff9a80),
    ("OVERPRICED", 0xf0c265),
];

pub fn verdict_color(verdict: &str) -> u32 {
    VERDICT_COLORS.iter().find(|(k, _)| *k == verdict).map_or(MUTED, |(_, c)| *c)
}

pub fn hex(c: u32) -> Rgba {
    rgb(c)
}

pub fn hex_alpha(c: u32, alpha: u8) -> Rgba {
    rgba((c << 8) | u32::from(alpha))
}

pub fn hsla(c: u32) -> Hsla {
    rgb(c).into()
}

/// Convert an `image::RgbaImage` into a GPUI `Arc<RenderImage>` (note: GPUI expects BGRA pixels in `Frame`).
pub fn to_render_image(mut rgba_img: RgbaImage) -> Arc<RenderImage> {
    for px_val in rgba_img.pixels_mut() {
        let [r, g, b, a] = px_val.0;
        px_val.0 = [b, g, r, a];
    }
    Arc::new(RenderImage::new(smallvec![Frame::new(rgba_img)]))
}

/// Load a PNG/WebP icon from disk into a GPUI `Arc<RenderImage>`.
pub fn load_render_image(path: &Path) -> Option<Arc<RenderImage>> {
    let dyn_img = image::open(path).ok()?;
    Some(to_render_image(dyn_img.to_rgba8()))
}

/// Cache of orb & page icons (`ex`, `chaos`, `div`, `page_stash`, `page_expedition`, `page_waystones`).
#[derive(Default, Clone)]
pub struct IconBank {
    pub images: HashMap<String, Arc<RenderImage>>,
    pub raw_orbs: HashMap<String, RgbaImage>,
}

impl IconBank {
    pub fn load(folder: &Path) -> Self {
        let mut bank = IconBank::default();
        for name in ["ex", "chaos", "div", "page_stash", "page_expedition", "page_waystones"] {
            let p = folder.join(format!("{name}.png"));
            if let Ok(dyn_img) = image::open(&p) {
                let rgba_img = dyn_img.to_rgba8();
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
    let mut row = div().flex().flex_row().items_center().gap(px(4.0));
    let mut tokens = text.split_whitespace().peekable();
    let mut buf = String::new();
    let flush = |row: gpui::Div, buf: &mut String| -> gpui::Div {
        if buf.is_empty() {
            return row;
        }
        let mut d = div().text_size(px(font_size)).text_color(hex(text_color)).child(std::mem::take(buf));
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
            let icon_sz = (font_size + 2.0).max(14.0);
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

/// Progress bar matching `poe2/app/look.py::Bar`.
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
        let fill_col = if self.color != 0 { self.color } else { GOLD };
        let pct = (self.share * 100.0).clamp(0.0, 100.0);
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(div().w_full().h(px(4.0)).rounded(px(2.0)).bg(hex(FIELD)).overflow_hidden().child(div().h_full().w(gpui::relative(pct / 100.0)).bg(hex(fill_col))))
            .when(!self.words.is_empty(), |el| {
                el.child(div().text_size(px(12.0)).text_color(hex(if self.color != 0 { self.color } else { MUTED })).child(self.words.clone()))
            })
            .into_any_element()
    }
}

/// Every interactive button in the app carries a label and an explanation (verified by `tests/app.rs`).
#[derive(Debug, Clone)]
pub struct ButtonSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub primary: bool,
}

pub fn render_button_visual(label: &str, primary: bool, active: bool, enabled: bool) -> gpui::Div {
    let (bg, fg, border) = if !enabled {
        (FIELD, OFF, EDGE)
    } else if primary {
        (GOLD, INK, GOLD)
    } else if active {
        (DONE, TEXT, GOLD)
    } else {
        (FIELD, TEXT, EDGE)
    };
    let mut el =
        div().px(px(10.0)).py(px(5.0)).rounded(px(4.0)).bg(hex(bg)).border_1().border_color(hex(border)).text_size(px(12.5)).text_color(hex(fg)).child(label.to_owned());
    if primary {
        el = el.font_weight(FontWeight::SEMIBOLD);
    }
    if enabled {
        el = el.cursor_pointer();
    }
    el
}

pub fn section_head(title: &str) -> AnyElement {
    div().text_size(px(11.0)).font_weight(FontWeight::SEMIBOLD).text_color(hex(GOLD)).pt(px(8.0)).pb(px(3.0)).child(title.to_uppercase()).into_any_element()
}

pub fn load_fontin_font(cx: &mut gpui::App, home: &Path) {
    let path = home.join("data").join("fonts").join("Fontin-SmallCaps.ttf");
    if let Ok(bytes) = std::fs::read(&path) {
        let _ = cx.text_system().add_fonts(vec![std::borrow::Cow::Owned(bytes)]);
    }
}
