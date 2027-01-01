// SPDX-License-Identifier: AGPL-3.0-only
//! Price check overlay panel state and GPUI renderer.
use crate::{
    canvas2d::Canvas2D,
    card::Rect,
    look::{BAD, GOOD, IconBank, Rates, glyph, hex, pob_install_dir, price_inline, to_render_image},
    overlay,
    plate::{PlateAssets, PlateLayout},
    stash_state::OnYou,
};
use chrono::DateTime;
use exilekit::{
    affixes,
    items::parse,
    stash_jobs,
    stash_tab::{age, money},
};
use gpui::{AnyElement, Bounds, MouseButton, RenderImage, div, img, prelude::*, px, size};
use image::RgbaImage;
use regex::Regex;
use serde_json::{Map, Value, json};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
};

pub const WIDE: f32 = 560.0;
pub const NARROW: f32 = 440.0;
pub const FIELD: f32 = 62.0;

pub const NIGHT: u32 = 0x0b0a09;
pub const BOX: u32 = 0x14120f;
pub const LINE: u32 = 0x3b3226;
pub const BRONZE: u32 = 0x8d7446;
pub const GOLD: u32 = 0xd9a441;
pub const WORDS: u32 = 0xe6dcc6;
pub const DIM: u32 = 0x938a7a;

static PARENS_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\((?:-?[\d.]+--?[\d.]+|[a-z]+)\)").unwrap());
static NUM_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+(?:\.\d+)?").unwrap());

fn plain_mod(line: &str) -> String {
    let bare = affixes::bare_words(line);
    PARENS_RE.replace_all(&bare, "").trim().to_owned()
}

fn format_g(v: f64) -> String {
    let r = (v * 100.0).round() / 100.0;
    if (r - r.round()).abs() < 1e-6 {
        format!("{:.0}", r)
    } else if ((r * 10.0) - (r * 10.0).round()).abs() < 1e-6 {
        format!("{:.1}", r)
    } else {
        format!("{:.2}", r)
    }
}

fn listed_at(iso: &str) -> Option<f64> {
    DateTime::parse_from_rfc3339(iso).ok().map(|dt| dt.timestamp() as f64)
}

fn short_currency(c: &str) -> &str {
    match c {
        "exalted" => "ex",
        "divine" => "div",
        other => other,
    }
}

/// Format a price range `(low, high)` in one shared orb unit chosen by `typical`.
pub fn between(low: f64, high: Option<f64>, typical: f64, rates: &Rates) -> String {
    let Some(high) = high else {
        return money(Some(low), rates, true);
    };
    if (high - low).abs() < 1e-6 {
        return money(Some(low), rates, true);
    }
    let divine = rates.get("divine").copied().filter(|&r| r > 0.0);
    let chaos = rates.get("chaos").copied().filter(|&r| r > 0.0);
    let (unit, div) = if let Some(d) = divine
        && typical >= d * 0.9
    {
        ("div", d)
    } else if let Some(c) = chaos
        && typical >= c * 0.9
    {
        ("chaos", c)
    } else {
        ("ex", 1.0)
    };
    let fmt = |v: f64| {
        let q = v / div;
        if (q - q.round()).abs() < 0.05 || q >= 10.0 { format!("{:.0}", q) } else { format!("{:.1}", q) }
    };
    format!("{} to {} {unit}", fmt(low), fmt(high))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub amount: f64,
    pub currency: String,
    pub ilvl: u32,
    pub seller: String,
    pub listed: String,
}

impl Offer {
    pub fn from_value(v: &Value) -> Option<Self> {
        Some(Offer {
            amount: v["amount"].as_f64()?,
            currency: v["currency"].as_str().unwrap_or("exalted").to_owned(),
            ilvl: v["ilvl"].as_u64().unwrap_or(0) as u32,
            seller: v["seller"].as_str().unwrap_or("").to_owned(),
            listed: v["listed"].as_str().unwrap_or("").to_owned(),
        })
    }

    pub fn in_exalted(&self, rates: &Rates) -> f64 {
        let unit = match self.currency.as_str() {
            "divine" | "div" => rates.get("divine").copied().unwrap_or(1.0),
            "chaos" => rates.get("chaos").copied().unwrap_or(1.0),
            _ => 1.0,
        };
        self.amount * unit
    }
}

#[derive(Debug, Clone)]
pub struct ModChoice {
    pub text: String,
    pub base_roll: Option<f64>,
    pub min_roll: Option<f64>,
    pub min_text: String,
    pub ticked: bool,
}

#[derive(Debug, Clone)]
pub struct PricePanelState {
    pub visible: bool,
    pub item_text: String,
    pub title: String,
    pub rarity: String,
    pub is_currency: bool,
    pub stack: u32,
    pub rows: Vec<ModChoice>,
    pub roll_factor: f64,
    pub worth: Option<f64>,
    pub low: Option<f64>,
    pub high: Option<f64>,
    pub matches: Option<usize>,
    pub grade_score: Option<i64>,
    pub offers: Vec<Offer>,
    pub rates: Rates,
    pub note: String,
    pub ask_label: String,
    pub status: String,
    pub meanwhile: Option<String>,
    pub searching: bool,
    pub on_you: OnYou,
    pub sort_by: String,
    pub sort_desc: bool,
    pub down: bool,
    pub frame: Rect,
    /// Where the user moved it to. Without it, it opens in the middle of the game's screen.
    pub place: Option<(i32, i32)>,
    /// Where the app put it last: when it is elsewhere, the user moved it.
    pub put_at: Option<(i32, i32)>,
    moved: bool,
    /// The window of the game.
    pub game: usize,
}

