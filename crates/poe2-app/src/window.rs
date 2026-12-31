// SPDX-License-Identifier: AGPL-3.0-only
//! Main GPUI desktop window bringing all 7 pages, collapsible sidebar, banners, keyboard shortcuts,
//! status bar, interactive canvases, context menus, modal dialogs, embedded WebView2 sales login,
//! and live `PricePanel` popup overlay together.
pub use crate::stash_state::StashContextMenu;
use crate::{
    card::Rect,
    expedition::{EXPEDITION_BUTTONS, ExpeditionState},
    look::{
        AppClock, BACK, EDGE, FIELD, GOLD, GOOD, INK, MUTED, NAV_ACTIVE, NAV_ACTIVE_TEXT, NAV_HOVER, NAV_TEXT, PANEL, SIDE, TEXT, glyph, hex, hex_alpha, options_path,
        pob_install_dir, render_button_visual, render_icon_button, section_head, tooltip_view,
    },
    overlay,
    pages::{
        ActiveDialog, SALES_BUTTONS, SETTINGS_BUTTONS, SalesState, SettingsForm, TODO_BUTTONS, ToDoState, WealthState, assistant_command, format_settings_status,
        render_dialog_backdrop, text_box,
    },
    plate::PlateAssets,
    price_panel::{self, PricePanelView},
    stash_state::{STASH_BUTTONS, StashState, now_secs},
    waystones::{self, WAYSTONE_BUTTONS, WaystonesState},
    webview::{self, WebEvent},
};
use gpui::{
    AnyElement, Context, FocusHandle, FontWeight, KeyDownEvent, KeyUpEvent, MouseButton, MouseMoveEvent, Render, Window, WindowBounds, WindowHandle, WindowKind,
    WindowOptions, div, img, prelude::*, px,
};
use poe2::{
    config::Settings,
    expedition as exp_core, pob_engine, public_tabs, sold,
    stash_jobs::{self, ALL},
};
use serde_json::{Map, json};
use std::path::PathBuf;
use std::sync::{
    Arc,
    mpsc::{self, Receiver, Sender},
};
use std::time::Duration;

pub const WIDE: f32 = 186.0;
pub const NARROW: f32 = 54.0;
const CANVAS_W: f32 = 900.0;
const CANVAS_H: f32 = 640.0;

pub const PAGES: &[(&str, &str, Option<&str>, &str)] = &[
    ("stash", "Stash", Some("page_stash"), "View, collect, import, and price your stash tabs (Ctrl+1)."),
    ("todo", "To do", None, "Items probably sold, worth listing, overpriced, or underpriced (Ctrl+2)."),
    ("expedition", "Expedition", Some("page_expedition"), "Plan Expedition explosives around walls and show them over the game (Ctrl+3)."),
    ("wealth", "Wealth", None, "Track your listed stash value and cumulative sales over time (Ctrl+4)."),
    ("sales", "Sales", None, "Recorded sales, learned pricing rules, and trade site history login (Ctrl+5)."),
    ("waystones", "Waystones", Some("page_waystones"), "Build stash regexes and trade searches for waystones (Ctrl+6)."),
    ("settings", "Settings", None, "Edit config.json, pricing options, price-check key, and MCP setup (Ctrl+7)."),
];

