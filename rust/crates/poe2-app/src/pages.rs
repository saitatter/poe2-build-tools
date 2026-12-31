//! To do, Wealth, Sales, Settings pages and modal dialogs matching `poe2/app/pages.py` and `poe2/app/dialogs.py`.
use crate::{
    look::{AppClock, BACK, BAD, EDGE, FIELD, GOLD, GOOD, LocalRates, MUTED, PANEL, Rates, TEXT, hex, options_path, pob_install_dir},
    overlay,
    session::Session,
    stash_state::{StashState, now_secs},
};
use gpui::{AnyElement, Bounds, FontWeight, PathBuilder, Pixels, Point, canvas, div, prelude::*, px};
use poe2::{
    config,
    stash_jobs::{self, Options},
    stash_tab::{self, money},
    store,
    trade::sales::Ledger,
};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const TODO_BUTTONS: &[(&str, &str)] = &[
    ("Refresh", "Reloads the to do list from your stash tabs and sales ledger."),
    ("Sold", "Records the item as sold for the suggested price."),
    ("Not sold", "Dismisses this item without recording a sale."),
    ("Copy price", "Copies the ~price note for pasting in the game."),
    ("Done listed", "Marks the item as listed at the suggested price."),
    ("Show in tab", "Opens the stash tab containing this item."),
];

pub const SALES_BUTTONS: &[(&str, &str)] = &[
    ("Log in", "Opens pathofexile.com to sign in for reading your trade site sales history."),
    ("Read sales now", "Checks the trade site sales history once (subject to the 8 per 3 hours limit)."),
    ("Log out", "Signs out of pathofexile.com while keeping all recorded sales."),
    ("Refresh", "Reloads the sales ledger and learned modifier rules."),
];

pub const SETTINGS_BUTTONS: &[(&str, &str)] = &[
    ("Save", "Saves the settings to config.json and app options."),
    ("Undo", "Reverts unsaved changes back to the saved settings."),
    ("Copy MCP command", "Copies the Claude Code command to register the poe2-cli MCP server."),
    ("Import character now", "Fetches your live character into Path of Building."),
];

/// Claude Code MCP registration command pointing to the Rust `poe2-cli mcp` binary.
pub fn assistant_command(home: &Path) -> String {
    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(if cfg!(windows) { "poe2-cli.exe" } else { "poe2-cli" })))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| home.join("rust").join("target").join("release").join("poe2-cli.exe"));
    format!("claude mcp add --scope user pob -- \"{}\" mcp", exe.display())
}

#[derive(Debug, Clone)]
pub struct TodoItem {
    pub section: String,
    pub title: String,
    pub text: String,
    pub tab: String,
    pub detail: String,
    pub price_ex: Option<f64>,
    pub can_sold: bool,
    pub can_done: bool,
    pub can_note: bool,
}

#[derive(Default)]
pub struct ToDoState {
    pub lines: Vec<TodoItem>,
    pub status: String,
}

impl ToDoState {
    pub fn refresh(&mut self, stash: &StashState) {
        self.lines.clear();
        let left_path = stash_tab::left_file(&stash.base_scan);
        let left = store::load(&left_path).unwrap_or_else(|_| json!({}));
        for entry in left["items"].as_array().into_iter().flatten() {
            let title = entry["title"].as_str().unwrap_or("Item").to_owned();
            let text = entry["text"].as_str().unwrap_or("").to_owned();
            let tab = entry["tab"].as_str().unwrap_or("").to_owned();
            let asked = entry["asked"].as_f64();
            let detail = asked.map_or_else(|| format!("Left {tab}"), |a| format!("Asked {} in {tab}", money(Some(a), &stash.rates, false)));
            self.lines.push(TodoItem { section: "Probably sold".into(), title, text, tab, detail, price_ex: asked, can_sold: true, can_done: false, can_note: false });
        }
        for d in &stash.items {
            let verdict = d.item.verdict.as_deref().unwrap_or("");
            let listed = stash_tab::listed_price(&d.item);
            let worth = d.item.worth;
            if verdict == "SELL" && listed.is_none() && d.item.mark.is_none() {
                self.lines.push(TodoItem {
                    section: "Worth listing".into(),
                    title: d.item.title.clone(),
                    text: d.item.text.clone(),
                    tab: d.tab.clone(),
                    detail: format!("~{} in {}", money(worth, &stash.rates, false), d.tab),
                    price_ex: worth,
                    can_sold: false,
                    can_done: true,
                    can_note: worth.is_some(),
                });
            } else if let (Some(l), Some(w)) = (listed, worth) {
                if l > w * 1.4 && w >= 2.0 {
                    self.lines.push(TodoItem {
                        section: "Overpriced".into(),
                        title: d.item.title.clone(),
                        text: d.item.text.clone(),
                        tab: d.tab.clone(),
                        detail: format!("Listed {} vs ~{} in {}", money(Some(l), &stash.rates, false), money(Some(w), &stash.rates, false), d.tab),
                        price_ex: Some(w),
                        can_sold: false,
                        can_done: true,
                        can_note: true,
                    });
                } else if l < w * 0.7 && w >= 5.0 {
                    self.lines.push(TodoItem {
                        section: "Underpriced".into(),
                        title: d.item.title.clone(),
                        text: d.item.text.clone(),
                        tab: d.tab.clone(),
                        detail: format!("Listed {} vs ~{} in {}", money(Some(l), &stash.rates, false), money(Some(w), &stash.rates, false), d.tab),
                        price_ex: Some(w),
                        can_sold: false,
                        can_done: true,
                        can_note: true,
                    });
                }
            }
        }
    }