impl Default for PricePanelState {
    fn default() -> Self {
        PricePanelState {
            visible: false,
            item_text: String::new(),
            title: String::new(),
            rarity: String::new(),
            is_currency: false,
            stack: 1,
            rows: vec![],
            roll_factor: 0.8,
            worth: None,
            low: None,
            high: None,
            matches: None,
            grade_score: None,
            offers: vec![],
            rates: Rates::new(),
            note: String::new(),
            ask_label: String::new(),
            status: String::new(),
            meanwhile: None,
            searching: false,
            on_you: OnYou::Unknown,
            sort_by: "price".into(),
            sort_desc: false,
            down: false,
            frame: Rect::new(100, 100, 440, 405),
            place: None,
            put_at: None,
            moved: false,
            game: 0,
        }
    }
}

/// What the item does on the character, line by line with its colour.
pub fn fit_lines(on_you: &OnYou) -> Vec<(String, u32)> {
    match on_you {
        OnYou::Unknown => vec![],
        OnYou::Measuring => vec![("Measuring on your character...".into(), DIM)],
        OnYou::Failed(why) => vec![(format!("Not measured on your character: {why}"), DIM)],
        OnYou::Known(fit) => {
            let color = if fit.better() {
                GOOD
            } else if fit.score < 0.0 {
                BAD
            } else {
                WORDS
            };
            let mut lines = vec![(format!("On you: {}", fit.place()), DIM), (fit.change(), color)];
            let against = fit.against();
            if !against.is_empty() {
                lines.push((against, GOLD));
            }
            lines
        }
    }
}

impl PricePanelState {
    pub fn load_with_options(data_dir: &Path) -> Self {
        let opts = stash_jobs::options(data_dir);
        let mut s = Self::default();
        if let Some(arr) = opts.extra.get("offers_by").and_then(Value::as_array)
            && arr.len() == 2
            && let Some(col) = arr[0].as_str()
        {
            s.sort_by = col.to_owned();
            s.sort_desc = arr[1].as_bool().unwrap_or(false);
        }
        s.place = opts.extra.get("panel_at").and_then(|v| Some((v[0].as_i64()? as i32, v[1].as_i64()? as i32)));
        s
    }

    /// Takes over where its window is. Returns the new place once the user has moved it and let go.
    pub fn follow(&mut self, at: overlay::ScreenBox) -> Option<(i32, i32)> {
        self.frame = Rect::new(at.x, at.y, at.w, at.h);
        if self.put_at.is_some_and(|put| put != (at.x, at.y)) {
            self.put_at = Some((at.x, at.y));
            self.place = self.put_at;
            self.moved = true;
        }
        if !self.moved || overlay::pressed() {
            return None;
        }
        self.moved = false;
        self.place
    }

    pub fn has_numbered_rows(&self) -> bool {
        self.rows.iter().any(|r| r.base_roll.is_some())
    }

    pub fn show_item(&mut self, text: &str, choices: Vec<(String, Option<f64>, bool)>) {
        let parsed = parse(text);
        self.item_text = text.to_owned();
        self.title = parsed.title.clone();
        self.rarity = parsed.rarity.clone();
        self.is_currency = parsed.rarity == "Currency" || parsed.class == "Stackable Currency";
        self.stack = parsed.stack.max(1);
        self.roll_factor = 0.8;
        self.rows = choices
            .into_iter()
            .map(|(text, value, ticked)| {
                let rolled: Vec<f64> = NUM_RE.find_iter(&text).take(2).filter_map(|m| m.as_str().parse::<f64>().ok()).collect();
                let sign = if value.unwrap_or(0.0) < 0.0 { -1.0 } else { 1.0 };
                let base_roll =
                    if value.is_some() { if !rolled.is_empty() { Some(sign * rolled.iter().sum::<f64>() / rolled.len() as f64) } else { value } } else { None };
                let min_roll = base_roll.map(|r| {
                    let mult = if r > 0.0 { 0.8 } else { 1.2 };
                    ((r * mult) * 100.0).round() / 100.0
                });
                let min_text = min_roll.map_or_else(String::new, format_g);
                let ticked = ticked && parsed.rarity != "Unique";
                ModChoice { text, base_roll, min_roll, min_text, ticked }
            })
            .collect();
        self.worth = None;
        self.low = None;
        self.high = None;
        self.matches = None;
        self.grade_score = None;
        self.offers.clear();
        self.note.clear();
        self.ask_label.clear();
        self.meanwhile = None;
        self.status.clear();
        self.searching = false;
        self.on_you = OnYou::Unknown;
        self.visible = true;
    }

