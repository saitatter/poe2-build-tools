// SPDX-License-Identifier: AGPL-3.0-only
use crate::look::{BACK, MUTED, PANEL, TEXT, hex, pob_install_dir, render_icon_button, tooltip_view};
use crate::session::Session;
use crate::stash_state::StashState;
use crate::webview;
use crate::webview::WebEvent;
use crate::window::AppWindow;
use exilekit::stash_tab::{self, money};
use exilekit::trade::sales::Ledger;
use exilekit::{public_tabs, sold};
use exilekit::{stash_jobs, store, trade::World};
use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};
use std::path::Path;
use std::sync::Arc;

pub const SALES_BUTTONS: &[(&str, &str)] = &[
    ("Log in", "Opens pathofexile.com to sign in for reading your trade site sales history."),
    ("Read sales now", "Checks the trade site sales history once (subject to the 8 per 3 hours limit)."),
    ("Log out", "Signs out of pathofexile.com while keeping all recorded sales."),
    ("Refresh", "Reloads the sales ledger and learned modifier rules."),
];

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
        if let Ok(ledger) = Ledger::new(&stash.data_dir, &stash.settings.league, &pob_dir, Arc::new(World)) {
            let report = ledger.report();
            let learned = ledger.learned();
            self.report_text = if learned.is_empty() { report } else { format!("{report}\n\n{learned}") };
            for row in ledger.rows.iter().rev().take(60) {
                let amt = row.got.or(row.asked).map_or_else(|| "-".into(), |v| money(Some(v), &stash.rates, false));
                self.sold_rows.push((row.title.clone(), row.state.clone(), amt));
            }
        } else {
            self.report_text = "No sales recorded yet.".into();
        }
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

impl AppWindow {
    pub(crate) fn poll_web_events(&mut self) -> bool {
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
}
