//! Main GPUI desktop window bringing all 7 pages, collapsible sidebar, banners, keyboard shortcuts,
//! status bar, dialogs, and overlays together 1:1 with `poe2/app/window.py`.
use crate::{
    expedition::{EXPEDITION_BUTTONS, ExpeditionState, HINT as EXP_HINT},
    look::{
        BACK, BAD, DONE, EDGE, FIELD, GOLD, GOOD, INK, MUTED, PANEL, SIDE, TEXT, hex, hex_alpha, options_path, pob_install_dir, price_inline, render_button_visual,
        section_head, verdict_color,
    },
    overlay,
    pages::{
        ActiveDialog, SALES_BUTTONS, SETTINGS_BUTTONS, SalesState, SettingsForm, TODO_BUTTONS, ToDoState, WealthState, assistant_command, format_settings_status,
        render_dialog_backdrop, text_box,
    },
    plate::{rarity_color, render_plate},
    stash_state::{LIST_COLUMNS, STASH_BUTTONS, StashState, now_secs},
    waystones::{self, WAYSTONE_BUTTONS, WaystonesState},
};
use gpui::{AnyElement, Context, FocusHandle, FontWeight, KeyDownEvent, Render, Window, div, img, prelude::*, px};
use poe2::{
    config::Settings,
    expedition as exp_core, pob_engine,
    stash_jobs::{self, ALL},
    stash_tab::{SAYS, listed_price, money, unsure},
    waystone::{LIMIT, RARITIES, TOTALS},
};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

pub const WIDE: f32 = 186.0;
pub const NARROW: f32 = 54.0;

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
    DialogAmount,
    DialogInput,
    Setting(&'static str),
}

pub struct AppWindow {
    pub home: PathBuf,
    pub page: String,
    pub narrow: bool,
    pub focus_handle: FocusHandle,
    pub focused_field: TextFieldFocus,
    pub status_hint: String,
    pub pob_installed: bool,
    pub version_banner: Option<(String, String)>,
    pub stash: StashState,
    pub todo: ToDoState,
    pub expedition: ExpeditionState,
    pub wealth: WealthState,
    pub sales: SalesState,
    pub waystones: WaystonesState,
    pub settings_form: SettingsForm,
    pub dialog: Option<ActiveDialog>,
    pub ipc_rx: Option<Receiver<String>>,
}