    pub fn show_price(&mut self, entry: &Value, fallback_rates: &Rates, meanwhile: Option<&str>) {
        let mut rates = fallback_rates.clone();
        if let Some(obj) = entry["rates"].as_object() {
            let mut from_entry = Rates::new();
            for (k, v) in obj {
                if let Some(n) = v.as_f64() {
                    from_entry.insert(k.clone(), n);
                }
            }
            if !from_entry.is_empty() {
                rates = from_entry;
            }
        }
        self.rates = rates;
        self.worth = entry["worth"].as_f64();
        self.low = entry["price"]["low"].as_f64();
        self.high = entry["price"]["high"].as_f64();
        self.matches = entry["price"]["matches"].as_u64().map(|n| n as usize);
        self.grade_score = entry["grade"]["score"].as_i64().or_else(|| entry["grade"]["score"].as_f64().map(|v| v.round() as i64));
        self.offers = entry["price"]["offers"].as_array().into_iter().flatten().filter_map(Offer::from_value).collect();
        self.meanwhile = meanwhile.map(str::to_owned);
        self.searching = meanwhile.is_some();
        if let Some(w) = self.worth {
            self.note = stash_jobs::price_note(w, &self.rates);
            let ask_words = self.note.strip_prefix("~price ").unwrap_or(&self.note);
            self.ask_label = format!("List it for {ask_words}");
        } else {
            self.note.clear();
            self.ask_label.clear();
        }
        self.visible = true;
    }

    pub fn set_searching(&mut self, message: &str) {
        self.searching = true;
        self.status = message.to_owned();
        self.visible = true;
    }

    /// Whether it is open for this item.
    pub fn shows(&self, text: &str) -> bool {
        self.visible && self.item_text == text
    }

    pub fn say(&mut self, message: &str) {
        self.searching = false;
        self.status = message.to_owned();
    }

    pub fn toggle(&mut self, idx: usize) {
        if let Some(row) = self.rows.get_mut(idx) {
            row.ticked = !row.ticked;
        }
    }

    /// Adjust all modifier min-roll thresholds by `factor` (1.0 = Exact, 0.9 = -10%, 0.8 = -20%).
    pub fn lower(&mut self, factor: f64) {
        self.roll_factor = factor;
        for row in &mut self.rows {
            row.min_roll = row.base_roll.map(|r| {
                let mult = if r > 0.0 { factor } else { 2.0 - factor };
                ((r * mult) * 100.0).round() / 100.0
            });
            row.min_text = row.min_roll.map_or_else(String::new, format_g);
        }
    }

    pub fn edit_min_text(&mut self, idx: usize, text: String) {
        if let Some(row) = self.rows.get_mut(idx) {
            row.min_text = text.clone();
            row.min_roll = text.trim().replace(',', ".").parse::<f64>().ok();
        }
    }

    pub fn chosen(&self) -> Vec<(String, Option<f64>)> {
        self.rows.iter().filter(|r| r.ticked).map(|r| (r.text.clone(), r.min_roll)).collect()
    }

    pub fn asked_short(&self) -> Option<String> {
        let w = self.worth?;
        let (count, orb) = stash_jobs::ask_in(w, &self.rates);
        Some(format!("{count} {}", short_currency(orb)))
    }

    pub fn sort_by(&mut self, column: &str, data_dir: Option<&Path>) {
        if self.sort_by == column {
            self.sort_desc = !self.sort_desc;
        } else {
            self.sort_by = column.to_owned();
            self.sort_desc = matches!(column, "ilvl" | "listed");
        }
        if let Some(dir) = data_dir {
            let mut m = Map::new();
            m.insert("offers_by".into(), json!([self.sort_by, self.sort_desc]));
            let _ = stash_jobs::remember(dir, &m);
        }
    }

    pub fn sorted_offers(&self) -> Vec<Offer> {
        let mut out = self.offers.clone();
        let desc = self.sort_desc;
        match self.sort_by.as_str() {
            "ilvl" => out.sort_by(|a, b| if desc { b.ilvl.cmp(&a.ilvl) } else { a.ilvl.cmp(&b.ilvl) }),
            "listed" => out.sort_by(|a, b| if desc { b.listed.cmp(&a.listed) } else { a.listed.cmp(&b.listed) }),
            "seller" => out.sort_by(|a, b| {
                let (ka, kb) = (a.seller.to_ascii_lowercase(), b.seller.to_ascii_lowercase());
                if desc { kb.cmp(&ka) } else { ka.cmp(&kb) }
            }),
            _ => out.sort_by(|a, b| {
                let (pa, pb) = (a.in_exalted(&self.rates), b.in_exalted(&self.rates));
                if desc { pb.total_cmp(&pa) } else { pa.total_cmp(&pb) }
            }),
        }
        out
    }

    /// Headline price display text (with `≈ ` prefix when showing an interim estimate while searching).
    pub fn headline(&self) -> String {
        let Some(w) = self.worth else {
            return if self.searching { self.status.clone() } else { "No price known.".into() };
        };
        let base = money(Some(w), &self.rates, true);
        if self.meanwhile.is_some() { format!("\u{2248} {base}") } else { base }
    }

