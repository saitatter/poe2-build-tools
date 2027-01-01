// SPDX-License-Identifier: AGPL-3.0-only
use crate::look::{BACK, EDGE, FIELD, FIELD_HOVER, GOLD, GOOD, INK, MUTED, PANEL, TEXT, glyph, hex, pob_install_dir, price_inline, render_icon_button, tooltip_view};
use crate::plate::{item_card, rarity_color};
use crate::scrollbar::{Grip, scrollbar};
use crate::session::Session;
use crate::stash_state::StashState;
use crate::webview;
use crate::webview::WebEvent;
use crate::window::AppWindow;
use exilekit::stash_tab::{self, money};
use exilekit::trade::sales::{self, Ledger};
use exilekit::{items, public_tabs, sold, stash_icons};
use exilekit::{stash_jobs, store, trade::World};
use gpui::{AnyElement, AnyView, Context, FontWeight, ScrollHandle, UniformListScrollHandle, div, img, prelude::*, px, uniform_list};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    mpsc::{self, Receiver},
};

pub const SALES_BUTTONS: &[(&str, &str)] = &[
    ("Log in", "Opens pathofexile.com to sign in for reading your trade site sales history."),
    ("Read sales now", "Checks the trade site sales history once (subject to the 8 per 3 hours limit)."),
    ("Log out", "Signs out of pathofexile.com while keeping all recorded sales."),
    ("Refresh", "Reloads the sales ledger and learned modifier rules."),
];

/// What the list can be narrowed to: (name, state of the rows, what it shows).
const GROUPS: [(&str, &str, &str); 4] = [
    ("All", "", "Everything that was listed or sold, the newest first."),
    ("Sold", "sold", "What you sold, and what it brought."),
    ("Listed", "listed", "What is listed now, and what you ask for it."),
    ("Withdrawn", "withdrawn", "What you took back unsold."),
];
const ROW_HEIGHT: f32 = 50.0;

/// One line of the list.
#[derive(Debug, Clone, Default)]
pub struct SaleLine {
    pub title: String,
    pub rarity: String,
    /// "listed", "sold" or "withdrawn"
    pub state: String,
    /// When it was sold, taken back or last seen.
    pub when: f64,
    pub days: f64,
    pub price: String,
    /// The price it was listed for, when it sold for another.
    pub asked: String,
    /// As the game writes it, for the card.
    pub text: String,
    /// What the trade site sent for it, which names the tiers.
    pub sent: Option<Value>,
    /// The address of its picture.
    pub icon: String,
}

pub struct SalesState {
    pub session: Session,
    pub report_text: String,
    pub lines: Vec<SaleLine>,
    /// The name of the group that is shown.
    pub group: &'static str,
    /// Shows what the sales teach in place of the list.
    pub lessons: bool,
    /// {address: file} of the pictures that are on this computer.
    pub pictures: HashMap<String, PathBuf>,
    asked_for: HashSet<String>,
    arriving: Option<Receiver<(String, PathBuf)>>,
    scroll: UniformListScrollHandle,
    text_scroll: ScrollHandle,
    grip: Grip,
}

impl SalesState {
    pub fn open(data_dir: &Path) -> Self {
        SalesState {
            session: Session::open(data_dir.join("sales_history"), data_dir.join("sales_history_last")),
            report_text: String::new(),
            lines: vec![],
            group: GROUPS[0].0,
            lessons: false,
            pictures: HashMap::new(),
            asked_for: HashSet::new(),
            arriving: None,
            scroll: UniformListScrollHandle::new(),
            text_scroll: ScrollHandle::new(),
            grip: Grip::default(),
        }
    }

    pub fn refresh(&mut self, stash: &StashState) {
        self.lines.clear();
        let pob_dir = pob_install_dir(&stash.settings.home);
        if let Ok(ledger) = Ledger::new(&stash.data_dir, &stash.settings.league, &pob_dir, Arc::new(World)) {
            let report = ledger.report();
            let learned = ledger.learned();
            self.report_text = if learned.is_empty() { report } else { format!("{report}\n\n{learned}") };
            let (now, art) = (store::now(), sales::pictures(&stash.data_dir));
            self.lines = ledger.rows.iter().map(|row| sale_line(row, &stash.rates, &art, now)).collect();
            self.lines.sort_by(|a, b| b.when.total_cmp(&a.when));
            self.fetch_pictures(stash.icons_dir.join("items"));
        } else {
            self.report_text = "No sales recorded yet.".into();
        }
    }

    /// The places in lines of what the chosen group shows.
    pub fn shown(&self) -> Vec<usize> {
        let state = GROUPS.iter().find(|group| group.0 == self.group).map_or("", |group| group.1);
        (0..self.lines.len()).filter(|&n| state.is_empty() || self.lines[n].state == state).collect()
    }

