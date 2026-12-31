//! Price check overlay panel state and formatting matching `poe2/app/price_panel.py`.
use crate::{
    card::Rect,
    look::{Rates, options_path},
    overlay::{self},
};
use poe2::{items::parse, stash_jobs, stash_tab::money};
use serde_json::{Map, Value, json};
use std::path::Path;

pub const BOX: u32 = 0x101216;
pub const BRONZE: u32 = 0x6b5322;
pub const GOLD: u32 = 0xd9a441;
pub const WORDS: u32 = 0xe8e4d8;
pub const DIM: u32 = 0x8f8a7c;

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
    pub offers: Vec<Offer>,
    pub rates: Rates,
    pub note: String,
    pub ask_label: String,
    pub status: String,
    pub meanwhile: Option<String>,
    pub searching: bool,
    pub sort_by: String,
    pub sort_desc: bool,
    pub down: bool,
    pub frame: Rect,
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
            offers: vec![],
            rates: Rates::new(),
            note: String::new(),
            ask_label: String::new(),
            status: String::new(),
            meanwhile: None,
            searching: false,
            sort_by: "price".into(),
            sort_desc: false,
            down: false,
            frame: Rect::new(100, 100, 520, 440),
        }
    }
}

impl PricePanelState {
    pub fn load_with_options(data_dir: &Path) -> Self {
        let opts = stash_jobs::options(&options_path(data_dir));
        let mut s = Self::default();
        if let Some(arr) = opts.extra.get("offers_by").and_then(Value::as_array)
            && arr.len() == 2
            && let Some(col) = arr[0].as_str()
        {
            s.sort_by = col.to_owned();
            s.sort_desc = arr[1].as_bool().unwrap_or(false);
        }
        s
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
            .map(|(text, roll, ticked)| {
                let min_roll = roll.map(|r| (r * 0.8).floor());
                ModChoice { text, base_roll: roll, min_roll, ticked }
            })
            .collect();
        self.worth = None;
        self.low = None;
        self.high = None;
        self.offers.clear();
        self.note.clear();
        self.ask_label.clear();
        self.meanwhile = None;
        self.status.clear();
        self.searching = false;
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
            row.min_roll = row.base_roll.map(|r| (r * factor).floor());
        }
    }

    pub fn chosen(&self) -> Vec<(String, Option<f64>)> {
        self.rows.iter().filter(|r| r.ticked).map(|r| (r.text.clone(), r.min_roll)).collect()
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
            let _ = stash_jobs::remember(&options_path(dir), &m);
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
            return if self.searching { self.status.clone() } else { "No price".into() };
        };
        let base = if self.is_currency && self.stack > 1 {
            format!("{} \u{00d7} {} = {}", self.stack, money(Some(w / self.stack as f64), &self.rates, true), money(Some(w), &self.rates, true))
        } else {
            money(Some(w), &self.rates, true)
        };
        if let Some(m) = &self.meanwhile { format!("\u{2248} {base}  ({m})") } else { base }
    }

    /// Check mouse & foreground window: close the panel if user clicked outside (not dragging)
    /// or switched to another window (including the main app window, but NOT `panel_hwnd` itself).
    pub fn look_around(&mut self, game_hwnd: usize, panel_hwnd: usize) -> bool {
        if !self.visible {
            return false;
        }
        let (fg, _ours) = overlay::front();
        if fg != 0 && fg != game_hwnd && fg != panel_hwnd {
            self.visible = false;
            self.down = false;
            return false;
        }
        let down = overlay::pressed();
        let (cx, cy) = overlay::cursor_pos();
        let inside = self.frame.x <= cx && cx <= self.frame.right() && self.frame.y <= cy && cy <= self.frame.bottom();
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

pub type PanelCallback = std::sync::Arc<dyn Fn(String, Vec<(String, Option<f64>)>) + Send + Sync>;

/// Interactive GPUI popup window view for `PricePanelState` over the game (`WindowKind::PopUp`).
pub struct PricePanelView {
    pub state: std::sync::Arc<std::sync::Mutex<PricePanelState>>,
    pub icons: crate::look::IconBank,
    pub data_dir: std::path::PathBuf,
    pub on_search: PanelCallback,
    pub on_open: PanelCallback,
}

impl gpui::Render for PricePanelView {
    fn render(&mut self, _window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        use crate::look::{EDGE, FIELD, MUTED, PANEL, TEXT, hex, price_inline, render_button_visual};
        use crate::plate::rarity_color;
        use gpui::{FontWeight, div, prelude::*, px};

        let snap = self.state.lock().unwrap().clone();
        let mut mods_col = div().flex().flex_col().gap(px(4.0));
        for (idx, row) in snap.rows.iter().enumerate() {
            let roll_txt = row.min_roll.map_or_else(String::new, |v| format!(" (>= {v:.0})"));
            mods_col = mods_col.child(
                div()
                    .id(gpui::SharedString::from(format!("pp-mod-{idx}")))
                    .px(px(6.0))
                    .py(px(3.0))
                    .rounded(px(3.0))
                    .bg(hex(if row.ticked { FIELD } else { BOX }))
                    .border_1()
                    .border_color(hex(if row.ticked { GOLD } else { EDGE }))
                    .cursor_pointer()
                    .text_size(px(12.0))
                    .text_color(hex(if row.ticked { WORDS } else { DIM }))
                    .child(format!("{} {}{roll_txt}", if row.ticked { "[x]" } else { "[ ]" }, row.text))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.state.lock().unwrap().toggle(idx);
                        cx.notify();
                    })),
            );
        }

        let mut offers_col = div().flex().flex_col().gap(px(2.0));
        let mut hdr = div().flex().flex_row().gap(px(8.0)).pb(px(3.0)).border_b_1().border_color(hex(EDGE));
        for &(col, label, w) in &[("price", "Price", 90.0), ("ilvl", "iLvl", 46.0), ("listed", "Listed", 90.0), ("seller", "Seller", 140.0)] {
            hdr = hdr.child(
                div()
                    .id(gpui::SharedString::from(format!("pp-col-{col}")))
                    .w(px(w))
                    .cursor_pointer()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(hex(GOLD))
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let dir = this.data_dir.clone();
                        this.state.lock().unwrap().sort_by(col, Some(&dir));
                        cx.notify();
                    })),
            );
        }
        offers_col = offers_col.child(hdr);
        for offer in snap.sorted_offers().into_iter().take(12) {
            let p_str = format!("{} {}", offer.amount, offer.currency);
            offers_col = offers_col.child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .py(px(2.0))
                    .child(div().w(px(90.0)).child(price_inline(&p_str, &self.icons, 11.5, TEXT, false)))
                    .child(div().w(px(46.0)).text_size(px(11.5)).text_color(hex(MUTED)).child(offer.ilvl.to_string()))
                    .child(div().w(px(90.0)).text_size(px(11.5)).text_color(hex(MUTED)).child(offer.listed.chars().take(10).collect::<String>()))
                    .child(div().w(px(140.0)).text_size(px(11.5)).text_color(hex(TEXT)).child(offer.seller)),
            );
        }

        let note_copy = snap.note.clone();
        div()
            .size_full()
            .bg(hex(BOX))
            .border_1()
            .border_color(hex(GOLD))
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .items_center()
                    .child(div().text_size(px(14.5)).font_weight(FontWeight::SEMIBOLD).text_color(hex(rarity_color(&snap.rarity))).child(snap.title.clone()))
                    .child(render_button_visual("X", false, false, true).id("pp-close").on_click(cx.listener(|this, _, window, _| {
                        this.state.lock().unwrap().visible = false;
                        window.remove_window();
                    }))),
            )
            .child(price_inline(&snap.headline(), &self.icons, 20.0, GOLD, true))
            .when(!snap.is_currency, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(6.0))
                        .child(render_button_visual("Exact", false, (snap.roll_factor - 1.0).abs() < 0.01, true).id("pp-r100").on_click(cx.listener(|this, _, _, cx| {
                            this.state.lock().unwrap().lower(1.0);
                            cx.notify();
                        })))
                        .child(render_button_visual("-10%", false, (snap.roll_factor - 0.9).abs() < 0.01, true).id("pp-r90").on_click(cx.listener(|this, _, _, cx| {
                            this.state.lock().unwrap().lower(0.9);
                            cx.notify();
                        })))
                        .child(render_button_visual("-20%", false, (snap.roll_factor - 0.8).abs() < 0.01, true).id("pp-r80").on_click(cx.listener(|this, _, _, cx| {
                            this.state.lock().unwrap().lower(0.8);
                            cx.notify();
                        }))),
                )
                .child(mods_col)
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(6.0))
                    .when(!snap.is_currency, |el| {
                        el.child(render_button_visual("Search", true, false, true).id("pp-search").on_click(cx.listener(|this, _, _, _| {
                            let st = this.state.lock().unwrap();
                            (this.on_search)(st.item_text.clone(), st.chosen());
                        })))
                        .child(render_button_visual("Trade site", false, false, true).id("pp-web").on_click(cx.listener(|this, _, _, _| {
                            let st = this.state.lock().unwrap();
                            (this.on_open)(st.item_text.clone(), st.chosen());
                        })))
                    })
                    .when(!note_copy.is_empty(), |el| {
                        el.child(
                            render_button_visual(&format!("Copy {}", note_copy.strip_prefix("~price ").unwrap_or(&note_copy)), false, false, true)
                                .id("pp-copy")
                                .on_click(move |_, _, _| {
                                    overlay::set_clipboard_text(&note_copy);
                                }),
                        )
                    }),
            )
            .when(!snap.offers.is_empty(), |el| el.child(div().p(px(8.0)).bg(hex(PANEL)).rounded(px(4.0)).child(offers_col)))
    }
}