    /// Check mouse & foreground window: close the panel if user clicked outside (not dragging)
    /// or switched to another window (including the main app window, but NOT `panel_hwnd` itself).
    pub fn look_around(&mut self, game_hwnd: usize, panel_hwnd: usize) -> bool {
        if !self.visible {
            return false;
        }
        let (fg, ours) = overlay::front();
        let down = overlay::pressed();
        let (cx, cy) = overlay::cursor_pos();
        let inside = self.frame.x <= cx && cx <= self.frame.right() && self.frame.y <= cy && cy <= self.frame.bottom();
        let allowed_fg = fg == 0 || fg == game_hwnd || (panel_hwnd != 0 && fg == panel_hwnd) || (panel_hwnd == 0 && ours && inside);
        if !allowed_fg {
            self.visible = false;
            self.down = false;
            return false;
        }
        if down {
            if !inside && !self.down {
                self.visible = false;
                return false;
            }
            if inside {
                self.down = true;
            }
        } else {
            self.down = false;
        }
        self.visible
    }
}

/// Draw the 1:1 the app Search button (double bronze frame + overlapping side diamonds + busy bar).
pub fn paint_ornate_button(wide: f32, lit: bool, busy_step: Option<f32>, font_bytes: &[u8]) -> RgbaImage {
    let w = wide.round().max(40.0) as u32;
    let h = 48u32;
    let mut c = Canvas2D::new(w, h);
    let bw = (wide - 17.0).max(10.0);
    let top_col = if lit { [0x2b, 0x24, 0x1a, 255] } else { [0x1d, 0x19, 0x14, 255] };
    let bot_col = if lit { [0x1a, 0x15, 0x0f, 255] } else { [0x11, 0x0f, 0x0c, 255] };
    let outer_col = if lit { [0xd8, 0xbd, 0x84, 255] } else { [0x8d, 0x74, 0x46, 255] };
    let inner_col = [0x3b, 0x32, 0x26, 255];
    let night = [0x0b, 0x0a, 0x09, 255];
    let bronze = [0x8d, 0x74, 0x46, 255];
    let gold_hi = [0xd8, 0xbd, 0x84, 255];

    c.fill_rect_gradient(8.5, 1.5, bw, 37.0, 0.0, 0.0, 0.0, 40.0, &[(0.0, top_col), (1.0, bot_col)]);
    c.stroke_rect(8.5, 1.5, bw, 37.0, 1.0, outer_col);
    c.stroke_rect(11.5, 4.5, (bw - 6.0).max(1.0), 31.0, 1.0, inner_col);

    for x in [8.5_f32, wide - 8.5] {
        let big = [(x - 8.0, 20.0), (x, 12.0), (x + 8.0, 20.0), (x, 28.0)];
        c.fill_polygon(&big, Some(night), Some((bronze, 1.2)));
        let small = [(x - 3.0, 20.0), (x, 17.0), (x + 3.0, 20.0), (x, 23.0)];
        c.fill_polygon(&small, Some(bronze), Some((gold_hi, 1.0)));
    }

    let txt_col = if lit { [0xff, 0xf4, 0xd8, 255] } else { [0xe6, 0xdc, 0xc6, 255] };
    let _ = font_bytes;
    c.draw_text("Search", wide / 2.0, 20.0, 15.0, txt_col, None, true, true);

    if let Some(step) = busy_step {
        let long = bw * 0.3;
        let x0 = (8.5 + (bw + long) * (step % 1.0) - long).max(8.5);
        let x1 = (x0 + long).min(8.5 + bw);
        if x1 > x0 {
            c.fill_rect(x0, 43.0, x1 - x0, 2.0, gold_hi);
        }
    }
    c.into_rgba()
}

/// Draw a crisp 18x18 diamond choice indicator.
fn paint_diamond_icon(checked: bool, hovered: bool) -> Arc<RenderImage> {
    let mut c = Canvas2D::new(18, 18);
    let edge = if checked || hovered { [0xd8, 0xbd, 0x84, 255] } else { [0x8d, 0x74, 0x46, 255] };
    let cx = 9.0_f32;
    let cy = 9.0_f32;
    let outer = [(cx - 6.5, cy), (cx, cy - 6.5), (cx + 6.5, cy), (cx, cy + 6.5)];
    c.fill_polygon(&outer, None, Some((edge, 1.2)));
    if checked {
        let inner_col = [0xf4, 0xe3, 0xb8, 255];
        let inner = [(cx - 2.6, cy), (cx, cy - 2.6), (cx + 2.6, cy), (cx, cy + 2.6)];
        c.fill_polygon(&inner, Some(inner_col), Some((inner_col, 1.0)));
    }
    to_render_image(c.into_rgba())
}

pub type PanelCallback = Arc<dyn Fn(String, Vec<(String, Option<f64>)>) + Send + Sync>;

struct CachedPlate {
    key: (String, Vec<usize>, u32),
    layout: PlateLayout,
    image: Arc<RenderImage>,
    /// `(row_idx_in_state, line_idx_in_plate)` for each matched `ModChoice`.
    line_map: Vec<(usize, usize)>,
}