    /// Gets the pictures in the background: from the disk, or once from the site that the trade site takes them from.
    fn fetch_pictures(&mut self, folder: PathBuf) {
        let wanted: Vec<String> = self.lines.iter().map(|line| line.icon.clone()).filter(|icon| !icon.is_empty() && self.asked_for.insert(icon.clone())).collect();
        if wanted.is_empty() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.arriving = Some(rx);
        let _ = std::thread::Builder::new().name("sales-pictures".into()).spawn(move || {
            for address in wanted {
                if let Some(path) = stash_icons::item_picture(&address, &folder, &stash_icons::download)
                    && tx.send((address, path)).is_err()
                {
                    return;
                }
            }
        });
    }

    /// Takes the pictures that arrived. Returns whether there are new ones.
    pub fn poll_pictures(&mut self) -> bool {
        let before = self.pictures.len();
        if let Some(rx) = &self.arriving {
            self.pictures.extend(rx.try_iter());
        }
        self.pictures.len() != before
    }

    pub fn about_line(&self, now: f64) -> String {
        let mut parts = vec![if self.session.logged_in() {
            "Sales are recorded on their own".to_owned()
        } else {
            "Sales are not read from the trade site: the app is not logged in".to_owned()
        }];
        if let Some(last) = self.session.last() {
            parts.push(format!("last read {}", stash_tab::age((now - last).max(0.0))));
        }
        if !self.session.words.is_empty() {
            parts.push(self.session.words.clone());
        }
        parts.join(" | ")
    }
}

fn sale_line(row: &sales::Row, rates: &crate::look::Rates, art: &HashMap<String, String>, now: f64) -> SaleLine {
    let text = row.words();
    let item = items::parse(&text);
    let sent = row.more.get("item").filter(|sent| sent.is_object()).cloned();
    let icon = sent.as_ref().and_then(|sent| sent["icon"].as_str().map(str::to_owned));
    // the name of a magic item has its base inside
    let icon = icon.or_else(|| {
        art.get(&item.base).or_else(|| art.iter().filter(|(base, _)| item.base.contains(*base)).max_by_key(|(base, _)| base.len()).map(|(_, icon)| icon)).cloned()
    });
    let words = |price: Option<f64>| price.map_or_else(String::new, |price| money(Some(price), rates, false));
    let when = row.ended.unwrap_or(row.seen);
    SaleLine {
        title: item.title,
        rarity: item.rarity,
        state: row.state.clone(),
        when,
        days: ((if row.state == "listed" { now } else { when }) - row.since).max(0.0) / 86400.0,
        price: words(row.got.or(row.asked)),
        asked: if row.got.is_some() && row.asked.is_some() && row.got != row.asked { words(row.asked) } else { String::new() },
        text,
        sent,
        icon: icon.unwrap_or_default(),
    }
}