/// Every button across all pages with its tooltip/status-bar explanation (tested in `tests/app.rs`).
pub fn all_button_explanations() -> Vec<(&'static str, &'static str)> {
    let mut out = vec![("Collapse sidebar", "Folds or expands the left navigation sidebar.")];
    for (_, title, _, help) in PAGES {
        out.push((title, help));
    }
    out.extend_from_slice(STASH_BUTTONS);
    out.extend_from_slice(TODO_BUTTONS);
    out.extend_from_slice(EXPEDITION_BUTTONS);
    out.extend_from_slice(SALES_BUTTONS);
    out.extend_from_slice(WAYSTONE_BUTTONS);
    out.extend_from_slice(SETTINGS_BUTTONS);
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextFieldFocus {
    None,
    StashSearch,
    WaystoneFilter,
    WaystoneAlso,
    WaystoneProfile,
    WaystoneTotal(&'static str),
    WaystoneTierLow,
    WaystoneTierHigh,
    WaystoneRevLow,
    WaystoneRevHigh,
    WaystoneModRoll(String),
    ExpCount,
    ExpMost,
    DialogAmount,
    DialogInput,
    Setting(&'static str),
}

enum PanelAction {
    Search(String, Vec<(String, Option<f64>)>),
    Open(String, Vec<(String, Option<f64>)>),
}

pub struct AppWindow {
    pub home: PathBuf,
    pub page: String,
    pub narrow: bool,
    pub focus_handle: FocusHandle,
    pub focused_field: TextFieldFocus,
    pub status_hint: String,
    pub pob_installed: bool,
    pub plate_assets: PlateAssets,
    pub version_banner: Option<(String, String)>,
    pub stash: StashState,
    pub todo: ToDoState,
    pub expedition: ExpeditionState,
    pub wealth: WealthState,
    pub sales: SalesState,
    pub waystones: WaystonesState,
    pub settings_form: SettingsForm,
    pub dialog: Option<ActiveDialog>,
    pub context_menu: Option<StashContextMenu>,
    pub ipc_rx: Option<Receiver<String>>,
    pub web_tx: Sender<WebEvent>,
    pub web_rx: Receiver<WebEvent>,
    pub import_rx: Option<Receiver<Result<String, String>>>,
    pub models_rx: Option<Receiver<Result<String, String>>>,
    panel_window: Option<WindowHandle<PricePanelView>>,
    panel_action_tx: Sender<PanelAction>,
    panel_action_rx: Receiver<PanelAction>,
    pub(crate) map_view: crate::expedition::MapView,
    pub(crate) num_edit_buf: String,
    pub(crate) stash_view: crate::stash_state::StashView,
    pub(crate) viewport_w: f32,
    pub(crate) viewport_h: f32,
}

impl AppWindow {
    pub fn new(settings: Settings, initial_page: String, ipc_rx: Option<Receiver<String>>, cx: &mut Context<Self>) -> Self {
        let home = settings.home.clone();
        let data_dir = home.join("data");
        let opts = stash_jobs::options(&options_path(&data_dir));
        let narrow = opts.extra.get("narrow").and_then(|v| v.as_bool()).unwrap_or(false);
        let pob_dir = pob_install_dir(&home);
        let pob_installed = pob_engine::installed(&pob_dir);
        let plate_assets = PlateAssets::load_with_home(&pob_dir, &home);
        let stash = StashState::open_with_overlay(settings.clone());
        let mut todo = ToDoState::default();
        todo.refresh(&stash);
        let mut wealth = WealthState::default();
        wealth.refresh(&stash);
        let mut sales = SalesState::open(&data_dir);
        sales.refresh(&stash);
        let waystones = WaystonesState::load(waystones::profile_path(&data_dir));
        let exp_vals = exp_core::parse_values("").unwrap_or_default();
        let mut expedition = ExpeditionState::new(data_dir.join("expedition"), 15, None, 195.0, 95.0, exp_vals, false);
        expedition.viewport = (f64::from(CANVAS_W), f64::from(CANVAS_H));
        let settings_form = SettingsForm::load(home.join("config.json"), data_dir.clone());
        let focus_handle = cx.focus_handle();
        let (web_tx, web_rx) = mpsc::channel();
        let (panel_action_tx, panel_action_rx) = mpsc::channel();

        // Background 40ms tick: drains stash/expedition/IPC/WebView2/character-import channels & manages live PricePanel popup.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(40)).await;
                let keep_going = this.update(cx, |win, cx| {
                    let mut dirty = win.stash.tick();
                    dirty |= win.expedition.poll();
                    dirty |= win.poll_price_panel(cx);
                    dirty |= win.poll_web_events();
                    dirty |= win.poll_character_import();
                    dirty |= win.poll_models_install();

                    let mut ipc_msgs = vec![];
                    if let Some(rx) = &win.ipc_rx {
                        while let Ok(msg) = rx.try_recv() {
                            ipc_msgs.push(msg);
                        }
                    }
                    for msg in ipc_msgs {
                        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&msg) {
                            if let Some(p) = v["page"].as_str() {
                                win.go(p);
                                dirty = true;
                            }
                            if let Some(t) = v["tab"].as_str() {
                                win.stash.open_tab(t);
                                dirty = true;
                            }
                        }
                    }
                    if dirty {
                        cx.notify();
                    }
                });
                if keep_going.is_err() {
                    break;
                }
            }
        })
        .detach();

        if opts.check_version {
            let (vtx, vrx) = mpsc::channel::<Option<(String, String)>>();
            let version_file = data_dir.join("version");
            let _ = std::thread::Builder::new().name("version-check".into()).spawn(move || {
                let res = poe2::version::newer(&version_file, poe2::version::current(), poe2::version::ask_github, now_secs());
                let _ = vtx.send(res.map(|n| (n.version, n.page)));
            });
            cx.spawn(async move |this, cx| {
                for _ in 0..100 {
                    cx.background_executor().timer(Duration::from_millis(100)).await;
                    if let Ok(found) = vrx.try_recv() {
                        if let Some(banner) = found {
                            let _ = this.update(cx, |win, cx| {
                                win.version_banner = Some(banner);
                                cx.notify();
                            });
                        }
                        break;
                    }
                }
            })
            .detach();
        }

        AppWindow {
            home,
            page: initial_page,
            narrow,
            focus_handle,
            focused_field: TextFieldFocus::None,
            status_hint: String::new(),
            pob_installed,
            plate_assets,
            version_banner: None,
            stash,
            todo,
            expedition,
            wealth,
            sales,
            waystones,
            settings_form,
            dialog: None,
            context_menu: None,
            ipc_rx,
            web_tx,
            web_rx,
            import_rx: None,
            models_rx: None,
            panel_window: None,
            panel_action_tx,
            panel_action_rx,
            map_view: Default::default(),
            num_edit_buf: String::new(),
            viewport_w: 1560.0,
            viewport_h: 960.0,
            stash_view: Default::default(),
        }
    }

    pub fn shutdown(&mut self) {
        self.stash.close();
        self.expedition.end_over();
    }

    fn poll_price_panel(&mut self, cx: &mut Context<Self>) -> bool {
        let mut dirty = false;
        while let Ok(act) = self.panel_action_rx.try_recv() {
            dirty = true;
            match act {
                PanelAction::Search(text, chosen) => {
                    self.stash.panel.lock().unwrap().set_searching("Searching the trade site...");
                    self.stash.price_one(text, Some(chosen), true, true);
                }
                PanelAction::Open(text, chosen) => {
                    self.stash.open_trade_page(&text, Some(&chosen));
                }
            }
        }

        if self.stash.panel_open_requested {
            self.stash.panel_open_requested = false;
            dirty = true;
            let open_already = self.panel_window.as_ref().is_some_and(|h| h.update(cx, |_, _, cx| cx.notify()).is_ok());
            if !open_already {
                let (cx_pos, cy_pos) = overlay::cursor_pos();
                let bounds = {
                    let mut p = self.stash.panel.lock().unwrap();
                    let b = price_panel::initial_bounds(&p, cx_pos, cy_pos);
                    p.frame = Rect::new(
                        f32::from(b.origin.x).round() as i32,
                        f32::from(b.origin.y).round() as i32,
                        f32::from(b.size.width).round() as i32,
                        f32::from(b.size.height).round() as i32,
                    );
                    b
                };
                let state = self.stash.panel.clone();
                let icons = self.stash.icons.clone();
                let plate_assets = self.plate_assets.clone();
                let league = self.stash.settings.league.clone();
                let data_dir = self.stash.data_dir.clone();
                let tx_s = self.panel_action_tx.clone();
                let tx_o = self.panel_action_tx.clone();
                let opts = WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: None,
                    focus: false,
                    show: true,
                    kind: WindowKind::PopUp,
                    ..WindowOptions::default()
                };
                let task = cx.open_window(opts, move |_, cx| {
                    cx.new(|_| {
                        PricePanelView::new(
                            state,
                            icons,
                            plate_assets,
                            league,
                            data_dir,
                            Arc::new(move |t, c| {
                                let _ = tx_s.send(PanelAction::Search(t, c));
                            }),
                            Arc::new(move |t, c| {
                                let _ = tx_o.send(PanelAction::Open(t, c));
                            }),
                        )
                    })
                });
                cx.spawn(async move |this, cx| {
                    if let Ok(handle) = task.await {
                        let _ = this.update(cx, |win, _| {
                            win.panel_window = Some(handle);
                        });
                    }
                })
                .detach();
            }
        }

        if let Some(handle) = self.panel_window {
            let still_vis = self.stash.panel.lock().unwrap().look_around(self.stash.panel_game_hwnd, 0);
            if !still_vis {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
                self.panel_window = None;
                dirty = true;
            }
        }
        dirty
    }

    fn poll_web_events(&mut self) -> bool {
        let mut dirty = false;
        while let Ok(ev) = self.web_rx.try_recv() {
            dirty = true;
            match ev {
                WebEvent::Note(msg) => {
                    self.sales.session.words = msg;
                }
                WebEvent::LoginClosed => {
                    self.sales.session.window_open = false;
                    self.start_sales_fetch();
                }
                WebEvent::History(ans) => {
                    self.sales.session.busy = false;
                    let now = now_secs();
                    if let Some(found) = self.sales.session.take(&ans, now) {
                        let pob_dir = pob_install_dir(&self.home);
                        let known = public_tabs::bases(&pob_dir);
                        match sold::record(
                            &self.stash.data_dir,
                            &self.stash.settings.league,
                            &pob_dir,
                            &self.stash.base_scan,
                            &self.stash.rates,
                            &found,
                            &known,
                            Arc::new(AppClock),
                        ) {
                            Ok(rec) => {
                                self.sales.session.words = if rec.new.is_empty() { "no new sales".into() } else { format!("{} new sale(s) recorded", rec.new.len()) };
                                self.sales.refresh(&self.stash);
                            }
                            Err(err) => {
                                self.sales.session.words = format!("recording sales failed: {err}");
                            }
                        }
                    }
                }
            }
        }
        if self.sales.session.is_due(now_secs()) {
            self.start_sales_fetch();
            dirty = true;
        }
        dirty
    }

    fn poll_character_import(&mut self) -> bool {
        let Some(rx) = &self.import_rx else { return false };
        let Ok(res) = rx.try_recv() else { return false };
        self.import_rx = None;
        let body = match res {
            Ok(txt) => txt,
            Err(err) => format!("Import failed: {err}"),
        };
        self.dialog = Some(ActiveDialog::Text { title: "Import character".into(), body });
        true
    }

    fn poll_models_install(&mut self) -> bool {
        let Some(rx) = &self.models_rx else { return false };
        let Ok(res) = rx.try_recv() else { return false };
        self.models_rx = None;
        match res {
            Ok(msg) => {
                self.settings_form.said = msg;
                self.settings_form.error = false;
            }
            Err(err) => {
                self.settings_form.said = format!("no price models: {err}");
                self.settings_form.error = true;
            }
        }
        self.settings_form.models_status = SettingsForm::describe_models(&self.home.join("data"), &self.settings_form.league);
        true
    }

    fn start_models_install(&mut self) {
        if self.models_rx.is_some() {
            return;
        }
        self.settings_form.said = "Training Rust GBDT price models from your saved prices and sales...".into();
        self.settings_form.error = false;
        let (tx, rx) = mpsc::channel();
        let data_dir = self.home.join("data");
        let league = self.settings_form.league.clone();
        let _ = std::thread::Builder::new().name("train-price-models".into()).spawn(move || {
            let res = poe2::estimates::train(&data_dir, &league)
                .map(|s| format!("Trained Rust GBDT on {} items ({} class models, order {:.2}, half within x{:.1}).", s.examples, s.classes, s.order, s.half_within));
            let _ = tx.send(res);
        });
        self.models_rx = Some(rx);
    }

    fn start_sales_login(&mut self) {
        if self.sales.session.window_open {
            return;
        }
        self.sales.session.window_open = true;
        self.sales.session.words = "Log in to pathofexile.com in the popup window...".into();
        webview::open_login(self.home.join("data").join("site_session"), self.web_tx.clone());
    }

    fn start_sales_fetch(&mut self) {
        let now = now_secs();
        if self.sales.session.busy {
            return;
        }
        let w = self.sales.session.wait(now);
        if w > 0.0 {
            self.sales.session.words = format!("the site allows the next reading in {}", stash_jobs::clock(w));
            return;
        }
        self.sales.session.busy = true;
        self.sales.session.note_asked(now);
        self.sales.session.words = "reading your sales...".into();
        webview::fetch_history(self.home.join("data").join("site_session"), self.stash.settings.league.clone(), self.web_tx.clone());
    }

    fn start_character_import(&mut self) {
        if self.import_rx.is_some() {
            return;
        }
        let pob_dir = pob_install_dir(&self.home);
        if !pob_engine::installed(&pob_dir) {
            self.settings_form.said = "Path of Building 2 is not installed.".into();
            self.settings_form.error = true;
            return;
        }
        self.settings_form.said = "Importing character...".into();
        self.settings_form.error = false;
        let (tx, rx) = mpsc::channel();
        let settings = self.stash.settings.clone();
        let build = self.settings_form.build.clone();
        let character = self.settings_form.character.clone();
        let _ = std::thread::Builder::new().name("import-character".into()).spawn(move || {
            let res = (|| -> Result<String, String> {
                let lua_dir = settings.home.join("lua");
                let cache_dir = settings.home.join("data").join("pob_cache");
                let mut eng = pob_engine::Engine::open(&pob_dir, &lua_dir, &cache_dir)?;
                poe2::character::pob_sync::sync(&mut eng, &build, &character, &settings)
            })();
            let _ = tx.send(res);
        });
        self.import_rx = Some(rx);
    }

    pub fn go(&mut self, target: &str) {
        if !PAGES.iter().any(|(k, ..)| *k == target) {
            return;
        }
        if self.page != target {
            self.focused_field = TextFieldFocus::None;
            self.num_edit_buf.clear();
            self.map_view = Default::default();
        }
        self.page = target.to_owned();
        self.context_menu = None;
        let pob_dir = pob_install_dir(&self.home);
        self.pob_installed = pob_engine::installed(&pob_dir);
        match target {
            "todo" => self.todo.refresh(&self.stash),
            "wealth" => self.wealth.refresh(&self.stash),
            "sales" => self.sales.refresh(&self.stash),
            "settings" => self.settings_form = SettingsForm::load(self.home.join("config.json"), self.home.join("data")),
            _ => {}
        }
    }

    pub fn fold(&mut self, narrow: bool) {
        self.narrow = narrow;
        let data_dir = self.home.join("data");
        let mut m = Map::new();
        m.insert("narrow".into(), json!(narrow));
        let _ = stash_jobs::remember(&options_path(&data_dir), &m);
    }

    fn apply_numeric_field(&mut self) {
        let val = self.num_edit_buf.trim().parse::<u32>().unwrap_or(0);
        match self.page.as_str() {
            "waystones" => self.edit_waystone_number(val),
            "expedition" => self.edit_expedition_number(val),
            _ => {}
        }
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers.control;

        if ctrl {
            match key {
                "1" => return self.go_notify("stash", cx),
                "2" => return self.go_notify("todo", cx),
                "3" => return self.go_notify("expedition", cx),
                "4" => return self.go_notify("wealth", cx),
                "5" => return self.go_notify("sales", cx),
                "6" => return self.go_notify("waystones", cx),
                "7" => return self.go_notify("settings", cx),
                "f" if self.page == "stash" => {
                    self.focused_field = TextFieldFocus::StashSearch;
                    cx.notify();
                    return;
                }
                "tab" if self.page == "stash" => {
                    self.stash.next_tab(if event.keystroke.modifiers.shift { -1 } else { 1 });
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }

        if self.page == "expedition" && self.expedition_shortcut(key, ctrl) {
            cx.notify();
            return;
        }

        if key == "escape" {
            if self.context_menu.is_some() {
                self.context_menu = None;
            } else if self.dialog.is_some() {
                self.dialog = None;
            } else if self.focused_field != TextFieldFocus::None {
                self.focused_field = TextFieldFocus::None;
            } else if self.page == "stash" {
                self.stash.escape();
            }
            cx.notify();
            return;
        }

        if key == "enter" && self.focused_field == TextFieldFocus::StashSearch && !self.stash.search.is_empty() {
            self.stash.open_tab(ALL);
            cx.notify();
            return;
        }

        if self.focused_field == TextFieldFocus::None && self.page == "stash" {
            match key {
                "up" => {
                    self.stash.step_arrow(-1, 0);
                    cx.notify();
                    return;
                }
                "down" => {
                    self.stash.step_arrow(1, 0);
                    cx.notify();
                    return;
                }
                "left" => {
                    self.stash.step_arrow(0, -1);
                    cx.notify();
                    return;
                }
                "right" => {
                    self.stash.step_arrow(0, 1);
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }

        // Numeric fields (waystones & expedition)
        if matches!(
            self.focused_field,
            TextFieldFocus::WaystoneTotal(_)
                | TextFieldFocus::WaystoneTierLow
                | TextFieldFocus::WaystoneTierHigh
                | TextFieldFocus::WaystoneRevLow
                | TextFieldFocus::WaystoneRevHigh
                | TextFieldFocus::WaystoneModRoll(_)
                | TextFieldFocus::ExpCount
                | TextFieldFocus::ExpMost
        ) {
            if key == "backspace" {
                self.num_edit_buf.pop();
                self.apply_numeric_field();
                cx.notify();
            } else if let Some(ch) = &event.keystroke.key_char
                && ch.chars().all(|c| c.is_ascii_digit())
            {
                self.num_edit_buf.push_str(ch);
                self.apply_numeric_field();
                cx.notify();
            }
            return;
        }

        let target: Option<&mut String> = match self.focused_field {
            TextFieldFocus::StashSearch => Some(&mut self.stash.search),
            TextFieldFocus::WaystoneFilter => Some(&mut self.waystones.filter_text),
            TextFieldFocus::WaystoneAlso => Some(&mut self.waystones.current.also),
            TextFieldFocus::WaystoneProfile => Some(&mut self.waystones.profile_name_input),
            TextFieldFocus::DialogAmount => match self.dialog.as_mut() {
                Some(ActiveDialog::Price { amount, .. }) => Some(amount),
                _ => None,
            },
            TextFieldFocus::DialogInput => match self.dialog.as_mut() {
                Some(ActiveDialog::Input { value, .. }) => Some(value),
                _ => None,
            },
            TextFieldFocus::Setting(k) => match k {
                "league" => Some(&mut self.settings_form.league),
                "character" => Some(&mut self.settings_form.character),
                "account" => Some(&mut self.settings_form.account),
                "build" => Some(&mut self.settings_form.build),
                "skills" => Some(&mut self.settings_form.skills),
                "budgets" => Some(&mut self.settings_form.budgets),
                "ehp_weight" => Some(&mut self.settings_form.ehp_weight),
                "min_sell" => Some(&mut self.settings_form.min_sell),
                "max_cost" => Some(&mut self.settings_form.max_cost),
                "price_key" => Some(&mut self.settings_form.price_key),
                _ => None,
            },
            _ => None,
        };
        if let Some(buf) = target {
            if key == "backspace" {
                buf.pop();
            } else if let Some(ch) = &event.keystroke.key_char
                && !ctrl
                && !ch.chars().any(char::is_control)
            {
                buf.push_str(ch);
            }
            if self.focused_field == TextFieldFocus::StashSearch {
                self.stash.rebuild_tab_picture();
            } else if self.focused_field == TextFieldFocus::WaystoneAlso {
                self.waystones.on_changed();
            }
            cx.notify();
        }
    }

    fn handle_key_up(&mut self, event: &KeyUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "space" && self.expedition.hidden {
            self.expedition.hide_marks(false);
            cx.notify();
        }
    }

    fn go_notify(&mut self, target: &str, cx: &mut Context<Self>) {
        self.go(target);
        cx.notify();
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        let w = if self.narrow { NARROW } else { WIDE };
        let make_nav_item = |n: usize, id: &'static str, title: &'static str, icon_name: Option<&'static str>, help: &'static str, cx: &mut Context<Self>| {
            let active = self.page == id;
            let ic = icon_name.and_then(|n| self.stash.icons.get(n));
            let fg = if active { NAV_ACTIVE_TEXT } else { NAV_TEXT };
            let icon_el: AnyElement = if let Some(pic) = ic { img(pic).w(px(22.0)).h(px(22.0)).into_any_element() } else { glyph(id, 17.0, fg) };
            let shortcut = format!("Ctrl+{}", n + 1);
            div()
                .id(gpui::SharedString::from(format!("nav-{id}")))
                .w_full()
                .pl(px(11.0))
                .pr(px(14.0))
                .py(px(10.0))
                .bg(hex(if active { NAV_ACTIVE } else { SIDE }))
                .hover(move |s| s.bg(hex(if active { NAV_ACTIVE } else { NAV_HOVER })))
                .border_l(px(3.0))
                .border_color(hex(if active { GOLD } else { SIDE }))
                .cursor_pointer()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(11.0))
                .child(div().w(px(22.0)).h(px(22.0)).flex().items_center().justify_center().child(icon_el))
                .when(!self.narrow, |el| {
                    el.child(div().h(px(22.0)).flex().items_center().child(div().text_size(px(14.0)).line_height(px(14.0)).text_color(hex(fg)).child(title)))
                })
                .tooltip(move |_, cx| tooltip_view(title, help, shortcut.clone(), cx))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.go(id);
                    cx.notify();
                }))
        };

        let fold_btn = div()
            .id("fold-sidebar")
            .px(px(6.0))
            .py(px(5.0))
            .rounded(px(4.0))
            .hover(|s| s.bg(hex(NAV_HOVER)))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .child(glyph("menu", 15.0, TEXT))
            .tooltip(|_, cx| tooltip_view("Menu", "Folds the menu to its icons, and back.", "", cx))
            .on_click(cx.listener(|this, _, _, cx| {
                this.fold(!this.narrow);
                cx.notify();
            }));

        let header = div().w_full().px(px(11.0)).pt(px(8.0)).pb(px(10.0)).flex().flex_row().items_center().gap(px(8.0)).child(fold_btn).when(!self.narrow, |el| {
            el.child(
                div()
                    .h(px(24.0))
                    .flex()
                    .items_center()
                    .child(div().text_size(px(15.0)).line_height(px(15.0)).font_weight(FontWeight::SEMIBOLD).text_color(hex(GOLD)).child("PoE2 tools")),
            )
        });

        let mut top_nav = div().flex().flex_col().gap(px(2.0)).w_full();
        let mut settings_item: Option<AnyElement> = None;
        for (n, &(id, title, icon_name, help)) in PAGES.iter().enumerate() {
            let item = make_nav_item(n, id, title, icon_name, help, cx);
            if id == "settings" {
                settings_item = Some(item.into_any_element());
            } else {
                top_nav = top_nav.child(item);
            }
        }

        div()
            .w(px(w))
            .h_full()
            .bg(hex(SIDE))
            .border_r_1()
            .border_color(hex(EDGE))
            .pb(px(10.0))
            .flex()
            .flex_col()
            .child(header)
            .child(top_nav)
            .child(div().flex_1())
            .when(self.stash.running_kind.is_some() && !self.narrow, |el| el.child(div().px(px(8.0)).pb(px(6.0)).child(self.stash.bar.render())))
            .when_some(settings_item, |el, s| el.child(s))
            .into_any_element()
    }

    fn render_banners(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut stack = div().flex().flex_col().w_full();
        if !self.pob_installed {
            stack = stack.child(
                div()
                    .w_full()
                    .px(px(16.0))
                    .py(px(8.0))
                    .bg(hex(SIDE))
                    .border_b_1()
                    .border_color(hex(EDGE))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(div().flex_1().text_size(px(12.5)).text_color(hex(MUTED)).child(
                        "Path of Building (PoE2) was not found. Prices, sales and the Expedition planner work without it; upgrades, crafting plans, tiers and the pictures on item cards need it.",
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(6.0))
                            .child(render_icon_button("Get Path of Building", Some("import"), true, false, true).id("get-pob").on_click(|_, _, _| {
                                overlay::open_url("https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/releases/latest");
                            }))
                            .child(render_icon_button("It is in another folder", Some("settings"), false, false, true).id("pob-folder").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.go("settings");
                                    cx.notify();
                                },
                            ))),
                    ),
            );
        }
        if let Some((ver, url)) = &self.version_banner {
            let url_open = url.clone();
            stack = stack.child(
                div()
                    .w_full()
                    .px(px(16.0))
                    .py(px(8.0))
                    .bg(hex(SIDE))
                    .border_b_1()
                    .border_color(hex(EDGE))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(12.5)).text_color(hex(MUTED)).child(format!("Version {ver} is out.")))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(8.0))
                            .child(render_icon_button("See what is new", Some("web"), true, false, true).id("open-release").on_click(move |_, _, _| {
                                overlay::open_url(&url_open);
                            }))
                            .child(render_icon_button("Not now", Some("withdrawn"), false, false, true).id("dismiss-release").on_click(cx.listener(|this, _, _, cx| {
                                this.version_banner = None;
                                cx.notify();
                            }))),
                    ),
            );
        }
        stack.into_any_element()
    }

    fn render_todo(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut list = div().id("todo-scroll").size_full().overflow_y_scroll().flex().flex_col().gap(px(8.0)).p(px(14.0));
        if self.todo.lines.is_empty() {
            list = list.child(div().text_size(px(13.0)).text_color(hex(MUTED)).child("Nothing needs your attention right now."));
        } else {
            let mut last_sec = String::new();
            for (idx, row) in self.todo.lines.iter().enumerate() {
                if row.section != last_sec {
                    last_sec = row.section.clone();
                    list = list.child(section_head(&row.section));
                }
                let mut btns = div().flex().flex_row().gap(px(6.0));
                if row.can_sold {
                    btns = btns
                        .child(render_button_visual("Sold", true, false, true).id(gpui::SharedString::from(format!("td-sold-{idx}"))).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.todo.confirm_sold(&mut this.stash, idx, None);
                                cx.notify();
                            },
                        )))
                        .child(render_button_visual("Not sold", false, false, true).id(gpui::SharedString::from(format!("td-no-{idx}"))).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.todo.dismiss_left(&this.stash, idx);
                                cx.notify();
                            },
                        )));
                }
                if row.can_note {
                    btns = btns.child(render_button_visual("Copy price", false, false, true).id(gpui::SharedString::from(format!("td-cp-{idx}"))).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.todo.copy_note(&this.stash, idx);
                            cx.notify();
                        },
                    )));
                }
                if row.can_done {
                    btns = btns.child(render_button_visual("Done listed", true, false, true).id(gpui::SharedString::from(format!("td-dn-{idx}"))).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.todo.mark_done_listed(&mut this.stash, idx);
                            cx.notify();
                        },
                    )));
                }
                list = list.child(
                    div()
                        .w_full()
                        .px(px(12.0))
                        .py(px(8.0))
                        .bg(hex(PANEL))
                        .border_1()
                        .border_color(hex(EDGE))
                        .rounded(px(5.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(hex(TEXT)).child(row.title.clone()))
                                .child(div().text_size(px(12.0)).text_color(hex(MUTED)).child(row.detail.clone())),
                        )
                        .child(btns),
                );
            }
        }
        list.into_any_element()
    }

    fn render_wealth(&self, _cx: &mut Context<Self>) -> AnyElement {
        div()
            .size_full()
            .bg(hex(BACK))
            .px(px(20.0))
            .pt(px(16.0))
            .pb(px(14.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div().flex().flex_col().gap(px(4.0)).child(div().text_size(px(20.0)).font_weight(FontWeight::SEMIBOLD).text_color(hex(TEXT)).child("Wealth")).child(
                    div()
                        .text_size(px(13.0))
                        .text_color(hex(MUTED))
                        .child("What your priced tabs ask together over time, and what you have sold. Asking prices, not money you have."),
                ),
            )
            .child(self.wealth.render_chart())
            .into_any_element()
    }

    fn render_sales(&self, cx: &mut Context<Self>) -> AnyElement {
        let logged_in = self.sales.session.logged_in();
        let about = self.sales.about_line(now_secs());

        div()
            .size_full()
            .bg(hex(BACK))
            .px(px(20.0))
            .pt(px(16.0))
            .pb(px(14.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(div().text_size(px(20.0)).font_weight(FontWeight::SEMIBOLD).text_color(hex(TEXT)).child("Sales"))
                    .child(div().text_size(px(13.0)).text_color(hex(MUTED)).child(
                        "Your recorded listings and sales, and what they say about your prices. Record them with a right click on an item, or log in below and the app records what the trade site says you sold.",
                    )),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().flex_1().text_size(px(13.0)).text_color(hex(MUTED)).child(about))
                    .when(!logged_in, |el| {
                        el.child(
                            render_icon_button("Log in", Some("character"), true, false, true)
                                .id("sales-login")
                                .tooltip(|_, cx| {
                                    tooltip_view(
                                        "Log in",
                                        "Opens the login page of pathofexile.com in a window of the app. Once is enough: the login stays on this computer, and the app never sees your password.",
                                        "",
                                        cx,
                                    )
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.start_sales_login();
                                    cx.notify();
                                })),
                        )
                    })
                    .when(logged_in, |el| {
                        el.child(
                            render_icon_button("Read sales now", Some("again"), false, false, !self.sales.session.busy)
                                .id("sales-read")
                                .tooltip(|_, cx| {
                                    tooltip_view(
                                        "Read sales now",
                                        "Reads your sales from the trade site. On its own the app does it every half hour while it is open.",
                                        "",
                                        cx,
                                    )
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.start_sales_fetch();
                                    cx.notify();
                                })),
                        )
                        .child(
                            render_icon_button("Log out", Some("withdrawn"), false, false, true)
                                .id("sales-logout")
                                .tooltip(|_, cx| tooltip_view("Log out", "Forgets the login of the app. The recorded sales stay.", "", cx))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let dir = this.home.join("data").join("site_session");
                                    this.sales.session.logout(&dir);
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .child(
                div()
                    .id("sales-scroll")
                    .flex_1()
                    .w_full()
                    .overflow_y_scroll()
                    .bg(hex(PANEL))
                    .p(px(12.0))
                    .font_family("Consolas")
                    .text_size(px(12.5))
                    .text_color(hex(TEXT))
                    .child(self.sales.report_text.clone()),
            )
            .into_any_element()
    }

    fn render_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let fields: &[(&'static str, &str, &str)] = &[
            ("league", "League", &self.settings_form.league),
            ("character", "Character", &self.settings_form.character),
            ("account", "Account (Name#1234)", &self.settings_form.account),
            ("build", "Build XML name", &self.settings_form.build),
            ("skills", "Skills (comma separated)", &self.settings_form.skills),
            ("budgets", "Budgets (exalted)", &self.settings_form.budgets),
            ("ehp_weight", "EHP weight", &self.settings_form.ehp_weight),
            ("min_sell", "Minimum sell price (ex)", &self.settings_form.min_sell),
            ("max_cost", "Max crafting cost (ex)", &self.settings_form.max_cost),
            ("price_key", "Price check hotkey", &self.settings_form.price_key),
        ];

        let mut form = div().flex().flex_col().gap(px(8.0)).max_w(px(580.0));
        for &(key, label, val) in fields {
            let active = self.focused_field == TextFieldFocus::Setting(key);
            form = form.child(
                div().flex().flex_row().items_center().gap(px(10.0)).child(div().w(px(200.0)).text_size(px(12.5)).text_color(hex(MUTED)).child(label.to_owned())).child(
                    div()
                        .id(gpui::SharedString::from(format!("set-{key}")))
                        .flex_1()
                        .cursor_text()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.focused_field = TextFieldFocus::Setting(key);
                            cx.notify();
                        }))
                        .child(text_box(val, active, "")),
                ),
            );
        }

        let mcp_cmd = assistant_command(&self.home);
        let mcp_copy = mcp_cmd.clone();

        div()
            .id("settings-scroll")
            .size_full()
            .overflow_y_scroll()
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(div().text_size(px(16.0)).font_weight(FontWeight::SEMIBOLD).text_color(hex(GOLD)).child("Settings"))
            .child(form)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.0))
                    .child(render_button_visual("Craft while pricing", false, self.settings_form.craft, true).id("set-craft").on_click(cx.listener(|this, _, _, cx| {
                        this.settings_form.craft = !this.settings_form.craft;
                        cx.notify();
                    })))
                    .child(render_button_visual("Use learned prices", false, self.settings_form.reuse_history, true).id("set-reuse").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.settings_form.reuse_history = !this.settings_form.reuse_history;
                            cx.notify();
                        },
                    )))
                    .child(render_button_visual("Price after collecting", false, self.settings_form.price_after_collecting, true).id("set-pac").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.settings_form.price_after_collecting = !this.settings_form.price_after_collecting;
                            cx.notify();
                        },
                    )))
                    .child(render_button_visual("Auto-import public tabs", false, self.settings_form.auto_import, true).id("set-autoimp").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.settings_form.auto_import = !this.settings_form.auto_import;
                            cx.notify();
                        },
                    )))
                    .child(render_button_visual("Check for updates", false, self.settings_form.check_version, true).id("set-ver").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.settings_form.check_version = !this.settings_form.check_version;
                            cx.notify();
                        },
                    ))),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .items_center()
                    .child(render_button_visual("Save", true, false, true).id("set-save").on_click(cx.listener(|this, _, _, cx| {
                        match this.settings_form.save() {
                            Ok(opts) => this.stash.reload_options(&opts),
                            Err(err) => {
                                this.settings_form.said = err;
                                this.settings_form.error = true;
                            }
                        }
                        cx.notify();
                    })))
                    .child(render_button_visual("Undo", false, false, true).id("set-undo").on_click(cx.listener(|this, _, _, cx| {
                        this.settings_form.undo();
                        cx.notify();
                    })))
                    .child(render_icon_button("Import character now", Some("character"), false, false, self.import_rx.is_none()).id("set-impchar").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.start_character_import();
                            cx.notify();
                        },
                    )))
                    .child(format_settings_status(&self.settings_form.said, self.settings_form.error)),
            )
            .child(section_head("Price models (Rust GBDT)"))
            .child(
                div()
                    .p(px(10.0))
                    .bg(hex(PANEL))
                    .border_1()
                    .border_color(hex(EDGE))
                    .rounded(px(4.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(div().text_size(px(12.5)).text_color(hex(MUTED)).child(self.settings_form.models_status.clone()))
                    .child(
                        div().child(
                            render_icon_button("Train price models", Some("import"), false, false, self.models_rx.is_none())
                                .id("set-models")
                                .tooltip(|_, cx| {
                                    tooltip_view(
                                        "Train price models",
                                        "Trains pure-Rust Gradient Boosted Decision Trees from your saved searches, downloaded listings, combinations, and sales in data/poe2.db. Retrains automatically as more prices accumulate.",
                                        "",
                                        cx,
                                    )
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.start_models_install();
                                    cx.notify();
                                })),
                        ),
                    ),
            )
            .child(section_head("Claude Code MCP"))
            .child(
                div()
                    .p(px(8.0))
                    .bg(hex(PANEL))
                    .border_1()
                    .border_color(hex(EDGE))
                    .rounded(px(4.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(div().text_size(px(12.0)).text_color(hex(MUTED)).child(mcp_cmd))
                    .child(render_button_visual("Copy MCP command", false, false, true).id("set-mcp").on_click(move |_, _, _| {
                        overlay::set_clipboard_text(&mcp_copy);
                    })),
            )
            .into_any_element()
    }

    fn render_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dlg = self.dialog.as_ref()?;
        match dlg {
            ActiveDialog::Price { title, action, item_idx, leaves, amount, currency } => {
                let (act, idx, lvs, amt_s, cur_s) = (action.clone(), *item_idx, *leaves, amount.clone(), currency.clone());
                let body = div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .items_center()
                    .child(
                        div()
                            .id("dlg-amount")
                            .flex_1()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.focused_field = TextFieldFocus::DialogAmount;
                                cx.notify();
                            }))
                            .child(text_box(&amt_s, self.focused_field == TextFieldFocus::DialogAmount, "Amount")),
                    )
                    .child(div().text_size(px(12.5)).text_color(hex(GOLD)).child(cur_s));
                let footer = div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(render_button_visual("Cancel", false, false, true).id("dlg-cancel").on_click(cx.listener(|this, _, _, cx| {
                        this.dialog = None;
                        cx.notify();
                    })))
                    .child(render_button_visual("OK", true, false, true).id("dlg-ok").on_click(cx.listener(move |this, _, _, cx| {
                        let parsed = amt_s.trim().parse::<f64>().ok();
                        this.stash.mark_item(idx, &act, parsed, lvs);
                        this.dialog = None;
                        cx.notify();
                    })));
                Some(render_dialog_backdrop(title, body.into_any_element(), footer.into_any_element()))
            }
            ActiveDialog::Input { title, prompt, value, kind } => {
                let (val_s, kind_s) = (value.clone(), kind.clone());
                let body = div().flex().flex_col().gap(px(6.0)).child(div().text_size(px(12.5)).text_color(hex(TEXT)).child(prompt.clone())).child(
                    div()
                        .id("dlg-input")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.focused_field = TextFieldFocus::DialogInput;
                            cx.notify();
                        }))
                        .child(text_box(&val_s, self.focused_field == TextFieldFocus::DialogInput, "")),
                );
                let footer = div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(render_button_visual("Cancel", false, false, true).id("dlg-cancel").on_click(cx.listener(|this, _, _, cx| {
                        this.dialog = None;
                        cx.notify();
                    })))
                    .child(render_button_visual("OK", true, false, true).id("dlg-ok").on_click(cx.listener(move |this, _, _, cx| {
                        let v = val_s.trim().to_owned();
                        if !v.is_empty() {
                            if kind_s == "new_tab" {
                                let _ = this.stash.create_tab(&v);
                            } else if kind_s == "account" {
                                let cfg_path = this.home.join("config.json");
                                let mut cfg = poe2::config::read(&cfg_path).unwrap_or_default();
                                cfg.insert("account".into(), json!(v));
                                let _ = poe2::config::write(&cfg_path, &cfg);
                                this.stash.start_import_public(v);
                            }
                        }
                        this.dialog = None;
                        cx.notify();
                    })));
                Some(render_dialog_backdrop(title, body.into_any_element(), footer.into_any_element()))
            }
            ActiveDialog::Text { title, body } => {
                let footer = render_button_visual("Close", true, false, true).id("dlg-close").on_click(cx.listener(|this, _, _, cx| {
                    this.dialog = None;
                    cx.notify();
                }));
                Some(render_dialog_backdrop(
                    title,
                    div().id("dlg-text-scroll").max_h(px(360.0)).overflow_y_scroll().text_size(px(12.5)).text_color(hex(TEXT)).child(body.clone()).into_any_element(),
                    footer.into_any_element(),
                ))
            }
            ActiveDialog::Mods { title, item_text, choices } => {
                let mut rows = div().flex().flex_col().gap(px(4.0));
                for (i, (mod_text, min_val, ticked)) in choices.iter().enumerate() {
                    let suffix = min_val.map_or_else(String::new, |v| format!(" (>= {v:.0})"));
                    rows = rows.child(
                        div()
                            .id(gpui::SharedString::from(format!("dlg-mod-{i}")))
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(3.0))
                            .bg(hex(if *ticked { FIELD } else { BACK }))
                            .border_1()
                            .border_color(hex(if *ticked { GOLD } else { EDGE }))
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .text_color(hex(if *ticked { TEXT } else { MUTED }))
                            .child(format!("{} {mod_text}{suffix}", if *ticked { "[x]" } else { "[ ]" }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(ActiveDialog::Mods { choices, .. }) = this.dialog.as_mut()
                                    && let Some(row) = choices.get_mut(i)
                                {
                                    row.2 = !row.2;
                                }
                                cx.notify();
                            })),
                    );
                }
                let item_search = item_text.clone();
                let item_open = item_text.clone();
                let chosen: Vec<(String, Option<f64>)> = choices.iter().filter(|(_, _, t)| *t).map(|(m, v, _)| (m.clone(), *v)).collect();
                let chosen_open = chosen.clone();
                let footer = div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(render_button_visual("Cancel", false, false, true).id("dlg-mcancel").on_click(cx.listener(|this, _, _, cx| {
                        this.dialog = None;
                        cx.notify();
                    })))
                    .child(render_button_visual("Open on trade site", false, false, true).id("dlg-mweb").on_click(cx.listener(move |this, _, _, cx| {
                        this.stash.open_trade_page(&item_open, Some(&chosen_open));
                        this.dialog = None;
                        cx.notify();
                    })))
                    .child(render_button_visual("Search", true, false, !chosen.is_empty()).id("dlg-mgo").on_click(cx.listener(move |this, _, _, cx| {
                        this.stash.price_one(item_search.clone(), Some(chosen.clone()), true, false);
                        this.dialog = None;
                        cx.notify();
                    })));
                Some(render_dialog_backdrop(title, rows.into_any_element(), footer.into_any_element()))
            }
        }
    }
}