    pub fn confirm_sold(&mut self, stash: &mut StashState, idx: usize, got_ex: Option<f64>) -> bool {
        let Some(row) = self.lines.get(idx).cloned() else { return false };
        let pob_dir = pob_install_dir(&stash.settings.home);
        let Ok(mut ledger) = Ledger::new(&stash.data_dir, &stash.settings.league, &pob_dir, Arc::new(AppClock)) else {
            return false;
        };
        let mut local_rates = LocalRates(stash.rates.clone());
        let price_str = got_ex.or(row.price_ex).map(|p| format!("{p} ex"));
        let _ = ledger.mark(&mut local_rates, &row.text, "sold", price_str.as_deref(), row.price_ex);
        self.remove_from_left(&stash.base_scan, &row.text);
        self.lines.remove(idx);
        self.status = format!("Marked {} as sold.", row.title);
        true
    }

    pub fn dismiss_left(&mut self, stash: &StashState, idx: usize) {
        if let Some(row) = self.lines.get(idx).cloned() {
            self.remove_from_left(&stash.base_scan, &row.text);
            self.lines.remove(idx);
            self.status = format!("Dismissed {}.", row.title);
        }
    }

    pub fn mark_done_listed(&mut self, stash: &mut StashState, idx: usize) -> bool {
        let Some(row) = self.lines.get(idx).cloned() else { return false };
        let pob_dir = pob_install_dir(&stash.settings.home);
        let Ok(mut ledger) = Ledger::new(&stash.data_dir, &stash.settings.league, &pob_dir, Arc::new(AppClock)) else {
            return false;
        };
        let mut local_rates = LocalRates(stash.rates.clone());
        let price_str = row.price_ex.map(|p| format!("{p} ex"));
        let _ = ledger.mark(&mut local_rates, &row.text, "listed", price_str.as_deref(), row.price_ex);
        self.lines.remove(idx);
        stash.read_items();
        self.status = format!("Marked {} as listed.", row.title);
        true
    }

    pub fn copy_note(&mut self, stash: &StashState, idx: usize) -> Option<String> {
        let row = self.lines.get(idx)?;
        let note = stash_jobs::price_note(row.price_ex?, &stash.rates);
        overlay::set_clipboard_text(&note);
        self.status = format!("Copied {note}");
        Some(note)
    }