impl AppWindow {
    pub(crate) fn poll_web_events(&mut self) -> bool {
        let mut dirty = self.sales.poll_pictures();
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
                    let now = store::now();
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
                            Arc::new(World),
                        ) {
                            Ok(rec) => {
                                self.sales.session.words = if rec.new.is_empty() { "no new sales".into() } else { format!("{} new sale(s) recorded", rec.new.len()) };
                                if self.page == "sales" {
                                    self.sales.refresh(&self.stash);
                                }
                            }
                            Err(err) => {
                                self.sales.session.words = format!("recording sales failed: {err}");
                            }
                        }
                    }
                }
            }
        }
        if self.sales.session.is_due(store::now()) {
            self.start_sales_fetch();
            dirty = true;
        }
        dirty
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
        let now = store::now();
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

    pub(crate) fn render_sales(&self, cx: &mut Context<Self>) -> AnyElement {
        let logged_in = self.sales.session.logged_in();
        let about = self.sales.about_line(store::now());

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
            .child(self.render_sales_groups(cx))
            .child(if self.sales.lessons { self.render_sales_lessons() } else { self.render_sales_list(cx) })
            .into_any_element()
    }

    fn render_sales_groups(&self, cx: &mut Context<Self>) -> AnyElement {
        let chip = |id: &'static str, words: String, active: bool| {
            div()
                .id(id)
                .px(px(10.0))
                .py(px(4.0))
                .rounded(px(12.0))
                .bg(hex(if active { GOLD } else { FIELD }))
                .hover(move |style| style.bg(hex(if active { GOLD } else { FIELD_HOVER })))
                .cursor_pointer()
                .text_size(px(12.5))
                .text_color(hex(if active { INK } else { TEXT }))
                .child(words)
        };
        let mut chips = div().flex().flex_row().flex_wrap().gap(px(5.0));
        for (name, state, help) in GROUPS {
            let count = self.sales.lines.iter().filter(|line| state.is_empty() || line.state == state).count();
            let active = !self.sales.lessons && self.sales.group == name;
            chips = chips.child(chip(name, format!("{name}  {count}"), active).tooltip(move |_, cx| tooltip_view(name, help, "", cx)).on_click(cx.listener(
                move |this, _, _, cx| {
                    (this.sales.group, this.sales.lessons) = (name, false);
                    this.sales.scroll = UniformListScrollHandle::new();
                    cx.notify();
                },
            )));
        }
        let lessons = chip("sales-lessons", "What they teach".into(), self.sales.lessons);
        chips
            .child(lessons.tooltip(|_, cx| tooltip_view("What they teach", "How good the estimates were, and which modifiers sold for more.", "", cx)).on_click(
                cx.listener(|this, _, _, cx| {
                    this.sales.lessons = true;
                    cx.notify();
                }),
            ))
            .into_any_element()
    }

    fn render_sales_lessons(&self) -> AnyElement {
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(hex(PANEL))
            .child(
                div()
                    .id("sales-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.sales.text_scroll)
                    .p(px(12.0))
                    .font_family("Consolas")
                    .text_size(px(12.5))
                    .text_color(hex(TEXT))
                    .child(self.sales.report_text.clone()),
            )
            .child(scrollbar(&self.sales.text_scroll, &self.sales.grip))
            .into_any_element()
    }

    fn render_sales_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let shown = self.sales.shown();
        let frame = div().relative().flex_1().min_h_0().w_full().bg(hex(PANEL)).border_1().border_color(hex(EDGE)).rounded(px(4.0)).overflow_hidden();
        if shown.is_empty() {
            return frame.flex().items_center().justify_center().text_size(px(13.0)).text_color(hex(MUTED)).child("Nothing recorded here yet.").into_any_element();
        }
        let bar = self.sales.scroll.0.borrow().base_handle.clone();
        let count = shown.len();
        frame
            .child(
                uniform_list(
                    "sales-list",
                    count,
                    cx.processor(move |this, range: Range<usize>, _, cx| range.filter_map(|n| this.render_sale(n, *shown.get(n)?, cx)).collect::<Vec<_>>()),
                )
                .track_scroll(&self.sales.scroll)
                .size_full(),
            )
            .child(scrollbar(&bar, &self.sales.grip))
            .into_any_element()
    }

    fn render_sale(&self, number: usize, at: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let line = self.sales.lines.get(at)?;
        let (word, color) = match line.state.as_str() {
            "sold" => ("Sold", GOOD),
            "listed" => ("Listed", GOLD),
            _ => ("Withdrawn", MUTED),
        };
        let time = format!("{word} {}", stash_tab::age((store::now() - line.when).max(0.0)));
        let time = if line.state == "listed" { format!("Listed for {:.0} days", line.days) } else { time };
        let picture = match self.sales.pictures.get(&line.icon) {
            Some(path) => img(path.clone()).max_w_full().max_h_full().object_fit(gpui::ObjectFit::Contain).into_any_element(),
            None => glyph("listed", 18.0, MUTED),
        };
        let window = cx.entity().downgrade();
        Some(
            div()
                .id(("sale", at))
                .w_full()
                .h(px(ROW_HEIGHT))
                .pl(px(10.0))
                .pr(px(22.0))
                .bg(hex(if number.is_multiple_of(2) { PANEL } else { BACK }))
                .hover(|style| style.bg(hex(FIELD)))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(div().flex_shrink_0().w(px(42.0)).h(px(42.0)).flex().items_center().justify_center().child(picture))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(div().truncate().text_size(px(13.5)).text_color(hex(rarity_color(&line.rarity))).child(line.title.clone()))
                        .child(div().text_size(px(11.5)).text_color(hex(MUTED)).child(time)),
                )
                .when(!line.asked.is_empty(), |el| {
                    el.child(div().flex().flex_row().items_center().gap(px(4.0)).text_size(px(11.5)).text_color(hex(MUTED)).child("asked").child(price_inline(
                        &line.asked,
                        &self.stash.icons,
                        11.5,
                        MUTED,
                        false,
                    )))
                })
                .child(div().w(px(120.0)).flex().justify_end().child(price_inline(&line.price, &self.stash.icons, 13.5, TEXT, true)))
                .child(div().w(px(74.0)).flex().justify_end().text_size(px(12.0)).text_color(hex(color)).child(word))
                .tooltip(move |_, cx| window.update(cx, |this, cx| this.sale_card(at, cx)).unwrap_or_else(|_| tooltip_view("", "", "", cx)))
                .into_any_element(),
        )
    }

    /// The card of an item of the list, as the stash shows it.
    fn sale_card(&self, at: usize, cx: &mut Context<Self>) -> AnyView {
        let Some(line) = self.sales.lines.get(at).cloned() else { return tooltip_view("", "", "", cx) };
        let (pob, assets) = (pob_install_dir(&self.home), (*self.plate_assets).clone());
        let (card, _) = item_card(&line.text, line.sent.as_ref(), &pob, 400.0, None, &HashSet::new(), &assets);
        cx.new(|_| card).into()
    }
}