/// Interactive GPUI popup window view for `PricePanelState` over the game (`WindowKind::PopUp`),
/// styled (PoE bronze/night double frame, exact `Plate` with
/// PoB header & Fontin SmallCaps, clickable highlighted modifier lines with inline `min` roll boxes,
/// diamond roll choices, `Ornate` Search button, and dynamic content-fitted window sizing).
pub struct PricePanelView {
    pub state: Arc<Mutex<PricePanelState>>,
    pub icons: IconBank,
    pub plate_assets: PlateAssets,
    pub league: String,
    pub data_dir: PathBuf,
    pub on_search: PanelCallback,
    pub on_open: PanelCallback,
    cached_plate: Option<CachedPlate>,
    last_window_size: (u32, u32),
    editing_row: Option<usize>,
    diamond_off: Arc<RenderImage>,
    diamond_on: Arc<RenderImage>,
}

impl PricePanelView {
    pub fn new(
        state: Arc<Mutex<PricePanelState>>,
        icons: IconBank,
        plate_assets: PlateAssets,
        league: String,
        data_dir: PathBuf,
        on_search: PanelCallback,
        on_open: PanelCallback,
    ) -> Self {
        PricePanelView {
            state,
            icons,
            plate_assets,
            league,
            data_dir,
            on_search,
            on_open,
            cached_plate: None,
            last_window_size: (0, 0),
            editing_row: None,
            diamond_off: paint_diamond_icon(false, false),
            diamond_on: paint_diamond_icon(true, false),
        }
    }

    fn ensure_plate(&mut self, snap: &PricePanelState) -> &CachedPlate {
        let numbered = snap.has_numbered_rows();
        let panel_w = if numbered { WIDE } else { NARROW };
        let plate_w = panel_w - 24.0;
        let home = self.data_dir.parent().unwrap_or(&self.data_dir);
        let pob_dir = pob_install_dir(home);

        // Build layout once to map ModChoices -> plate line indices
        let parsed = parse(&snap.item_text);
        let sent = affixes::sent(&self.data_dir, &snap.item_text).ok().flatten();
        let known = sent.as_ref().map(affixes::of_listing);
        let aff_rows = affixes::rows(&snap.item_text, known.as_ref(), &pob_dir);
        let look = affixes::look(&parsed, &aff_rows, known.as_ref());
        let aside = if numbered { Some(FIELD + 4.0) } else { Some(0.0) };
        let layout = PlateLayout::build(&parsed, &aff_rows, &look, 1.0, plate_w, aside, &self.plate_assets);

        let plate_lines = layout.lines();
        let mut by_plain: HashMap<String, usize> = HashMap::new();
        for (n, (line, _, _)) in plate_lines.iter().enumerate() {
            by_plain.insert(plain_mod(line), n);
        }
        let mut line_map = vec![];
        let mut marked_vec = vec![];
        for (row_idx, row) in snap.rows.iter().enumerate() {
            if let Some(&line_idx) = by_plain.get(&plain_mod(&row.text)) {
                line_map.push((row_idx, line_idx));
                if row.ticked {
                    marked_vec.push(line_idx);
                }
            }
        }
        marked_vec.sort_unstable();

        let key = (snap.item_text.clone(), marked_vec.clone(), panel_w.round() as u32);
        let needs_rebuild = self.cached_plate.as_ref().is_none_or(|c| c.key != key);
        if needs_rebuild {
            let marked: HashSet<usize> = marked_vec.into_iter().collect();
            let rgba = layout.paint(&marked, &self.plate_assets);
            let image = to_render_image(rgba);
            self.cached_plate = Some(CachedPlate { key, layout, image, line_map });
        }
        self.cached_plate.as_ref().unwrap()
    }
}

impl gpui::Render for PricePanelView {
    fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        let snap = self.state.lock().unwrap().clone();
        let numbered = snap.has_numbered_rows();
        let panel_w = if numbered { WIDE } else { NARROW };
        let inner_w = panel_w - 24.0;

        let cached = self.ensure_plate(&snap);
        let plate_w = cached.layout.width;
        let plate_h = cached.layout.height;
        let plate_img = cached.image.clone();
        let line_map = cached.line_map.clone();
        let line_rects: Vec<(f32, f32)> = cached.layout.placed.iter().map(|p| (p.y, p.height)).collect();

        // Compute exact content height, so there is zero dead black space.
        let mut content_h = 34.0 + 8.0 + plate_h; // header + gap + plate
        if numbered && !snap.is_currency {
            content_h += 8.0 + 26.0; // Exact / -10% / -20% row
        }
        let has_sub = snap.worth.is_some() && (snap.stack > 1 || snap.low.is_some() || snap.matches.is_some() || snap.grade_score.is_some() || snap.meanwhile.is_some());
        let price_box_h = if snap.worth.is_none() {
            58.0
        } else if has_sub {
            72.0
        } else {
            50.0
        };
        content_h += 8.0 + price_box_h;
        let fit = fit_lines(&snap.on_you);
        let fit_rows: usize = fit.iter().map(|(words, _)| (crate::canvas2d::measure_text(words, 12.5, true).0 * 1.08 / (inner_w - 20.0)).ceil().max(1.0) as usize).sum();
        if !fit.is_empty() {
            content_h += 8.0 + 14.0 + fit_rows as f32 * 17.0;
        }
        let shown_offers = snap.offers.len().min(10);
        if shown_offers > 0 {
            content_h += 8.0 + 18.0 + 24.0 + (shown_offers as f32 * 23.0);
        }
        if !snap.is_currency {
            content_h += 8.0 + 48.0; // Ornate Search button
        }
        content_h += 8.0 + 26.0 + 12.0; // footer + bottom padding
        let panel_h = content_h.ceil().clamp(220.0, 880.0);