    fn remove_from_left(&self, base_scan: &Path, text: &str) {
        let path = stash_tab::left_file(base_scan);
        let mut doc = store::load(&path).unwrap_or_else(|_| json!({"items": []}));
        if let Some(arr) = doc["items"].as_array_mut() {
            arr.retain(|e| e["text"].as_str() != Some(text));
            let _ = store::save(&path, &doc);
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct WealthState {
    pub listed_series: Vec<(f64, f64)>,
    pub sold_series: Vec<(f64, f64)>,
    pub current_listed: f64,
    pub total_sold: f64,
    pub rates: Rates,
}

impl WealthState {
    pub fn refresh(&mut self, stash: &StashState) {
        self.rates = stash.rates.clone();
        self.listed_series.clear();
        self.sold_series.clear();
        let pob_dir = pob_install_dir(&stash.settings.home);
        let rows = Ledger::new(&stash.data_dir, &stash.settings.league, &pob_dir, Arc::new(AppClock)).map(|l| l.rows).unwrap_or_default();
        if let Ok((listed, sold)) = stash_jobs::wealth(&stash.wealth_file, &rows) {
            self.listed_series = listed;
            self.sold_series = sold;
        }
        self.current_listed = self.listed_series.last().map_or(0.0, |p| p.1);
        self.total_sold = self.sold_series.last().map_or(0.0, |p| p.1);
    }

    /// Render the Wealth chart using GPUI's GPU-accelerated `canvas` + `PathBuilder`,
    /// complete with horizontal gridlines, Y-axis values (in ex/div), X-axis dates, and legend.
    pub fn render_chart(&self) -> AnyElement {
        let listed = self.listed_series.clone();
        let sold = self.sold_series.clone();
        let all_t = listed.iter().chain(&sold).map(|p| p.0);
        let all_v = listed.iter().chain(&sold).map(|p| p.1);
        let t_min = all_t.clone().fold(f64::INFINITY, f64::min);
        let t_max = all_t.fold(f64::NEG_INFINITY, f64::max);
        let v_max = all_v.fold(1.0_f64, f64::max);

        let fmt_date = |ts: f64| -> String {
            if !ts.is_finite() || ts <= 0.0 {
                return String::new();
            }
            chrono::DateTime::<chrono::Utc>::from_timestamp(ts as i64, 0).map(|dt| dt.format("%Y-%m-%d").to_string()).unwrap_or_default()
        };
        let y_top = money(Some(v_max), &self.rates, true);
        let y_mid = money(Some(v_max * 0.5), &self.rates, true);
        let x_start = fmt_date(t_min);
        let x_end = fmt_date(t_max);

        div()
            .w_full()
            .bg(hex(PANEL))
            .border_1()
            .border_color(hex(EDGE))
            .rounded(px(6.0))
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(14.0))
                            .child(div().text_size(px(11.5)).text_color(hex(GOLD)).child("Listed value"))
                            .child(div().text_size(px(11.5)).text_color(hex(GOOD)).child("Cumulative sales")),
                    )
                    .child(div().text_size(px(11.5)).text_color(hex(MUTED)).child(format!("Max: {y_top}"))),
            )
            .child(
                div()
                    .w_full()
                    .h(px(280.0))
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(
                        div()
                            .w(px(64.0))
                            .h_full()
                            .flex()
                            .flex_col()
                            .justify_between()
                            .items_end()
                            .child(div().text_size(px(11.0)).text_color(hex(MUTED)).child(y_top))
                            .child(div().text_size(px(11.0)).text_color(hex(MUTED)).child(y_mid))
                            .child(div().text_size(px(11.0)).text_color(hex(MUTED)).child("0")),
                    )
                    .child(
                        div().flex_1().h_full().bg(hex(BACK)).border_1().border_color(hex(EDGE)).rounded(px(4.0)).child(
                            canvas(
                                move |bounds, _, _| bounds,
                                move |bounds: Bounds<Pixels>, _, window, _| {
                                    let w = f32::from(bounds.size.width).max(1.0);
                                    let h = f32::from(bounds.size.height).max(1.0);
                                    let x0 = f32::from(bounds.origin.x);
                                    let y0 = f32::from(bounds.origin.y);
                                    let t_span = (t_max - t_min).max(1.0);
                                    for frac in [0.25_f32, 0.5, 0.75] {
                                        let gy = y0 + 12.0 + frac * (h - 24.0);
                                        let mut pb = PathBuilder::stroke(px(1.0));
                                        pb.move_to(Point::new(px(x0 + 8.0), px(gy)));
                                        pb.line_to(Point::new(px(x0 + w - 8.0), px(gy)));
                                        if let Ok(path) = pb.build() {
                                            window.paint_path(path, hex(EDGE));
                                        }
                                    }
                                    let map_pt = |(t, v): (f64, f64)| -> Point<Pixels> {
                                        let fx = if t_max > t_min { ((t - t_min) / t_span) as f32 } else { 0.5 };
                                        let fy = (v / v_max).clamp(0.0, 1.0) as f32;
                                        Point::new(px(x0 + 12.0 + fx * (w - 24.0)), px(y0 + h - 12.0 - fy * (h - 24.0)))
                                    };
                                    for (series, color) in [(&listed, hex(GOLD)), (&sold, hex(GOOD))] {
                                        if series.len() >= 2 {
                                            let mut pb = PathBuilder::stroke(px(2.0));
                                            pb.move_to(map_pt(series[0]));
                                            for &p in &series[1..] {
                                                pb.line_to(map_pt(p));
                                            }
                                            if let Ok(path) = pb.build() {
                                                window.paint_path(path, color);
                                            }
                                        } else if let Some(&only) = series.first() {
                                            let pt = map_pt(only);
                                            let mut pb = PathBuilder::stroke(px(3.0));
                                            pb.move_to(Point::new(pt.x - px(4.0), pt.y));
                                            pb.line_to(Point::new(pt.x + px(4.0), pt.y));
                                            if let Ok(path) = pb.build() {
                                                window.paint_path(path, color);
                                            }
                                        }
                                    }
                                },
                            )
                            .size_full(),
                        ),
                    ),
            )
            .child(
                div()
                    .pl(px(72.0))
                    .flex()
                    .flex_row()
                    .justify_between()
                    .child(div().text_size(px(11.0)).text_color(hex(MUTED)).child(x_start))
                    .child(div().text_size(px(11.0)).text_color(hex(MUTED)).child(x_end)),
            )
            .into_any_element()
    }
}