impl AppWindow {
    pub fn new(settings: Settings, initial_page: String, ipc_rx: Option<Receiver<String>>, cx: &mut Context<Self>) -> Self {
        let home = settings.home.clone();
        let data_dir = home.join("data");
        let opts = stash_jobs::options(&options_path(&data_dir));
        let narrow = opts.extra.get("narrow").and_then(|v| v.as_bool()).unwrap_or(false);
        let pob_installed = pob_engine::installed(&pob_install_dir(&home));
        let stash = StashState::open(settings.clone());
        let mut todo = ToDoState::default();
        todo.refresh(&stash);
        let mut wealth = WealthState::default();
        wealth.refresh(&stash);
        let mut sales = SalesState::open(&data_dir);
        sales.refresh(&stash);
        let waystones = WaystonesState::load(waystones::profile_path(&data_dir));
        let exp_vals = exp_core::parse_values("").unwrap_or_default();
        let expedition = ExpeditionState::new(data_dir.join("expedition"), 15, None, 195.0, 95.0, exp_vals, false);
        let settings_form = SettingsForm::load(home.join("config.json"), data_dir.clone());
        let focus_handle = cx.focus_handle();

        // Start background periodic tick for worker channels, Alt+E polling, Expedition Watch, and IPC.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(40)).await;
                let keep_going = this.update(cx, |win, cx| {
                    let mut dirty = win.stash.tick();
                    dirty |= win.expedition.poll();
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

        // Optional version check (respecting check_version option).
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
            version_banner: None,
            stash,
            todo,
            expedition,
            wealth,
            sales,
            waystones,
            settings_form,
            dialog: None,
            ipc_rx,
        }
    }

    pub fn go(&mut self, target: &str) {
        if !PAGES.iter().any(|(k, ..)| *k == target) {
            return;
        }
        self.page = target.to_owned();
        self.pob_installed = pob_engine::installed(&pob_install_dir(&self.home));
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
        let mut m = serde_json::Map::new();
        m.insert("narrow".into(), serde_json::json!(narrow));
        let _ = stash_jobs::remember(&options_path(&data_dir), &m);
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers.control;

        // Global Ctrl+1..7 page shortcuts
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

        if key == "escape" {
            if self.dialog.is_some() {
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

        // Editable text input dispatch for the currently focused field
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
            TextFieldFocus::None => None,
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
            let btn = div()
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
                }));
            nav = nav.child(btn);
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

        // Action bar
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

        // Filter bar: group chips, search box, List/Picture toggle, Legend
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

        // Tab strip
        let mut strip = div().w_full().px(px(10.0)).py(px(4.0)).bg(hex(SIDE)).border_b_1().border_color(hex(EDGE)).flex().flex_row().items_center().gap(px(4.0));
        for name in &self.stash.tab_names {
            let active = &self.stash.tab == name;
            let tab_id = name.clone();
            let label = if let Some(rest) = name.strip_prefix("public ") { format!("{rest} (public)") } else { name.clone() };
            strip = strip.child(
                div()
                    .id(gpui::SharedString::from(format!("tab-{name}")))
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .bg(hex(if active { PANEL } else { SIDE }))
                    .border_1()
                    .border_color(hex(if active { GOLD } else { EDGE }))
                    .cursor_pointer()
                    .text_size(px(12.0))
                    .text_color(hex(if active { GOLD } else { TEXT }))
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.stash.open_tab(&tab_id);
                        cx.notify();
                    })),
            );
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

        // Main area: List view or Picture view + right detail Card when an item is selected
        let main_view: AnyElement =
            if self.stash.listing_mode || self.stash.tab == ALL || self.stash.tab_render.is_none() { self.render_stash_list(cx) } else { self.render_stash_picture(cx) };

        let detail_panel: Option<AnyElement> = self.stash.current_item().map(|d| {
            let idx = self.stash.pinned.or(self.stash.hovered).unwrap_or(0);
            let rows = self.stash.plate_rows_for(&d.item);
            let worth_str =
                d.item.worth.map_or_else(|| "No price".into(), |w| format!("{}{}", money(Some(w), &self.stash.rates, false), if unsure(&d.item) { "?" } else { "" }));
            let verdict = d.item.verdict.as_deref().unwrap_or("");
            div()
                .w(px(380.0))
                .h_full()
                .bg(hex(PANEL))
                .border_l_1()
                .border_color(hex(EDGE))
                .p(px(10.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(render_plate(&d.item.title, Some(&d.item.class), &d.item.rarity, &rows, 356.0))
                .child(
                    div().flex().flex_row().items_center().justify_between().child(price_inline(&worth_str, &self.stash.icons, 15.0, GOLD, true)).child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(hex(verdict_color(verdict)))
                            .child(SAYS.iter().find(|(k, _)| *k == Some(verdict)).map_or(verdict, |(_, v)| *v).to_owned()),
                    ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(6.0))
                        .child(render_button_visual("Copy price", false, false, d.item.worth.is_some()).id("card-copy").on_click(cx.listener(move |this, _, _, cx| {
                            this.stash.copy_price_note(idx);
                            cx.notify();
                        })))
                        .child(render_button_visual("Search again", false, false, !d.item.unidentified).id("card-again").on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(it) = this.stash.items.get(idx) {
                                this.stash.price_one(it.item.text.clone(), None, true, false);
                                cx.notify();
                            }
                        })))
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
                        .when(!self.stash.taken_off.is_empty(), |el| {
                            el.child(render_button_visual("Bring back", false, false, true).id("card-back").on_click(cx.listener(|this, _, _, cx| {
                                this.stash.bring_back();
                                cx.notify();
                            })))
                        }),
                )
                .into_any_element()
        });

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
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    .child(div().flex_1().h_full().overflow_hidden().child(main_view))
                    .when_some(detail_panel, |el, panel| el.child(panel)),
            )
            .into_any_element()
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

        let mut rows = div().flex().flex_col().w_full();
        for (row_num, idx) in self.stash.shown_indices().into_iter().take(200).enumerate() {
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
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.stash.pinned = Some(idx);
                        cx.notify();
                    })),
            );
        }

        div().size_full().flex().flex_col().child(header).child(div().flex_1().overflow_hidden().child(rows)).into_any_element()
    }

    fn render_stash_picture(&self, _cx: &mut Context<Self>) -> AnyElement {
        if let Some(pic) = self.stash.tab_render.clone() {
            div().size_full().p(px(12.0)).flex().items_center().justify_center().child(img(pic).max_w_full().max_h_full()).into_any_element()
        } else {
            div().size_full().flex().items_center().justify_center().text_color(hex(MUTED)).child("No stash tab picture yet.").into_any_element()
        }
    }

    fn render_todo(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut list = div().flex().flex_col().gap(px(8.0)).p(px(14.0));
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
        div().size_full().flex().flex_col().child(list).into_any_element()
    }

    fn render_expedition(&self, cx: &mut Context<Self>) -> AnyElement {
        let has_marks = self.expedition.marks.is_some();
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
                    .child(div().text_size(px(12.0)).text_color(hex(MUTED)).child(format!("Explosives: {}", self.expedition.count))),
            )
            .child(self.expedition.bar.render());

        let body: AnyElement = if let Some(pic) = self.expedition.rendered.clone() {
            div().flex_1().w_full().p(px(8.0)).flex().items_center().justify_center().child(img(pic).max_w_full().max_h_full()).into_any_element()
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
                el.child(render_button_visual("Log in", true, false, true).id("sales-login").on_click(|_, _, _| {
                    overlay::open_url("https://www.pathofexile.com/login");
                }))
            })
            .when(logged_in, |el| {
                el.child(render_button_visual("Log out", false, false, true).id("sales-logout").on_click(cx.listener(|this, _, _, cx| {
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
                    .flex_1()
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

        let mut rarities = div().flex().flex_row().gap(px(6.0)).items_center().child(div().text_size(px(12.0)).text_color(hex(MUTED)).child("Rarity:"));
        for r in RARITIES {
            let active = self.waystones.current.rarity.iter().any(|x| x == r);
            rarities = rarities.child(render_button_visual(r, false, active, true).id(gpui::SharedString::from(format!("ws-rar-{r}"))).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.waystones.toggle_rarity(r);
                    cx.notify();
                },
            )));
        }

        let mut totals_row = div().flex().flex_row().flex_wrap().gap(px(6.0));
        for t in TOTALS {
            let cur = self.waystones.current.totals.get(t.key).copied().unwrap_or(0);
            let key = t.key;
            totals_row = totals_row.child(
                render_button_visual(&format!("{}: {}+", t.name, cur), false, cur > 0, true).id(gpui::SharedString::from(format!("ws-tot-{key}"))).on_click(cx.listener(
                    move |this, _, _, cx| {
                        let next = match cur {
                            0 => 50,
                            50 => 80,
                            80 => 100,
                            _ => 0,
                        };
                        this.waystones.set_total(key, next);
                        cx.notify();
                    },
                )),
            );
        }

        let mut mods_list = div().flex().flex_col().gap(px(4.0));
        for idx in self.waystones.filtered_mods().into_iter().take(40) {
            let m = &self.waystones.known.mods[idx];
            let id = m.id.clone();
            let id_a = id.clone();
            let is_want = self.waystones.current.want.iter().any(|(x, _)| x == &id);
            let is_avoid = self.waystones.current.avoid.iter().any(|(x, _)| x == &id);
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
                    .child(div().text_size(px(12.0)).text_color(hex(TEXT)).child(line))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(4.0))
                            .child(render_button_visual("Want", false, is_want, true).id(gpui::SharedString::from(format!("ws-w-{idx}"))).on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.waystones.toggle_want(&id, 0);
                                    cx.notify();
                                },
                            )))
                            .child(render_button_visual("Avoid", false, is_avoid, true).id(gpui::SharedString::from(format!("ws-a-{idx}"))).on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.waystones.toggle_avoid(&id_a, 0);
                                    cx.notify();
                                },
                            ))),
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
                    .flex_1()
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
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(hex(MUTED))
                                    .child(format!("Tier: {}-{}", self.waystones.current.tier_low, self.waystones.current.tier_high)),
                            )
                            .child(render_button_visual("T+", false, false, true).id("ws-t-inc").on_click(cx.listener(|this, _, _, cx| {
                                this.waystones.current.tier_low = if this.waystones.current.tier_low >= 16 { 1 } else { this.waystones.current.tier_low + 1 };
                                this.waystones.on_changed();
                                cx.notify();
                            })))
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
                            .id("ws-mod-filter")
                            .w(px(280.0))
                            .cursor_text()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.focused_field = TextFieldFocus::WaystoneFilter;
                                cx.notify();
                            }))
                            .child(text_box(&self.waystones.filter_text, self.focused_field == TextFieldFocus::WaystoneFilter, "Filter waystone modifiers...")),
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
            .size_full()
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
                                cfg.insert("account".into(), serde_json::json!(v));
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
                Some(render_dialog_backdrop(title, div().text_size(px(12.5)).text_color(hex(TEXT)).child(body.clone()).into_any_element(), footer.into_any_element()))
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