        let target_sz = (panel_w.round() as u32, panel_h.round() as u32);
        if self.last_window_size != target_sz {
            self.last_window_size = target_sz;
            let (hwnd, scale, state) = (overlay::native_handle(window), window.scale_factor(), self.state.clone());
            // Later, because the window must not be drawn again while it is being drawn.
            cx.spawn(async move |_, _| {
                let (place, game) = {
                    let st = state.lock().unwrap();
                    (st.place, st.game)
                };
                let put = overlay::fit_behind(hwnd, (panel_w * scale).round() as i32, (panel_h * scale).round() as i32, place, game);
                state.lock().unwrap().put_at = put;
            })
            .detach();
        }

        // Build interactive Plate container: image + clickable hit strips + inline 62x22 min roll fields
        let mut plate_box = div().relative().w(px(plate_w)).h(px(plate_h)).child(img(plate_img).w(px(plate_w)).h(px(plate_h)));
        for &(row_idx, line_idx) in &line_map {
            let Some(&(ly, lh)) = line_rects.get(line_idx) else { continue };
            let click_w = if numbered { (plate_w - FIELD - 4.0).max(40.0) } else { plate_w };
            plate_box = plate_box.child(
                div()
                    .id(gpui::SharedString::from(format!("pp-line-{row_idx}")))
                    .absolute()
                    .left(px(0.0))
                    .top(px(ly))
                    .w(px(click_w))
                    .h(px(lh))
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.editing_row = None;
                            this.state.lock().unwrap().toggle(row_idx);
                            cx.notify();
                        }),
                    ),
            );
            if let Some(row) = snap.rows.get(row_idx)
                && row.base_roll.is_some()
            {
                let active_edit = self.editing_row == Some(row_idx);
                let val_txt = if active_edit { format!("{}|", row.min_text) } else { row.min_text.clone() };
                plate_box = plate_box.child(
                    div()
                        .id(gpui::SharedString::from(format!("pp-min-{row_idx}")))
                        .absolute()
                        .left(px(plate_w - FIELD))
                        .top(px((ly - 1.0).max(0.0)))
                        .w(px(FIELD))
                        .h(px(22.0))
                        .px(px(5.0))
                        .bg(hex(0x1b1916))
                        .border_1()
                        .border_color(hex(if active_edit { BRONZE } else { LINE }))
                        .rounded(px(2.0))
                        .cursor_text()
                        .flex()
                        .items_center()
                        .text_size(px(13.0))
                        .text_color(hex(if row.min_text.is_empty() { DIM } else { WORDS }))
                        .child(if val_txt.is_empty() { "min".into() } else { val_txt })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.editing_row = Some(row_idx);
                                cx.notify();
                            }),
                        ),
                );
            }
        }

        let diamond_on = self.diamond_on.clone();
        let diamond_off = self.diamond_off.clone();
        let diamond_choice = |id: &'static str, label: &'static str, active: bool, factor: f64, cx: &mut gpui::Context<Self>| -> AnyElement {
            let ic = if active { diamond_on.clone() } else { diamond_off.clone() };
            div()
                .id(id)
                .h(px(26.0))
                .px(px(8.0))
                .cursor_pointer()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .child(img(ic).w(px(16.0)).h(px(16.0)))
                .child(div().text_size(px(13.0)).text_color(hex(if active { WORDS } else { DIM })).child(label))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.state.lock().unwrap().lower(factor);
                    cx.notify();
                }))
                .into_any_element()
        };

        // Price box subtitle parts (stack, range, matches, score, or still-searching)
        let mut sub_parts: Vec<AnyElement> = vec![];
        if let Some(w) = snap.worth {
            if let Some(ref still) = snap.meanwhile {
                sub_parts.push(div().text_size(px(12.5)).text_color(hex(DIM)).child(still.clone()).into_any_element());
            } else {
                if snap.stack > 1 {
                    let per = money(Some(w / snap.stack as f64), &snap.rates, true);
                    sub_parts.push(price_inline(&format!("{} \u{00d7} {per}", snap.stack), &self.icons, 13.0, WORDS, false));
                }
                if let Some(lo) = snap.low {
                    let rng = between(lo, snap.high, w, &snap.rates);
                    sub_parts.push(price_inline(&rng, &self.icons, 13.0, WORDS, false));
                }
                if let Some(m) = snap.matches.filter(|&n| n > 0) {
                    let col = if m < 4 {
                        BAD
                    } else if m < 20 {
                        GOLD
                    } else {
                        GOOD
                    };
                    sub_parts.push(div().text_size(px(13.0)).text_color(hex(col)).child(format!("{m} listings")).into_any_element());
                }
                if let Some(sc) = snap.grade_score {
                    sub_parts.push(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(4.0))
                            .text_size(px(13.0))
                            .text_color(hex(WORDS))
                            .child("score")
                            .child(div().font_weight(gpui::FontWeight::BOLD).child(sc.to_string()))
                            .into_any_element(),
                    );
                }
            }
        }
        let mut sub_row = div().flex().flex_row().items_center().justify_center().gap(px(8.0));
        for (i, part) in sub_parts.into_iter().enumerate() {
            if i > 0 {
                sub_row = sub_row.child(div().text_size(px(12.0)).text_color(hex(DIM)).child("\u{00b7}"));
            }
            sub_row = sub_row.child(part);
        }

        // Listings table (right Price, right ilvl, left Seller, right Listed age)
        let now = exilekit::store::now();
        let mut offers_col = div().flex().flex_col().gap(px(2.0)).w_full();
        let mut hdr = div().flex().flex_row().items_center().w_full().pb(px(4.0));
        for &(col, label, w, right_align) in
            &[("price", "Price", 112.0, true), ("ilvl", "ilvl", 52.0, true), ("seller", "Seller", 190.0, false), ("listed", "Listed", 0.0, true)]
        {
            let arrow = if snap.sort_by == col { if snap.sort_desc { " \u{25bc}" } else { " \u{25b2}" } } else { "" };
            let is_col = snap.sort_by == col;
            let mut cell = div()
                .id(gpui::SharedString::from(format!("pp-col-{col}")))
                .px(px(4.0))
                .cursor_pointer()
                .flex()
                .items_center()
                .text_size(px(12.5))
                .text_color(hex(if is_col { WORDS } else { DIM }))
                .child(format!("{label}{arrow}"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let dir = this.data_dir.clone();
                    this.state.lock().unwrap().sort_by(col, Some(&dir));
                    cx.notify();
                }));
            if w > 0.0 {
                cell = cell.w(px(w));
            } else {
                cell = cell.flex_1();
            }
            if right_align {
                cell = cell.justify_end();
            }
            hdr = hdr.child(cell);
        }
        offers_col = offers_col.child(hdr);
        for offer in snap.sorted_offers().into_iter().take(10) {
            let p_str = format!("{} {}", format_g(offer.amount), short_currency(&offer.currency));
            let when = listed_at(&offer.listed).map_or_else(String::new, |t| age((now - t).max(0.0)));
            let ilvl_str = if offer.ilvl > 0 { offer.ilvl.to_string() } else { String::new() };
            offers_col = offers_col.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .w_full()
                    .h(px(23.0))
                    .child(div().w(px(112.0)).px(px(4.0)).flex().justify_end().child(price_inline(&p_str, &self.icons, 13.0, WORDS, true)))
                    .child(div().w(px(52.0)).px(px(4.0)).flex().justify_end().text_size(px(12.5)).text_color(hex(WORDS)).child(ilvl_str))
                    .child(div().w(px(190.0)).px(px(4.0)).overflow_hidden().text_size(px(12.5)).text_color(hex(WORDS)).child(offer.seller))
                    .child(div().flex_1().px(px(4.0)).flex().justify_end().text_size(px(12.5)).text_color(hex(WORDS)).child(when)),
            );
        }

        // Ornate Search button image (exact double bronze frame + side diamonds)
        let ornate_img = if !snap.is_currency {
            let step = snap.searching.then_some(0.35);
            let font_bytes = self.plate_assets.ui_font.as_deref().map(Vec::as_slice).unwrap_or(&[]);
            Some(to_render_image(paint_ornate_button(inner_w, false, step, font_bytes)))
        } else {
            None
        };

        let note_copy = snap.note.clone();
        let copy_label = snap.asked_short().map_or_else(|| "Copy price".into(), |s| format!("Copy {s}"));

        div()
            .id("pp-root")
            .size_full()
            .bg(hex(NIGHT))
            .border_1()
            .border_color(hex(BRONZE))
            .p(px(1.0))
            .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, _, cx| {
                let Some(row_idx) = this.editing_row else { return };
                let k = ev.keystroke.key.as_str();
                if k == "escape" || k == "enter" {
                    this.editing_row = None;
                    cx.notify();
                    return;
                }
                let mut st = this.state.lock().unwrap();
                if let Some(row) = st.rows.get(row_idx) {
                    let mut txt = row.min_text.clone();
                    if k == "backspace" {
                        txt.pop();
                        st.edit_min_text(row_idx, txt);
                        cx.notify();
                    } else if let Some(ch) = ev.keystroke.key_char.as_deref()
                        && ch.chars().all(|c| c.is_ascii_digit() || c == '.' || c == '-')
                    {
                        txt.push_str(ch);
                        st.edit_min_text(row_idx, txt);
                        cx.notify();
                    }
                }
            }))
            .child(
                div()
                    .size_full()
                    .border_1()
                    .border_color(hex(0x241f18))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .w_full()
                            .h(px(33.0))
                            .px(px(10.0))
                            .bg(hex(0x161310))
                            .border_b_1()
                            .border_color(hex(LINE))
                            .flex()
                            .flex_row()
                            .items_center()
                            .child(
                                div()
                                    .window_control_area(gpui::WindowControlArea::Drag)
                                    .flex_1()
                                    .h_full()
                                    .pl(px(26.0))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(5.0))
                                    .text_size(px(13.0))
                                    .child(div().text_color(hex(DIM)).child("Price check"))
                                    .child(div().text_color(hex(WORDS)).child(format!("({})", self.league))),
                            )
                            .child(
                                div()
                                    .id("pp-close")
                                    .w(px(26.0))
                                    .h(px(26.0))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(glyph("withdrawn", 12.0, DIM))
                                    .on_click(cx.listener(|this, _, window, _| {
                                        this.state.lock().unwrap().visible = false;
                                        window.remove_window();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .px(px(11.0))
                            .pt(px(8.0))
                            .pb(px(10.0))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(8.0))
                            .child(plate_box)
                            .when(numbered && !snap.is_currency, |el| {
                                el.child(
                                    div()
                                        .w_full()
                                        .flex()
                                        .flex_row()
                                        .justify_center()
                                        .gap(px(10.0))
                                        .child(diamond_choice("pp-r100", "Exact", (snap.roll_factor - 1.0).abs() < 0.01, 1.0, cx))
                                        .child(diamond_choice("pp-r90", "-10%", (snap.roll_factor - 0.9).abs() < 0.01, 0.9, cx))
                                        .child(diamond_choice("pp-r80", "-20%", (snap.roll_factor - 0.8).abs() < 0.01, 0.8, cx)),
                                )
                            })
                            .child(
                                div()
                                    .w_full()
                                    .px(px(10.0))
                                    .py(px(8.0))
                                    .bg(hex(BOX))
                                    .border_1()
                                    .border_color(hex(LINE))
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .gap(px(4.0))
                                    .child(if snap.worth.is_some() {
                                        price_inline(&snap.headline(), &self.icons, 22.0, WORDS, true)
                                    } else if snap.searching {
                                        div().text_size(px(13.0)).text_color(hex(WORDS)).child(snap.status.clone()).into_any_element()
                                    } else {
                                        div()
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .child(div().text_size(px(13.0)).text_color(hex(BAD)).child("No price known."))
                                            .child(div().text_size(px(12.5)).text_color(hex(WORDS)).child(if snap.rows.is_empty() {
                                                "Check it by hand."
                                            } else {
                                                "Try fewer modifiers."
                                            }))
                                            .into_any_element()
                                    })
                                    .when(has_sub, |el| el.child(sub_row)),
                            )
                            .when(!fit.is_empty(), |el| {
                                el.child(
                                    div()
                                        .w_full()
                                        .h(px(14.0 + fit_rows as f32 * 17.0))
                                        .px(px(10.0))
                                        .py(px(6.0))
                                        .bg(hex(BOX))
                                        .border_1()
                                        .border_color(hex(LINE))
                                        .children(
                                            fit.into_iter()
                                                .map(|(words, color)| div().text_size(px(12.5)).line_height(px(17.0)).text_center().text_color(hex(color)).child(words)),
                                        ),
                                )
                            })
                            .when(shown_offers > 0, |el| {
                                el.child(div().w_full().px(px(10.0)).py(px(8.0)).bg(hex(BOX)).border_1().border_color(hex(LINE)).child(offers_col))
                            })
                            .when_some(ornate_img, |el, btn_img| {
                                el.child(div().id("pp-search").w(px(inner_w)).h(px(48.0)).cursor_pointer().child(img(btn_img).w(px(inner_w)).h(px(48.0))).on_click(
                                    cx.listener(|this, _, _, _| {
                                        let st = this.state.lock().unwrap();
                                        (this.on_search)(st.item_text.clone(), st.chosen());
                                    }),
                                ))
                            })
                            .child(
                                div()
                                    .w_full()
                                    .h(px(26.0))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(18.0))
                                    .child(
                                        div()
                                            .id("pp-copy")
                                            .px(px(6.0))
                                            .h(px(26.0))
                                            .cursor_pointer()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(glyph("copy", 13.0, if note_copy.is_empty() { 0x4b463d } else { DIM }))
                                            .child(price_inline(&copy_label, &self.icons, 13.0, if note_copy.is_empty() { 0x4b463d } else { DIM }, false))
                                            .on_click(move |_, _, _| {
                                                if !note_copy.is_empty() {
                                                    overlay::set_clipboard_text(&note_copy);
                                                }
                                            }),
                                    )
                                    .when(!snap.is_currency, |el| {
                                        el.child(
                                            div()
                                                .id("pp-web")
                                                .px(px(6.0))
                                                .h(px(26.0))
                                                .cursor_pointer()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(6.0))
                                                .child(glyph("web", 13.0, DIM))
                                                .child(div().text_size(px(13.0)).text_color(hex(DIM)).child("Open on trade site"))
                                                .on_click(cx.listener(|this, _, _, _| {
                                                    let st = this.state.lock().unwrap();
                                                    (this.on_open)(st.item_text.clone(), st.chosen());
                                                })),
                                        )
                                    }),
                            ),
                    ),
            )
    }
}

/// Initial window bounds for opening `PricePanel` with exact width & estimated height.
pub fn initial_bounds(snap: &PricePanelState) -> Bounds<gpui::Pixels> {
    let w = if snap.has_numbered_rows() { WIDE } else { NARROW };
    let h = if snap.is_currency { 405.0 } else { 520.0 };
    let (x, y) = overlay::spot((w as i32, h as i32), snap.place, snap.game);
    Bounds::new(gpui::point(px(x as f32), px(y as f32)), size(px(w), px(h)))
}