pub struct SalesState {
    pub session: Session,
    pub report_text: String,
    pub sold_rows: Vec<(String, String, String)>,
}

impl SalesState {
    pub fn open(data_dir: &Path) -> Self {
        SalesState { session: Session::open(data_dir.join("sales_history"), data_dir.join("sales_history_last")), report_text: String::new(), sold_rows: vec![] }
    }

    pub fn refresh(&mut self, stash: &StashState) {
        self.sold_rows.clear();
        let pob_dir = pob_install_dir(&stash.settings.home);
        if let Ok(ledger) = Ledger::new(&stash.data_dir, &stash.settings.league, &pob_dir, Arc::new(AppClock)) {
            self.report_text = ledger.report();
            for row in ledger.rows.iter().rev().take(60) {
                let amt = row.got.or(row.asked).map_or_else(|| "-".into(), |v| money(Some(v), &stash.rates, false));
                self.sold_rows.push((row.title.clone(), row.state.clone(), amt));
            }
        } else {
            self.report_text = "No sales recorded yet.".into();
        }
    }
}

#[derive(Debug, Clone)]
pub struct SettingsForm {
    pub config_path: PathBuf,
    pub data_dir: PathBuf,
    pub league: String,
    pub character: String,
    pub account: String,
    pub build: String,
    pub skills: String,
    pub budgets: String,
    pub ehp_weight: String,
    pub min_sell: String,
    pub max_cost: String,
    pub price_key: String,
    pub craft: bool,
    pub reuse_history: bool,
    pub price_after_collecting: bool,
    pub auto_import: bool,
    pub check_version: bool,
    pub said: String,
    pub error: bool,
}