impl Render for AppWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let vp = window.viewport_size();
        self.viewport_w = f32::from(vp.width).max(600.0);
        self.viewport_h = f32::from(vp.height).max(400.0);
        let side_w = if self.narrow { NARROW } else { WIDE };
        let exp_vp = ((self.viewport_w - side_w).max(400.0) as f64, (self.viewport_h - 108.0).max(300.0) as f64);
        if (self.expedition.viewport.0 - exp_vp.0).abs() > 1.0 || (self.expedition.viewport.1 - exp_vp.1).abs() > 1.0 {
            self.expedition.viewport = exp_vp;
        }

        let content: AnyElement = match self.page.as_str() {
            "todo" => self.render_todo(cx),
            "expedition" => self.render_expedition(cx),
            "wealth" => self.render_wealth(cx),
            "sales" => self.render_sales(cx),
            "waystones" => self.render_waystones(cx),
            "settings" => self.render_settings(cx),
            _ => self.render_stash(cx),
        };

        div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key))
            .on_key_up(cx.listener(Self::handle_key_up))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if let Some((idx, key)) = this.map_view.slider_drag {
                    this.apply_exp_slider(idx, key, ev.position.x);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    if let Some((_, key)) = this.map_view.slider_drag.take()
                        && key != "brush"
                    {
                        this.expedition.save_view();
                    }
                }),
            )
            .size_full()
            .bg(hex(BACK))
            .text_color(hex(TEXT))
            .relative()
            .flex()
            .flex_row()
            .child(self.render_sidebar(cx))
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(self.render_banners(cx))
                    .child(div().flex_1().w_full().overflow_hidden().child(content)),
            )
            .when_some(self.render_context_menu(cx), |el, m| el.child(m))
            .when_some(self.render_dialog(cx), |el, dlg| el.child(dlg))
            .when(self.stash.legend_open && self.page == "stash", |el| {
                el.child(
                    div()
                        .absolute()
                        .top(px(110.0))
                        .right(px(20.0))
                        .w(px(300.0))
                        .p(px(12.0))
                        .bg(hex_alpha(PANEL, 248))
                        .border_1()
                        .border_color(hex(GOLD))
                        .rounded(px(6.0))
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(hex(GOLD)).child("Legend"))
                        .child(div().text_size(px(11.5)).text_color(hex(GOOD)).child("SELL — worth listing on the trade site"))
                        .child(div().text_size(px(11.5)).text_color(hex(GOLD)).child("CRAFT — cheap improvement adds profit"))
                        .child(div().text_size(px(11.5)).text_color(hex(0x7ab8ff)).child("CHECK — few or mixed listings, verify by hand"))
                        .child(div().text_size(px(11.5)).text_color(hex(MUTED)).child("VENDOR / SALVAGE / DISENCHANT — low value"))
                        .child(div().text_size(px(11.5)).text_color(hex(INK)).bg(hex(GOLD)).px(px(4.0)).child("? after price = uncertain estimate")),
                )
            })
    }
}
