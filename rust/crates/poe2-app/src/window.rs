//! Main GPUI desktop window bringing all 7 pages, collapsible sidebar, banners, keyboard shortcuts,
//! status bar, interactive canvases, context menus, modal dialogs, embedded WebView2 sales login,
//! and live `PricePanel` popup overlay together 1:1 with `poe2/app/window.py`.
use crate::{
    card::{self, Rect},
    expedition::{DRAG, EXPEDITION_BUTTONS, ExpeditionState, HINT as EXP_HINT},
    look::{
        AppClock, BACK, BAD, DONE, EDGE, FIELD, GOLD, GOOD, INK, MUTED, PANEL, SIDE, TEXT, hex, hex_alpha, options_path, pob_install_dir, price_inline,
        render_button_visual, section_head, verdict_color,
    },
    overlay,
    pages::{
        ActiveDialog, SALES_BUTTONS, SETTINGS_BUTTONS, SalesState, SettingsForm, TODO_BUTTONS, ToDoState, WealthState, assistant_command, format_settings_status,
        render_dialog_backdrop, text_box,
    },
    plate::{PlateAssets, rarity_color, render_plate_with_assets},
    price_panel::PricePanelView,
    stash_state::{LIST_COLUMNS, STASH_BUTTONS, StashState, now_secs},
    waystones::{self, WAYSTONE_BUTTONS, WaystonesState},
    webview::{self, WebEvent},
};
use gpui::{
    AnyElement, Bounds, Context, FocusHandle, FontWeight, KeyDownEvent, KeyUpEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Render, ScrollDelta,
    ScrollEvent, Window, WindowBounds, WindowHandle, WindowKind, WindowOptions, div, img, point, prelude::*, px, size,
};
use poe2::{
    config::Settings,
    expedition as exp_core, pob_engine, public_tabs, sold,
    stash_jobs::{self, ALL},
    stash_paint,
    stash_tab::{SAYS, listed_price, money, unsure},
    waystone::{LIMIT, RARITIES, REVIVES, TIERS, TOTALS},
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
    DialogAmount,
    DialogInput,
    Setting(&'static str),
}

#[derive(Debug, Clone)]
pub struct StashContextMenu {
    pub x: f32,
    pub y: f32,
    pub item_idx: Option<usize>,
}

enum PanelAction {
    Search(String, Vec<(String, Option<f64>)>),
    Open(String, Vec<(String, Option<f64>)>),
}

#[derive(Debug, Clone, Copy)]
struct ExpDrag {
    button: MouseButton,
    from_x: f64,
    from_y: f64,
    map_x: f64,
    map_y: f64,
    shift: bool,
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
    panel_window: Option<WindowHandle<PricePanelView>>,
    panel_action_tx: Sender<PanelAction>,
    panel_action_rx: Receiver<PanelAction>,
    exp_drag: Option<ExpDrag>,
    num_edit_buf: String,
}

impl AppWindow {
    pub fn new(settings: Settings, initial_page: String, ipc_rx: Option<Receiver<String>>, cx: &mut Context<Self>) -> Self {
        let home = settings.home.clone();
        let data_dir = home.join("data");
        let opts = stash_jobs::options(&options_path(&data_dir));
        let narrow = opts.extra.get("narrow").and_then(|v| v.as_bool()).unwrap_or(false);
        let pob_dir = pob_install_dir(&home);
        let pob_installed = pob_engine::installed(&pob_dir);
        let plate_assets = PlateAssets::load(&pob_dir);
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
            panel_window: None,
            panel_action_tx,
            panel_action_rx,
            exp_drag: None,
            num_edit_buf: String::new(),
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
                let x = (cx_pos + 18).max(20);
                let y = (cy_pos - 40).max(20);
                {
                    let mut p = self.stash.panel.lock().unwrap();
                    p.frame = Rect::new(x, y, 520, 440);
                }
                let state = self.stash.panel.clone();
                let icons = self.stash.icons.clone();
                let data_dir = self.stash.data_dir.clone();
                let tx_s = self.panel_action_tx.clone();
                let tx_o = self.panel_action_tx.clone();
                let opts = WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(x as f32), px(y as f32)), size(px(520.0), px(440.0))))),
                    titlebar: None,
                    focus: false,
                    show: true,
                    kind: WindowKind::PopUp,
                    ..WindowOptions::default()
                };
                let task = cx.open_window(opts, move |_, cx| {
                    cx.new(|_| PricePanelView {
                        state,
                        icons,
                        data_dir,
                        on_search: Arc::new(move |t, c| {
                            let _ = tx_s.send(PanelAction::Search(t, c));
                        }),
                        on_open: Arc::new(move |t, c| {
                            let _ = tx_o.send(PanelAction::Open(t, c));
                        }),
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
        match self.focused_field.clone() {
            TextFieldFocus::WaystoneTotal(key) => self.waystones.set_total(key, val),
            TextFieldFocus::WaystoneTierLow => {
                self.waystones.current.tier_low = val.clamp(TIERS.0, self.waystones.current.tier_high);
                self.waystones.on_changed();
            }
            TextFieldFocus::WaystoneTierHigh => {
                self.waystones.current.tier_high = val.clamp(self.waystones.current.tier_low, TIERS.1);
                self.waystones.on_changed();
            }
            TextFieldFocus::WaystoneRevLow => {
                self.waystones.current.revives_low = val.clamp(REVIVES.0, self.waystones.current.revives_high);
                self.waystones.on_changed();
            }
            TextFieldFocus::WaystoneRevHigh => {
                self.waystones.current.revives_high = val.clamp(self.waystones.current.revives_low, REVIVES.1);
                self.waystones.on_changed();
            }
            TextFieldFocus::WaystoneModRoll(id) => self.waystones.set_mod_roll(&id, val),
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
                "v" if self.page == "expedition" => {
                    self.expedition.paste_clipboard();
                    cx.notify();
                    return;
                }
                "z" if self.page == "expedition" => {
                    self.expedition.undo();
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }

        if key == "space" && self.page == "expedition" && self.focused_field == TextFieldFocus::None {
            self.expedition.hide_marks(true);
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

        if key == "enter" {
            if self.focused_field == TextFieldFocus::StashSearch && !self.stash.search.is_empty() {
                self.stash.open_tab(ALL);
                cx.notify();
                return;
            }
            if self.page == "expedition" && self.focused_field == TextFieldFocus::None {
                self.expedition.start_plan(vec![]);
                cx.notify();
                return;
            }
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

        // Numeric waystone fields
        if matches!(
            self.focused_field,
            TextFieldFocus::WaystoneTotal(_)
                | TextFieldFocus::WaystoneTierLow
                | TextFieldFocus::WaystoneTierHigh
                | TextFieldFocus::WaystoneRevLow
                | TextFieldFocus::WaystoneRevHigh
                | TextFieldFocus::WaystoneModRoll(_)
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
        let mut nav = div().flex().flex_col().gap(px(4.0)).w_full().px(px(6.0));
        for &(id, title, icon_name, help) in PAGES {
            let active = self.page == id;
            let ic = icon_name.and_then(|n| self.stash.icons.get(n));
            let label = if self.narrow { title.chars().next().unwrap_or(' ').to_string() } else { title.to_owned() };
            nav = nav.child(
                div()
                    .id(gpui::SharedString::from(format!("nav-{id}")))
                    .w_full()
                    .px(px(8.0))
                    .py(px(8.0))
                    .rounded(px(4.0))
                    .bg(hex(if active { PANEL } else { SIDE }))
                    .border_1()
                    .border_color(hex(if active { GOLD } else { SIDE }))
                    .cursor_pointer()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .when_some(ic, |el, pic| el.child(img(pic).w(px(18.0)).h(px(18.0))))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                            .text_color(hex(if active { GOLD } else { TEXT }))
                            .child(label),
                    )
                    .on_hover(cx.listener(move |this, hovering, _, cx| {
                        this.status_hint = if *hovering { help.to_owned() } else { String::new() };
                        cx.notify();
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.go(id);
                        cx.notify();
                    })),
            );
        }

        let fold_btn = div()
            .id("fold-sidebar")
            .px(px(8.0))
            .py(px(6.0))
            .rounded(px(4.0))
            .bg(hex(FIELD))
            .cursor_pointer()
            .text_size(px(12.0))
            .text_color(hex(MUTED))
            .child(if self.narrow { ">>" } else { "<< Collapse" })
            .on_click(cx.listener(|this, _, _, cx| {
                this.fold(!this.narrow);
                cx.notify();
            }));

        div()
            .w(px(w))
            .h_full()
            .bg(hex(SIDE))
            .border_r_1()
            .border_color(hex(EDGE))
            .py(px(10.0))
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(div().px(px(10.0)).text_size(px(14.0)).font_weight(FontWeight::BOLD).text_color(hex(GOLD)).child(if self.narrow {
                        "P2"
                    } else {
                        "PoE2 Tools"
                    }))
                    .child(nav),
            )
            .child(div().px(px(6.0)).flex().flex_col().gap(px(8.0)).when(self.stash.running_kind.is_some(), |el| el.child(self.stash.bar.render())).child(fold_btn))
            .into_any_element()
    }

    fn render_banners(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut stack = div().flex().flex_col().w_full();
        if !self.pob_installed {
            stack = stack.child(
                div()
                    .w_full()
                    .px(px(12.0))
                    .py(px(6.0))
                    .bg(hex(DONE))
                    .border_b_1()
                    .border_color(hex(GOLD))
                    .text_size(px(12.0))
                    .text_color(hex(TEXT))
                    .child("Path of Building 2 is not installed: stash pricing, waystones and Expedition work without it."),
            );
        }
        if let Some((ver, url)) = &self.version_banner {
            let url_open = url.clone();
            stack = stack.child(
                div()
                    .w_full()
                    .px(px(12.0))
                    .py(px(6.0))
                    .bg(hex(PANEL))
                    .border_b_1()
                    .border_color(hex(GOLD))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(12.0)).text_color(hex(GOLD)).child(format!("New version {ver} available.")))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(8.0))
                            .child(render_button_visual("Open release", true, false, true).id("open-release").on_click(move |_, _, _| {
                                overlay::open_url(&url_open);
                            }))
                            .child(render_button_visual("Dismiss", false, false, true).id("dismiss-release").on_click(cx.listener(|this, _, _, cx| {
                                this.version_banner = None;
                                cx.notify();
                            }))),
                    ),
            );
        }
        stack.into_any_element()
    }

    fn render_stash(&self, cx: &mut Context<Self>) -> AnyElement {
        let free = self.stash.running_kind.is_none();
        let collecting = self.stash.collector.is_some();

        let action_bar = div()
            .w_full()
            .px(px(10.0))
            .py(px(8.0))
            .bg(hex(PANEL))
            .border_b_1()
            .border_color(hex(EDGE))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.0))
                    .child(render_button_visual("Import public tabs", false, false, free && !collecting).id("btn-import").on_click(cx.listener(|this, _, _, cx| {
                        let acc = poe2::config::read(&this.home.join("config.json")).ok().and_then(|m| m.get("account")?.as_str().map(str::to_owned)).unwrap_or_default();
                        if acc.is_empty() {
                            this.dialog = Some(ActiveDialog::Input {
                                title: "Import public tabs".into(),
                                prompt: "Your account name (Name#1234):".into(),
                                value: String::new(),
                                kind: "account".into(),
                            });
                            this.focused_field = TextFieldFocus::DialogInput;
                        } else {
                            this.stash.start_import_public(acc);
                        }
                        cx.notify();
                    })))
                    .child(render_button_visual(if collecting { "Done collecting" } else { "Collect a tab" }, collecting, false, free).id("btn-collect").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.stash.toggle_collect();
                            cx.notify();
                        }),
                    ))
                    .child(render_button_visual("Price this tab", true, false, free && !collecting && !self.stash.items.is_empty()).id("btn-price-tab").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.stash.start_price_tab();
                            cx.notify();
                        }),
                    ))
                    .child(render_button_visual("Price all tabs", false, false, free && !collecting).id("btn-price-all").on_click(cx.listener(|this, _, _, cx| {
                        let prev = this.stash.tab.clone();
                        this.stash.tab = ALL.to_owned();
                        this.stash.read_items();
                        this.stash.start_price_tab();
                        this.stash.tab = prev;
                        cx.notify();
                    })))
                    .child(
                        render_button_visual(
                            &format!("{}{}", if self.stash.checking { "Stop price on " } else { "Price on " }, self.stash.key_label),
                            false,
                            self.stash.checking,
                            !collecting,
                        )
                        .id("btn-price-check")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.stash.toggle_price_check();
                            cx.notify();
                        })),
                    )
                    .child(render_button_visual("Stop", false, false, !free).id("btn-stop").on_click(cx.listener(|this, _, _, cx| {
                        this.stash.stop_work();
                        cx.notify();
                    }))),
            )
            .child(self.stash.bar.render());

        let mut chips = div().flex().flex_row().flex_wrap().items_center().gap(px(4.0));
        for (name, count) in self.stash.group_counts() {
            let active = self.stash.group == name;
            chips = chips.child(render_button_visual(&format!("{name} ({count})"), false, active, true).id(gpui::SharedString::from(format!("grp-{name}"))).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.stash.group = name.to_owned();
                    this.stash.rebuild_tab_picture();
                    cx.notify();
                }),
            ));
        }

        let filter_bar = div()
            .w_full()
            .px(px(10.0))
            .py(px(6.0))
            .bg(hex(BACK))
            .border_b_1()
            .border_color(hex(EDGE))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(chips)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id("stash-search-box")
                            .w(px(210.0))
                            .cursor_text()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.focused_field = TextFieldFocus::StashSearch;
                                cx.notify();
                            }))
                            .child(text_box(&self.stash.search, self.focused_field == TextFieldFocus::StashSearch, "Search items (Ctrl+F)...")),
                    )
                    .child(
                        render_button_visual(if self.stash.listing_mode { "Picture" } else { "List" }, false, false, self.stash.tab != ALL).id("btn-view-mode").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.stash.listing_mode = !this.stash.listing_mode;
                                cx.notify();
                            }),
                        ),
                    )
                    .child(render_button_visual("Legend", false, self.stash.legend_open, true).id("btn-legend").on_click(cx.listener(|this, _, _, cx| {
                        this.stash.legend_open = !this.stash.legend_open;
                        cx.notify();
                    }))),
            );

        // Tab strip with close (`x`) and reorder (`<`/`>`) buttons
        let mut strip =
            div().w_full().px(px(10.0)).py(px(4.0)).bg(hex(SIDE)).border_b_1().border_color(hex(EDGE)).flex().flex_row().flex_wrap().items_center().gap(px(4.0));
        let can_close = self.stash.tab_names.len() > 2;
        for (pos, name) in self.stash.tab_names.iter().enumerate() {
            let active = &self.stash.tab == name;
            let tab_open = name.clone();
            let tab_close = name.clone();
            let label = if let Some(rest) = name.strip_prefix("public ") { format!("{rest} (public)") } else { name.clone() };
            let mut pill = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(4.0))
                .bg(hex(if active { PANEL } else { SIDE }))
                .border_1()
                .border_color(hex(if active { GOLD } else { EDGE }))
                .child(
                    div()
                        .id(gpui::SharedString::from(format!("tab-{name}")))
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .text_color(hex(if active { GOLD } else { TEXT }))
                        .child(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.stash.open_tab(&tab_open);
                            cx.notify();
                        })),
                );
            if active && name != ALL && pos > 1 {
                pill = pill.child(
                    div().id(gpui::SharedString::from(format!("tab-ml-{pos}"))).cursor_pointer().text_size(px(11.0)).text_color(hex(MUTED)).child("<").on_click(
                        cx.listener(move |this, _, _, cx| {
                            let mut names = this.stash.tab_names.clone();
                            names.swap(pos, pos - 1);
                            this.stash.arrange_tabs(names);
                            cx.notify();
                        }),
                    ),
                );
            }
            if active && name != ALL && pos + 1 < self.stash.tab_names.len() {
                pill = pill.child(
                    div().id(gpui::SharedString::from(format!("tab-mr-{pos}"))).cursor_pointer().text_size(px(11.0)).text_color(hex(MUTED)).child(">").on_click(
                        cx.listener(move |this, _, _, cx| {
                            let mut names = this.stash.tab_names.clone();
                            names.swap(pos, pos + 1);
                            this.stash.arrange_tabs(names);
                            cx.notify();
                        }),
                    ),
                );
            }
            if can_close && name != ALL {
                pill = pill.child(
                    div().id(gpui::SharedString::from(format!("tab-x-{name}"))).cursor_pointer().text_size(px(11.0)).text_color(hex(MUTED)).child("x").on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.stash.remove_tab(&tab_close);
                            cx.notify();
                        }),
                    ),
                );
            }
            strip = strip.child(pill);
        }
        strip = strip.child(render_button_visual("+", false, false, true).id("btn-new-tab").on_click(cx.listener(|this, _, _, cx| {
            this.dialog =
                Some(ActiveDialog::Input { title: "New stash tab".into(), prompt: "Name of the new tab:".into(), value: String::new(), kind: "new_tab".into() });
            this.focused_field = TextFieldFocus::DialogInput;
            cx.notify();
        })));
        if stash_jobs::removed_tab(&self.stash.base_scan).is_some() {
            strip = strip.child(render_button_visual("Bring back tab", false, false, true).id("btn-restore-tab").on_click(cx.listener(|this, _, _, cx| {
                this.stash.restore_removed_tab();
                cx.notify();
            })));
        }

        let picture_mode = !self.stash.listing_mode && self.stash.tab != ALL && self.stash.tab_render.is_some();
        let main_view: AnyElement = if picture_mode { self.render_stash_picture(cx) } else { self.render_stash_list(cx) };

        let floating_card = if picture_mode { self.render_floating_card(cx) } else { None };
        let side_card = if !picture_mode { self.render_stash_detail_card(cx) } else { None };

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(action_bar)
            .child(filter_bar)
            .child(strip)
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .relative()
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    .child(div().flex_1().h_full().overflow_hidden().child(main_view))
                    .when_some(side_card, |el, panel| el.child(panel))
                    .when_some(floating_card, |el, card_el| el.child(card_el)),
            )
            .into_any_element()
    }

    fn render_stash_detail_body(&self, idx: usize, pinned: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.stash.items.get(idx)?;
        let rows = self.stash.plate_rows_for(&d.item);
        let worth_str =
            d.item.worth.map_or_else(|| "No price".into(), |w| format!("{}{}", money(Some(w), &self.stash.rates, false), if unsure(&d.item) { "?" } else { "" }));
        let verdict = d.item.verdict.as_deref().unwrap_or("");
        let says = SAYS.iter().find(|(k, _)| *k == Some(verdict)).map_or(verdict, |(_, v)| *v);
        let plan_text = self.stash.plans.get(&d.item.text).cloned();
        let item_text = d.item.text.clone();
        let item_title = d.item.title.clone();
        let tab_of = d.tab.clone();

        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(render_plate_with_assets(&d.item.title, Some(&d.item.class), &d.item.rarity, false, &rows, 356.0, Some(&self.plate_assets)))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(price_inline(&worth_str, &self.stash.icons, 15.0, GOLD, true))
                        .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(hex(verdict_color(verdict))).child(says.to_owned())),
                )
                .when_some(plan_text, |el, plan| {
                    el.child(div().p(px(6.0)).bg(hex(BACK)).border_1().border_color(hex(EDGE)).rounded(px(4.0)).text_size(px(11.5)).text_color(hex(TEXT)).child(plan))
                })
                .when(pinned, |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(5.0))
                            .child(render_button_visual("Copy price", false, false, d.item.worth.is_some()).id("card-copy").on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.stash.copy_price_note(idx);
                                    cx.notify();
                                },
                            )))
                            .child(render_button_visual("Search again", false, false, !d.item.unidentified).id("card-again").on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if let Some(it) = this.stash.items.get(idx) {
                                        this.stash.price_one(it.item.text.clone(), None, true, false);
                                        cx.notify();
                                    }
                                },
                            )))
                            .child(render_button_visual("Modifiers...", false, false, !d.item.unidentified).id("card-mods").on_click(cx.listener(
                                move |this, _, _, cx| {
                                    let choices = this.stash.choices_for_text(&item_text);
                                    if choices.is_empty() {
                                        this.stash.message = "the trade site cannot search for any modifier of this item".into();
                                    } else {
                                        this.dialog = Some(ActiveDialog::Mods { title: item_title.clone(), item_text: item_text.clone(), choices });
                                    }
                                    cx.notify();
                                },
                            )))
                            .child(render_button_visual("Trade site", false, false, !d.item.unidentified).id("card-web").on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(it) = this.stash.items.get(idx).cloned() {
                                    this.stash.open_trade_page(&it.item.text, None);
                                    cx.notify();
                                }
                            })))
                            .child(
                                render_button_visual(
                                    "Plan crafting",
                                    false,
                                    false,
                                    !d.item.unidentified && !d.item.corrupted && matches!(d.item.rarity.as_str(), "Normal" | "Magic" | "Rare"),
                                )
                                .id("card-plan")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.stash.start_craft_plan(idx);
                                    cx.notify();
                                })),
                            )
                            .child(render_button_visual("Listed for...", false, false, true).id("card-listed").on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(it) = this.stash.items.get(idx) {
                                    let amt = it.item.worth.map_or_else(String::new, |v| format!("{v:.0}"));
                                    this.dialog = Some(ActiveDialog::Price {
                                        title: format!("Listed: {}", it.item.title),
                                        action: "listed".into(),
                                        item_idx: idx,
                                        leaves: false,
                                        amount: amt,
                                        currency: "exalted".into(),
                                    });
                                    this.focused_field = TextFieldFocus::DialogAmount;
                                    cx.notify();
                                }
                            })))
                            .child(render_button_visual("Sold for...", false, false, true).id("card-sold").on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(it) = this.stash.items.get(idx) {
                                    let amt = it.item.worth.map_or_else(String::new, |v| format!("{v:.0}"));
                                    this.dialog = Some(ActiveDialog::Price {
                                        title: format!("Sold: {}", it.item.title),
                                        action: "sold".into(),
                                        item_idx: idx,
                                        leaves: true,
                                        amount: amt,
                                        currency: "exalted".into(),
                                    });
                                    this.focused_field = TextFieldFocus::DialogAmount;
                                    cx.notify();
                                }
                            })))
                            .when(d.item.mark.is_some(), |el| {
                                el.child(render_button_visual("Withdrawn", false, false, true).id("card-withdrawn").on_click(cx.listener(move |this, _, _, cx| {
                                    this.stash.mark_item(idx, "withdrawn", None, false);
                                    cx.notify();
                                })))
                                .child(render_button_visual("Undo mark", false, false, true).id("card-undo").on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.stash.mark_item(idx, "undo", None, false);
                                        cx.notify();
                                    },
                                )))
                            })
                            .child(render_button_visual("Salvaged", false, false, true).id("card-salvage").on_click(cx.listener(move |this, _, _, cx| {
                                this.stash.take_off_tab(idx, "salvaged");
                                cx.notify();
                            })))
                            .when(self.stash.tab == ALL, |el| {
                                el.child(render_button_visual("Show in tab", false, false, true).id("card-showtab").on_click(cx.listener(move |this, _, _, cx| {
                                    this.stash.open_tab(&tab_of);
                                    this.stash.listing_mode = false;
                                    cx.notify();
                                })))
                            })
                            .when(!self.stash.taken_off.is_empty(), |el| {
                                el.child(render_button_visual("Bring back", false, false, true).id("card-back").on_click(cx.listener(|this, _, _, cx| {
                                    this.stash.bring_back();
                                    cx.notify();
                                })))
                            }),
                    )
                })
                .into_any_element(),
        )
    }

    fn render_stash_detail_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let idx = self.stash.pinned.or(self.stash.hovered)?;
        let body = self.render_stash_detail_body(idx, self.stash.pinned.is_some(), cx)?;
        Some(
            div()
                .id("stash-side-card")
                .w(px(384.0))
                .h_full()
                .overflow_y_scroll()
                .bg(hex(PANEL))
                .border_l_1()
                .border_color(hex(EDGE))
                .p(px(10.0))
                .child(body)
                .into_any_element(),
        )
    }

    /// Floating non-overlapping Card positioned via `card::spot` over the Stash picture (`poe2/app/card.py`).
    fn render_floating_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.context_menu.is_some() {
            return None;
        }
        let pinned = self.stash.pinned.is_some();
        let idx = self.stash.pinned.or(self.stash.hovered)?;
        let d = self.stash.items.get(idx)?;
        let grid = self.stash.tab_grid?;
        let (x0, y0, x1, y1) = stash_paint::box_of(d.item.cell, grid, self.stash.tab_scale, self.stash.tab_at);
        let anchor = Rect::new(x0, y0, (x1 - x0).max(20), (y1 - y0).max(20));
        let room = Rect::new(8, 8, 1020, 620);
        let put = card::spot(anchor, 384, if pinned { 430 } else { 300 }, room);
        let body = self.render_stash_detail_body(idx, pinned, cx)?;
        Some(
            div()
                .id("stash-float-card")
                .absolute()
                .left(px(put.x as f32))
                .top(px(put.y as f32))
                .w(px(put.w as f32))
                .max_h(px(put.h as f32))
                .overflow_y_scroll()
                .bg(hex_alpha(PANEL, 245))
                .border_1()
                .border_color(hex(GOLD))
                .rounded(px(6.0))
                .p(px(10.0))
                .child(body)
                .into_any_element(),
        )
    }

    fn render_stash_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut header = div().w_full().px(px(10.0)).py(px(6.0)).bg(hex(PANEL)).border_b_1().border_color(hex(EDGE)).flex().flex_row().gap(px(8.0));
        for &(key, title, width) in LIST_COLUMNS {
            let arrow = if self.stash.sort_by == key { if self.stash.sort_desc { " v" } else { " ^" } } else { "" };
            header = header.child(
                div()
                    .id(gpui::SharedString::from(format!("col-{key}")))
                    .w(px(width))
                    .cursor_pointer()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(hex(GOLD))
                    .child(format!("{title}{arrow}"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.stash.sort_list_by(key);
                        cx.notify();
                    })),
            );
        }

        let mut rows = div().id("stash-list-scroll").flex_1().w_full().overflow_y_scroll().flex().flex_col();
        for (row_num, idx) in self.stash.shown_indices().into_iter().take(400).enumerate() {
            let d = &self.stash.items[idx];
            let selected = self.stash.pinned == Some(idx);
            let bg = if selected {
                DONE
            } else if row_num % 2 == 0 {
                BACK
            } else {
                PANEL
            };
            let price_str =
                d.item.worth.map_or_else(|| "no price".into(), |v| format!("{}{}", money(Some(v), &self.stash.rates, true), if unsure(&d.item) { "?" } else { "" }));
            let listed_str = listed_price(&d.item).map_or_else(String::new, |v| money(Some(v), &self.stash.rates, true));
            let verdict = d.item.verdict.as_deref().unwrap_or("");
            let says = SAYS.iter().find(|(k, _)| *k == Some(verdict)).map_or(verdict, |(_, v)| *v);
            rows = rows.child(
                div()
                    .id(gpui::SharedString::from(format!("item-row-{idx}")))
                    .w_full()
                    .px(px(10.0))
                    .py(px(5.0))
                    .bg(hex(bg))
                    .cursor_pointer()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().w(px(110.0)).child(price_inline(&price_str, &self.stash.icons, 12.5, TEXT, false)))
                    .child(div().w(px(100.0)).child(price_inline(&listed_str, &self.stash.icons, 12.5, MUTED, false)))
                    .child(div().w(px(300.0)).text_size(px(12.5)).text_color(hex(rarity_color(&d.item.rarity))).child(d.item.title.clone()))
                    .child(div().w(px(110.0)).text_size(px(12.0)).text_color(hex(MUTED)).child(d.tab.clone()))
                    .child(div().w(px(130.0)).text_size(px(12.0)).text_color(hex(MUTED)).child(d.item.class.clone()))
                    .child(div().w(px(170.0)).text_size(px(12.0)).text_color(hex(verdict_color(verdict))).child(says.to_owned()))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            this.stash.pinned = Some(idx);
                            this.context_menu = Some(StashContextMenu { x: f32::from(ev.position.x), y: f32::from(ev.position.y), item_idx: Some(idx) });
                            cx.notify();
                        }),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.context_menu = None;
                        this.stash.pinned = Some(idx);
                        cx.notify();
                    })),
            );
        }

        div().size_full().flex().flex_col().child(header).child(rows).into_any_element()
    }

    fn stash_hit(&self, pos: gpui::Point<gpui::Pixels>) -> Option<usize> {
        let grid = self.stash.tab_grid?;
        let side_offset = if self.narrow { NARROW } else { WIDE };
        let top_offset = 152.0; // approximate top chrome height
        let lx = (f32::from(pos.x) - side_offset - 12.0).round() as i32;
        let ly = (f32::from(pos.y) - top_offset).round() as i32;
        let raw_items: Vec<_> = self.stash.items.iter().map(|d| d.item.clone()).collect();
        stash_paint::item_at(&raw_items, grid, self.stash.tab_scale, self.stash.tab_at, lx, ly).filter(|&i| self.stash.item_matches(&self.stash.items[i]))
    }

    fn render_stash_picture(&self, cx: &mut Context<Self>) -> AnyElement {
        if let Some(pic) = self.stash.tab_render.clone() {
            div()
                .id("stash-picture-canvas")
                .size_full()
                .p(px(12.0))
                .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                    let hit = this.stash_hit(ev.position);
                    if this.stash.hovered != hit {
                        this.stash.hovered = hit;
                        cx.notify();
                    }
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                        this.context_menu = None;
                        this.stash.pinned = this.stash_hit(ev.position);
                        this.stash.rebuild_tab_picture();
                        cx.notify();
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                        let hit = this.stash_hit(ev.position);
                        if hit.is_some() {
                            this.stash.pinned = hit;
                        }
                        this.context_menu = Some(StashContextMenu { x: f32::from(ev.position.x), y: f32::from(ev.position.y), item_idx: hit });
                        cx.notify();
                    }),
                )
                .child(img(pic).w(px(900.0)).h(px(900.0)).max_w_full().max_h_full())
                .into_any_element()
        } else {
            div().size_full().flex().items_center().justify_center().text_color(hex(MUTED)).child("No stash tab picture yet.").into_any_element()
        }
    }

    fn render_context_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.context_menu.as_ref()?;
        let mut col = div()
            .absolute()
            .left(px(menu.x.min(980.0)))
            .top(px(menu.y.min(460.0)))
            .w(px(230.0))
            .bg(hex(PANEL))
            .border_1()
            .border_color(hex(GOLD))
            .rounded(px(5.0))
            .p(px(6.0))
            .flex()
            .flex_col()
            .gap(px(3.0));

        let item_btn = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .w_full()
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(3.0))
                .bg(hex(PANEL))
                .hover(|s| s.bg(hex(FIELD)))
                .cursor_pointer()
                .text_size(px(12.0))
                .text_color(hex(TEXT))
                .child(label)
        };

        if let Some(idx) = menu.item_idx
            && let Some(d) = self.stash.items.get(idx)
        {
            let text_c = d.item.text.clone();
            let title_c = d.item.title.clone();
            col = col
                .child(div().px(px(6.0)).text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(hex(rarity_color(&d.item.rarity))).child(d.item.title.clone()))
                .child(section_head("Price"))
                .child(item_btn("cm-again", "Search again").on_click(cx.listener(move |this, _, _, cx| {
                    this.context_menu = None;
                    this.stash.price_one(text_c.clone(), None, true, false);
                    cx.notify();
                })))
                .child(item_btn("cm-mods", "Compare by modifiers...").on_click(cx.listener(move |this, _, _, cx| {
                    this.context_menu = None;
                    if let Some(it) = this.stash.items.get(idx).cloned() {
                        let choices = this.stash.choices_for_text(&it.item.text);
                        if !choices.is_empty() {
                            this.dialog = Some(ActiveDialog::Mods { title: title_c.clone(), item_text: it.item.text, choices });
                        }
                    }
                    cx.notify();
                })))
                .child(item_btn("cm-web", "Open on trade site").on_click(cx.listener(move |this, _, _, cx| {
                    this.context_menu = None;
                    if let Some(it) = this.stash.items.get(idx).cloned() {
                        this.stash.open_trade_page(&it.item.text, None);
                    }
                    cx.notify();
                })))
                .child(item_btn("cm-copy", "Copy price note").on_click(cx.listener(move |this, _, _, cx| {
                    this.context_menu = None;
                    this.stash.copy_price_note(idx);
                    cx.notify();
                })))
                .child(item_btn("cm-plan", "Plan crafting").on_click(cx.listener(move |this, _, _, cx| {
                    this.context_menu = None;
                    this.stash.start_craft_plan(idx);
                    cx.notify();
                })))
                .child(section_head("Take off the tab"))
                .child(item_btn("cm-salv", "Salvaged").on_click(cx.listener(move |this, _, _, cx| {
                    this.context_menu = None;
                    this.stash.take_off_tab(idx, "salvaged");
                    cx.notify();
                })))
                .child(item_btn("cm-dis", "Disenchanted").on_click(cx.listener(move |this, _, _, cx| {
                    this.context_menu = None;
                    this.stash.take_off_tab(idx, "disenchanted");
                    cx.notify();
                })))
                .child(item_btn("cm-rem", "Moved or used").on_click(cx.listener(move |this, _, _, cx| {
                    this.context_menu = None;
                    this.stash.take_off_tab(idx, "removed");
                    cx.notify();
                })));
        } else {
            let opts = stash_jobs::options(&options_path(&self.stash.data_dir));
            col = col
                .child(section_head("This tab"))
                .child(item_btn("cm-price", "Price this tab").on_click(cx.listener(|this, _, _, cx| {
                    this.context_menu = None;
                    this.stash.start_price_tab();
                    cx.notify();
                })))
                .child(item_btn("cm-coll", "Collect it again").on_click(cx.listener(|this, _, _, cx| {
                    this.context_menu = None;
                    this.stash.toggle_collect();
                    cx.notify();
                })))
                .child(section_head("Pricing options"))
                .child(item_btn("cm-opt-craft", if opts.craft { "[x] Check crafting first" } else { "[ ] Check crafting first" }).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.context_menu = None;
                        let mut m = Map::new();
                        m.insert("craft".into(), json!(!opts.craft));
                        let _ = stash_jobs::remember(&options_path(&this.stash.data_dir), &m);
                        cx.notify();
                    },
                )))
                .child(item_btn("cm-opt-hist", if opts.reuse_history { "[x] Use learned prices" } else { "[ ] Use learned prices" }).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.context_menu = None;
                        let mut m = Map::new();
                        m.insert("reuse_history".into(), json!(!opts.reuse_history));
                        let _ = stash_jobs::remember(&options_path(&this.stash.data_dir), &m);
                        cx.notify();
                    },
                )));
        }

        if !self.stash.taken_off.is_empty() {
            col = col.child(item_btn("cm-back", "Bring back last taken off").on_click(cx.listener(|this, _, _, cx| {
                this.context_menu = None;
                this.stash.bring_back();
                cx.notify();
            })));
        }
        Some(col.into_any_element())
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

    fn exp_local_pos(&self, pos: gpui::Point<gpui::Pixels>) -> (f64, f64) {
        let side_w = if self.narrow { NARROW } else { WIDE };
        let top_h = 84.0;
        ((f32::from(pos.x) - side_w - 8.0).max(0.0) as f64, (f32::from(pos.y) - top_h).max(0.0) as f64)
    }

    fn render_expedition(&self, cx: &mut Context<Self>) -> AnyElement {
        let has_marks = self.expedition.marks.is_some();
        let next_pct = |v: u8| match v {
            0 => 25,
            1..=25 => 50,
            26..=50 => 75,
            51..=75 => 100,
            _ => 0,
        };
        let bar = div()
            .w_full()
            .px(px(10.0))
            .py(px(8.0))
            .bg(hex(PANEL))
            .border_b_1()
            .border_color(hex(EDGE))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.0))
                    .child(render_button_visual("Copied screenshot", false, false, true).id("exp-paste").on_click(cx.listener(|this, _, _, cx| {
                        this.expedition.paste_clipboard();
                        cx.notify();
                    })))
                    .child(render_button_visual("Open file", false, false, true).id("exp-open").on_click(cx.listener(|_this, _, _, cx| {
                        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
                            files: true,
                            directories: false,
                            multiple: false,
                            prompt: Some("Screenshot with the map overlay open".into()),
                        });
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(paths))) = rx.await
                                && let Some(path) = paths.first()
                            {
                                let path = path.clone();
                                let _ = this.update(cx, |win, cx| {
                                    win.expedition.open_file(&path);
                                    cx.notify();
                                });
                            }
                        })
                        .detach();
                    })))
                    .child(render_button_visual("Keep out of walls", false, self.expedition.use_walls, true).id("exp-walls").on_click(cx.listener(|this, _, _, cx| {
                        this.expedition.toggle_walls(!this.expedition.use_walls);
                        cx.notify();
                    })))
                    .child(render_button_visual("Plan", true, false, has_marks).id("exp-plan").on_click(cx.listener(|this, _, _, cx| {
                        this.expedition.start_plan(vec![]);
                        cx.notify();
                    })))
                    .child(render_button_visual("Undo", false, false, has_marks).id("exp-undo").on_click(cx.listener(|this, _, _, cx| {
                        this.expedition.undo();
                        cx.notify();
                    })))
                    .child(render_button_visual("Clear marks", false, false, has_marks).id("exp-clear").on_click(cx.listener(|this, _, _, cx| {
                        this.expedition.clear_marks();
                        cx.notify();
                    })))
                    .child(
                        render_button_visual(if self.expedition.over_on { "Hide from the game" } else { "On the game's map" }, false, self.expedition.over_on, true)
                            .id("exp-over")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.expedition.toggle_on_game();
                                cx.notify();
                            })),
                    )
                    .child(div().text_size(px(12.0)).text_color(hex(MUTED)).child(format!("Explosives: {}", self.expedition.count)))
                    .child(render_button_visual("-", false, false, self.expedition.count > 1).id("exp-cdec").on_click(cx.listener(|this, _, _, cx| {
                        this.expedition.count = this.expedition.count.saturating_sub(1).max(1);
                        cx.notify();
                    })))
                    .child(render_button_visual("+", false, false, self.expedition.count < 40).id("exp-cinc").on_click(cx.listener(|this, _, _, cx| {
                        this.expedition.count = (this.expedition.count + 1).min(40);
                        cx.notify();
                    })))
                    .child(
                        render_button_visual(&format!("Lines {}%", self.expedition.shown.lines), false, self.expedition.shown.lines > 0, true)
                            .id("exp-sl-lines")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let next = next_pct(this.expedition.shown.lines);
                                this.expedition.fade("lines", next);
                                cx.notify();
                            })),
                    )
                    .child(
                        render_button_visual(&format!("Numbers {}%", self.expedition.shown.numbers), false, self.expedition.shown.numbers > 0, true)
                            .id("exp-sl-num")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let next = next_pct(this.expedition.shown.numbers);
                                this.expedition.fade("numbers", next);
                                cx.notify();
                            })),
                    )
                    .child(
                        render_button_visual(&format!("Frames {}%", self.expedition.shown.frames), false, self.expedition.shown.frames > 0, true)
                            .id("exp-sl-fr")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let next = next_pct(this.expedition.shown.frames);
                                this.expedition.fade("frames", next);
                                cx.notify();
                            })),
                    ),
            )
            .child(self.expedition.bar.render());

        let body: AnyElement = if let Some(pic) = self.expedition.rendered.clone() {
            div()
                .id("exp-map-canvas")
                .flex_1()
                .w_full()
                .p(px(8.0))
                .cursor_crosshair()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, ev: &MouseDownEvent, _, _| {
                        let (lx, ly) = this.exp_local_pos(ev.position);
                        let (mx, my) = this.expedition.on_map(lx, ly);
                        this.exp_drag = Some(ExpDrag { button: MouseButton::Left, from_x: lx, from_y: ly, map_x: mx, map_y: my, shift: ev.modifiers.shift });
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, ev: &MouseDownEvent, _, _| {
                        let (lx, ly) = this.exp_local_pos(ev.position);
                        let (mx, my) = this.expedition.on_map(lx, ly);
                        this.exp_drag = Some(ExpDrag { button: MouseButton::Right, from_x: lx, from_y: ly, map_x: mx, map_y: my, shift: false });
                    }),
                )
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(|this, ev: &MouseDownEvent, _, _| {
                        let (lx, ly) = this.exp_local_pos(ev.position);
                        let (mx, my) = this.expedition.on_map(lx, ly);
                        this.exp_drag = Some(ExpDrag { button: MouseButton::Middle, from_x: lx, from_y: ly, map_x: mx, map_y: my, shift: false });
                    }),
                )
                .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                    if let Some(drag) = this.exp_drag
                        && drag.button == MouseButton::Middle
                    {
                        let (lx, ly) = this.exp_local_pos(ev.position);
                        let now = this.expedition.on_map(lx, ly);
                        this.expedition.move_view(drag.map_x - now.0, drag.map_y - now.1);
                        cx.notify();
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, ev: &MouseUpEvent, _, cx| {
                        if let Some(drag) = this.exp_drag.take() {
                            let (lx, ly) = this.exp_local_pos(ev.position);
                            let far = (lx - drag.from_x).abs().max((ly - drag.from_y).abs()) >= DRAG;
                            let r = if far { this.expedition.pulled((drag.map_x, drag.map_y), lx, ly) } else { 0.0 };
                            this.expedition.mark(drag.map_x, drag.map_y, r, true, drag.shift);
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_up(
                    MouseButton::Right,
                    cx.listener(|this, ev: &MouseUpEvent, _, cx| {
                        if let Some(drag) = this.exp_drag.take() {
                            let (lx, ly) = this.exp_local_pos(ev.position);
                            let far = (lx - drag.from_x).abs().max((ly - drag.from_y).abs()) >= DRAG;
                            let r = if far { this.expedition.pulled((drag.map_x, drag.map_y), lx, ly) } else { 0.0 };
                            this.expedition.mark(drag.map_x, drag.map_y, r, false, false);
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_up(
                    MouseButton::Middle,
                    cx.listener(|this, _, _, _| {
                        this.exp_drag = None;
                    }),
                )
                .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                    let (lx, ly) = this.exp_local_pos(ev.position);
                    let dy = match ev.delta {
                        ScrollDelta::Lines(pt) => pt.y,
                        ScrollDelta::Pixels(pt) => f32::from(pt.y),
                    };
                    if dy.abs() > 0.0 {
                        this.expedition.zoom(lx, ly, dy > 0.0);
                        cx.notify();
                    }
                }))
                .child(img(pic).max_w_full().max_h_full())
                .into_any_element()
        } else {
            div()
                .flex_1()
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .child(div().text_size(px(18.0)).font_weight(FontWeight::SEMIBOLD).text_color(hex(GOLD)).child("Plan where the explosives go"))
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(hex(MUTED))
                        .child("Open the map overlay in the game, press PrintScreen, then click Use the copied screenshot (Ctrl+V)."),
                )
                .child(render_button_visual("Use the copied screenshot", true, false, true).id("exp-paste-hero").on_click(cx.listener(|this, _, _, cx| {
                    this.expedition.paste_clipboard();
                    cx.notify();
                })))
                .into_any_element()
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(bar)
            .child(body)
            .child(div().px(px(12.0)).py(px(5.0)).bg(hex(SIDE)).border_t_1().border_color(hex(EDGE)).text_size(px(11.5)).text_color(hex(MUTED)).child(EXP_HINT))
            .into_any_element()
    }

    fn render_wealth(&self, _cx: &mut Context<Self>) -> AnyElement {
        div()
            .size_full()
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(div().text_size(px(16.0)).font_weight(FontWeight::SEMIBOLD).text_color(hex(GOLD)).child("Wealth over time"))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(20.0))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .text_color(hex(GOLD))
                            .child(format!("Listed now: {}", money(Some(self.wealth.current_listed), &self.wealth.rates, false))),
                    )
                    .child(
                        div()
                            .text_size(px(13.5))
                            .text_color(hex(GOOD))
                            .child(format!("Cumulative sold: {}", money(Some(self.wealth.total_sold), &self.wealth.rates, false))),
                    ),
            )
            .child(self.wealth.render_chart())
            .into_any_element()
    }

    fn render_sales(&self, cx: &mut Context<Self>) -> AnyElement {
        let logged_in = self.sales.session.logged_in();
        let bar = div()
            .w_full()
            .px(px(14.0))
            .py(px(10.0))
            .bg(hex(PANEL))
            .border_b_1()
            .border_color(hex(EDGE))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .when(!logged_in, |el| {
                el.child(render_button_visual("Log in", true, false, true).id("sales-login").on_click(cx.listener(|this, _, _, cx| {
                    this.start_sales_login();
                    cx.notify();
                })))
            })
            .when(logged_in, |el| {
                el.child(render_button_visual("Read sales now", true, false, !self.sales.session.busy).id("sales-read").on_click(cx.listener(|this, _, _, cx| {
                    this.start_sales_fetch();
                    cx.notify();
                })))
                .child(render_button_visual("Log out", false, false, true).id("sales-logout").on_click(cx.listener(|this, _, _, cx| {
                    let dir = this.home.join("data").join("site_session");
                    this.sales.session.logout(&dir);
                    cx.notify();
                })))
            })
            .child(render_button_visual("Refresh", false, false, true).id("sales-refresh").on_click(cx.listener(|this, _, _, cx| {
                this.sales.refresh(&this.stash);
                cx.notify();
            })))
            .when(!self.sales.session.words.is_empty(), |el| el.child(div().text_size(px(12.0)).text_color(hex(GOLD)).child(self.sales.session.words.clone())));

        let mut rows = div().flex().flex_col().gap(px(4.0));
        for (title, state, amt) in &self.sales.sold_rows {
            rows = rows.child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(4.0))
                    .bg(hex(PANEL))
                    .rounded(px(4.0))
                    .flex()
                    .flex_row()
                    .justify_between()
                    .child(div().text_size(px(12.5)).text_color(hex(TEXT)).child(title.clone()))
                    .child(div().text_size(px(12.0)).text_color(hex(MUTED)).child(format!("{state}  |  {amt}"))),
            );
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(bar)
            .child(
                div()
                    .id("sales-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .p(px(14.0))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .p(px(10.0))
                            .bg(hex(PANEL))
                            .border_1()
                            .border_color(hex(EDGE))
                            .rounded(px(4.0))
                            .text_size(px(12.5))
                            .text_color(hex(TEXT))
                            .child(self.sales.report_text.clone()),
                    )
                    .child(rows),
            )
            .into_any_element()
    }

    fn render_waystones(&self, cx: &mut Context<Self>) -> AnyElement {
        let words = self.waystones.search_words();
        let over = words.len() > LIMIT;
        let top = div()
            .w_full()
            .p(px(12.0))
            .bg(hex(PANEL))
            .border_b_1()
            .border_color(hex(EDGE))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .w_full()
                    .p(px(8.0))
                    .bg(hex(BACK))
                    .border_1()
                    .border_color(hex(if over { BAD } else { EDGE }))
                    .rounded(px(4.0))
                    .text_size(px(12.5))
                    .text_color(hex(if words.is_empty() { MUTED } else { TEXT }))
                    .child(if words.is_empty() { "(select filters below to build the stash search regex)".into() } else { words.clone() }),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().text_size(px(12.0)).text_color(hex(if over { BAD } else { MUTED })).child(format!("{} / {LIMIT} chars", words.len())))
                    .child(render_button_visual("Copy", true, false, !words.is_empty() && !over).id("ws-copy").on_click(cx.listener(|this, _, _, cx| {
                        this.waystones.copy_words();
                        cx.notify();
                    })))
                    .child(render_button_visual("Auto-copy", false, self.waystones.auto_copy, true).id("ws-auto").on_click(cx.listener(|this, _, _, cx| {
                        this.waystones.auto_copy = !this.waystones.auto_copy;
                        this.waystones.on_changed();
                        cx.notify();
                    })))
                    .child(render_button_visual("Open on trade site", false, false, true).id("ws-trade").on_click(cx.listener(|this, _, _, _cx| {
                        let (url, _) = this.waystones.trade_url(&this.stash.settings.league);
                        overlay::open_url(&url);
                    })))
                    .child(render_button_visual("Reset", false, false, true).id("ws-reset").on_click(cx.listener(|this, _, _, cx| {
                        this.waystones.reset();
                        cx.notify();
                    }))),
            );

        let mut rarities = div().flex().flex_row().flex_wrap().gap(px(6.0)).items_center().child(div().text_size(px(12.0)).text_color(hex(MUTED)).child("Rarity:"));
        for r in RARITIES {
            let active = self.waystones.current.rarity.iter().any(|x| x == r);
            rarities = rarities.child(render_button_visual(r, false, active, true).id(gpui::SharedString::from(format!("ws-rar-{r}"))).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.waystones.toggle_rarity(r);
                    cx.notify();
                },
            )));
        }

        let num_field = |id: &'static str, cur_val: u32, focus_kind: TextFieldFocus, active: bool, buf: &str, cx: &mut Context<Self>| {
            let shown = if active { buf.to_owned() } else { cur_val.to_string() };
            div()
                .id(id)
                .w(px(52.0))
                .cursor_text()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.focused_field = focus_kind.clone();
                    this.num_edit_buf = if cur_val == 0 { String::new() } else { cur_val.to_string() };
                    cx.notify();
                }))
                .child(text_box(&shown, active, "0"))
        };

        let mut totals_row = div().flex().flex_row().flex_wrap().gap(px(8.0));
        for t in TOTALS {
            let cur = self.waystones.current.totals.get(t.key).copied().unwrap_or(0);
            let key = t.key;
            let active = self.focused_field == TextFieldFocus::WaystoneTotal(key);
            let shown = if active {
                self.num_edit_buf.clone()
            } else if cur > 0 {
                cur.to_string()
            } else {
                String::new()
            };
            totals_row = totals_row.child(
                div().flex().flex_row().items_center().gap(px(4.0)).child(div().text_size(px(11.5)).text_color(hex(MUTED)).child(t.name)).child(
                    div()
                        .id(gpui::SharedString::from(format!("ws-tot-{key}")))
                        .w(px(54.0))
                        .cursor_text()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.focused_field = TextFieldFocus::WaystoneTotal(key);
                            this.num_edit_buf = if cur == 0 { String::new() } else { cur.to_string() };
                            cx.notify();
                        }))
                        .child(text_box(&shown, active, "0")),
                ),
            );
        }

        let mut mods_list = div().flex().flex_col().gap(px(4.0));
        for idx in self.waystones.filtered_mods().into_iter().take(60) {
            let m = &self.waystones.known.mods[idx];
            let id = m.id.clone();
            let id_a = id.clone();
            let id_r = id.clone();
            let want_roll = self.waystones.current.want.iter().find(|(x, _)| x == &id).map(|(_, r)| *r);
            let avoid_roll = self.waystones.current.avoid.iter().find(|(x, _)| x == &id).map(|(_, r)| *r);
            let active_roll = want_roll.or(avoid_roll);
            let roll_focused = self.focused_field == TextFieldFocus::WaystoneModRoll(id.clone());
            let line = m.lines.first().cloned().unwrap_or_else(|| m.name.clone());
            mods_list = mods_list.child(
                div()
                    .w_full()
                    .px(px(8.0))
                    .py(px(4.0))
                    .bg(hex(PANEL))
                    .rounded(px(4.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(div().flex_1().text_size(px(12.0)).text_color(hex(TEXT)).child(line))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .when_some(active_roll.filter(|_| m.range.is_some()), |el, cur_r| {
                                let shown = if roll_focused {
                                    self.num_edit_buf.clone()
                                } else if cur_r > 0 {
                                    cur_r.to_string()
                                } else {
                                    String::new()
                                };
                                el.child(
                                    div()
                                        .id(gpui::SharedString::from(format!("ws-mr-{idx}")))
                                        .w(px(54.0))
                                        .cursor_text()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.focused_field = TextFieldFocus::WaystoneModRoll(id_r.clone());
                                            this.num_edit_buf = if cur_r == 0 { String::new() } else { cur_r.to_string() };
                                            cx.notify();
                                        }))
                                        .child(text_box(&shown, roll_focused, "min")),
                                )
                            })
                            .child(render_button_visual("Want", false, want_roll.is_some(), true).id(gpui::SharedString::from(format!("ws-w-{idx}"))).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.waystones.toggle_want(&id, 0);
                                    cx.notify();
                                }),
                            ))
                            .child(render_button_visual("Avoid", false, avoid_roll.is_some(), true).id(gpui::SharedString::from(format!("ws-a-{idx}"))).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.waystones.toggle_avoid(&id_a, 0);
                                    cx.notify();
                                }),
                            )),
                    ),
            );
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(top)
            .child(
                div()
                    .id("waystones-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .p(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(rarities)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.0))
                            .child(div().text_size(px(12.0)).text_color(hex(MUTED)).child("Tier:"))
                            .child(num_field(
                                "ws-tl",
                                self.waystones.current.tier_low,
                                TextFieldFocus::WaystoneTierLow,
                                self.focused_field == TextFieldFocus::WaystoneTierLow,
                                &self.num_edit_buf,
                                cx,
                            ))
                            .child(div().text_size(px(12.0)).text_color(hex(MUTED)).child("-"))
                            .child(num_field(
                                "ws-th",
                                self.waystones.current.tier_high,
                                TextFieldFocus::WaystoneTierHigh,
                                self.focused_field == TextFieldFocus::WaystoneTierHigh,
                                &self.num_edit_buf,
                                cx,
                            ))
                            .child(div().text_size(px(12.0)).text_color(hex(MUTED)).child("Revives:"))
                            .child(num_field(
                                "ws-rl",
                                self.waystones.current.revives_low,
                                TextFieldFocus::WaystoneRevLow,
                                self.focused_field == TextFieldFocus::WaystoneRevLow,
                                &self.num_edit_buf,
                                cx,
                            ))
                            .child(div().text_size(px(12.0)).text_color(hex(MUTED)).child("-"))
                            .child(num_field(
                                "ws-rh",
                                self.waystones.current.revives_high,
                                TextFieldFocus::WaystoneRevHigh,
                                self.focused_field == TextFieldFocus::WaystoneRevHigh,
                                &self.num_edit_buf,
                                cx,
                            ))
                            .child(
                                render_button_visual(
                                    match self.waystones.current.corrupted {
                                        None => "Corrupted: any",
                                        Some(true) => "Corrupted: yes",
                                        Some(false) => "Corrupted: no",
                                    },
                                    false,
                                    self.waystones.current.corrupted.is_some(),
                                    true,
                                )
                                .id("ws-corr")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.waystones.current.corrupted = match this.waystones.current.corrupted {
                                        None => Some(true),
                                        Some(true) => Some(false),
                                        Some(false) => None,
                                    };
                                    this.waystones.on_changed();
                                    cx.notify();
                                })),
                            )
                            .child(render_button_visual("Delirious", false, self.waystones.current.delirious, true).id("ws-delir").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.waystones.current.delirious = !this.waystones.current.delirious;
                                    this.waystones.on_changed();
                                    cx.notify();
                                },
                            )))
                            .child(render_button_visual("All wanted", false, self.waystones.current.all, true).id("ws-all").on_click(cx.listener(|this, _, _, cx| {
                                this.waystones.current.all = !this.waystones.current.all;
                                this.waystones.on_changed();
                                cx.notify();
                            })))
                            .child(render_button_visual("Round to 10s", false, self.waystones.current.tens, true).id("ws-tens").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.waystones.current.tens = !this.waystones.current.tens;
                                    this.waystones.on_changed();
                                    cx.notify();
                                },
                            ))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .id("ws-prof-name")
                                    .w(px(160.0))
                                    .cursor_text()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.focused_field = TextFieldFocus::WaystoneProfile;
                                        cx.notify();
                                    }))
                                    .child(text_box(&self.waystones.profile_name_input, self.focused_field == TextFieldFocus::WaystoneProfile, "Profile name...")),
                            )
                            .child(render_button_visual("Save profile", false, false, true).id("ws-prof-save").on_click(cx.listener(|this, _, _, cx| {
                                let name = this.waystones.profile_name_input.clone();
                                this.waystones.save_profile(&name);
                                cx.notify();
                            })))
                            .children(self.waystones.profiles.keys().map(|pname| {
                                let active = self.waystones.selected_profile.as_deref() == Some(pname.as_str());
                                let p_load = pname.clone();
                                render_button_visual(pname, false, active, true).id(gpui::SharedString::from(format!("ws-prof-{pname}"))).on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.waystones.load_profile(&p_load);
                                        cx.notify();
                                    },
                                ))
                            }))
                            .when_some(self.waystones.selected_profile.clone(), |el, sel| {
                                el.child(render_button_visual("Delete profile", false, false, true).id("ws-prof-del").on_click(cx.listener(move |this, _, _, cx| {
                                    this.waystones.delete_profile(&sel);
                                    cx.notify();
                                })))
                            }),
                    )
                    .child(totals_row)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .id("ws-mod-filter")
                                    .w(px(260.0))
                                    .cursor_text()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.focused_field = TextFieldFocus::WaystoneFilter;
                                        cx.notify();
                                    }))
                                    .child(text_box(&self.waystones.filter_text, self.focused_field == TextFieldFocus::WaystoneFilter, "Filter waystone modifiers...")),
                            )
                            .child(
                                div()
                                    .id("ws-also")
                                    .w(px(260.0))
                                    .cursor_text()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.focused_field = TextFieldFocus::WaystoneAlso;
                                        cx.notify();
                                    }))
                                    .child(text_box(&self.waystones.current.also, self.focused_field == TextFieldFocus::WaystoneAlso, "Extra custom search words...")),
                            ),
                    )
                    .child(mods_list),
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
                    .child(render_button_visual("Import character now", false, false, self.import_rx.is_none()).id("set-impchar").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.start_character_import();
                            cx.notify();
                        },
                    )))
                    .child(format_settings_status(&self.settings_form.said, self.settings_form.error)),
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content: AnyElement = match self.page.as_str() {
            "todo" => self.render_todo(cx),
            "expedition" => self.render_expedition(cx),
            "wealth" => self.render_wealth(cx),
            "sales" => self.render_sales(cx),
            "waystones" => self.render_waystones(cx),
            "settings" => self.render_settings(cx),
            _ => self.render_stash(cx),
        };
        let status_text = if !self.status_hint.is_empty() { self.status_hint.clone() } else { self.stash.message.clone() };

        div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key))
            .on_key_up(cx.listener(Self::handle_key_up))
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
                    .child(div().flex_1().w_full().overflow_hidden().child(content))
                    .child(
                        div()
                            .w_full()
                            .h(px(24.0))
                            .px(px(10.0))
                            .bg(hex(SIDE))
                            .border_t_1()
                            .border_color(hex(EDGE))
                            .flex()
                            .items_center()
                            .text_size(px(11.5))
                            .text_color(hex(MUTED))
                            .child(status_text),
                    ),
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