impl SettingsForm {
    pub fn load(config_path: PathBuf, data_dir: PathBuf) -> Self {
        let raw = config::read(&config_path).unwrap_or_default();
        let opts = stash_jobs::options(&options_path(&data_dir));
        let str_of = |k: &str, d: &str| raw.get(k).and_then(Value::as_str).unwrap_or(d).to_owned();
        let skills = raw.get("skills").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")).unwrap_or_default();
        let budgets = raw
            .get("budgets")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_f64).map(|v| format!("{v}")).collect::<Vec<_>>().join(", "))
            .unwrap_or_else(|| "20, 100, 500".into());
        let ehp = raw.get("ehp_weight").and_then(Value::as_f64).map_or_else(|| "0.5".into(), |v| format!("{v}"));
        SettingsForm {
            config_path,
            data_dir,
            league: str_of("league", "Standard"),
            character: str_of("character", ""),
            account: str_of("account", ""),
            build: str_of("build", ""),
            skills,
            budgets,
            ehp_weight: ehp,
            min_sell: format!("{}", opts.min_sell),
            max_cost: format!("{}", opts.max_cost),
            price_key: opts.price_key,
            craft: opts.craft,
            reuse_history: opts.reuse_history,
            price_after_collecting: opts.price_after_collecting,
            auto_import: opts.auto_import,
            check_version: opts.check_version,
            said: String::new(),
            error: false,
        }
    }

    pub fn save(&mut self) -> Result<Options, String> {
        let ehp: f64 = self.ehp_weight.trim().parse().map_err(|_| "ehp_weight must be a number".to_owned())?;
        let min_sell: f64 = self.min_sell.trim().parse().map_err(|_| "min_sell must be a number".to_owned())?;
        let max_cost: f64 = self.max_cost.trim().parse().map_err(|_| "max_cost must be a number".to_owned())?;
        let budgets: Vec<f64> = self
            .budgets
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.parse::<f64>().map_err(|_| format!("invalid budget: {s}")))
            .collect::<Result<Vec<_>, _>>()?;
        let skills: Vec<String> = self.skills.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect();

        let mut existing = config::read(&self.config_path).unwrap_or_default();
        existing.insert("league".into(), json!(self.league.trim()));
        existing.insert("character".into(), json!(self.character.trim()));
        existing.insert("account".into(), json!(self.account.trim()));
        existing.insert("build".into(), json!(self.build.trim()));
        existing.insert("skills".into(), json!(skills));
        existing.insert("budgets".into(), json!(budgets));
        existing.insert("ehp_weight".into(), json!(ehp));
        config::write(&self.config_path, &existing).map_err(|e| e.to_string())?;

        let opts_file = options_path(&self.data_dir);
        let mut opts = stash_jobs::options(&opts_file);
        opts.min_sell = min_sell;
        opts.max_cost = max_cost;
        opts.price_key = if self.price_key.trim().is_empty() { "Alt+E".into() } else { self.price_key.trim().to_owned() };
        opts.craft = self.craft;
        opts.reuse_history = self.reuse_history;
        opts.price_after_collecting = self.price_after_collecting;
        opts.auto_import = self.auto_import;
        opts.check_version = self.check_version;
        let patch = Map::from_iter([
            ("min_sell".into(), json!(opts.min_sell)),
            ("max_cost".into(), json!(opts.max_cost)),
            ("price_key".into(), json!(opts.price_key)),
            ("craft".into(), json!(opts.craft)),
            ("reuse_history".into(), json!(opts.reuse_history)),
            ("price_after_collecting".into(), json!(opts.price_after_collecting)),
            ("auto_import".into(), json!(opts.auto_import)),
            ("check_version".into(), json!(opts.check_version)),
        ]);
        stash_jobs::remember(&opts_file, &patch).map_err(|e| e.to_string())?;

        self.said = "Saved.".into();
        self.error = false;
        Ok(opts)
    }

    pub fn undo(&mut self) {
        *self = Self::load(self.config_path.clone(), self.data_dir.clone());
        self.said = "Reverted.".into();
    }
}

/// Modal dialog state inside the GPUI window (`poe2/app/dialogs.py`).
#[derive(Debug, Clone)]
pub enum ActiveDialog {
    Price { title: String, action: String, item_idx: usize, leaves: bool, amount: String, currency: String },
    Input { title: String, prompt: String, value: String, kind: String },
    Text { title: String, body: String },
    Mods { title: String, item_text: String, choices: Vec<(String, Option<f64>, bool)> },
}

pub fn render_dialog_backdrop(title: &str, body: AnyElement, footer: AnyElement) -> AnyElement {
    div()
        .absolute()
        .inset_0()
        .bg(crate::look::hex_alpha(0x000000, 175))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .w(px(460.0))
                .bg(hex(PANEL))
                .border_1()
                .border_color(hex(GOLD))
                .rounded(px(6.0))
                .p(px(16.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(div().text_size(px(15.0)).font_weight(FontWeight::SEMIBOLD).text_color(hex(GOLD)).child(title.to_owned()))
                .child(div().bg(hex(BACK)).border_1().border_color(hex(EDGE)).rounded(px(4.0)).p(px(10.0)).child(body))
                .child(div().flex().flex_row().justify_end().gap(px(8.0)).child(footer)),
        )
        .into_any_element()
}

pub fn format_settings_status(said: &str, is_err: bool) -> AnyElement {
    div()
        .text_size(px(12.5))
        .text_color(hex(if is_err {
            BAD
        } else if said == "Saved." {
            GOOD
        } else {
            MUTED
        }))
        .child(said.to_owned())
        .into_any_element()
}

pub fn text_box(value: &str, active: bool, placeholder: &str) -> AnyElement {
    let shown = if value.is_empty() { placeholder } else { value };
    let color = if value.is_empty() { MUTED } else { TEXT };
    div()
        .px(px(8.0))
        .py(px(5.0))
        .rounded(px(4.0))
        .bg(hex(FIELD))
        .border_1()
        .border_color(hex(if active { GOLD } else { EDGE }))
        .text_size(px(12.5))
        .text_color(hex(color))
        .child(if active { format!("{shown}|") } else { shown.to_owned() })
        .into_any_element()
}

pub fn _touch_now() -> f64 {
    now_secs()
}
