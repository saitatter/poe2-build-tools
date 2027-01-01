// SPDX-License-Identifier: AGPL-3.0-only
use crate::look::{BACK, EDGE, GOLD, MUTED, Rates, TEXT, hex, pob_install_dir};
use crate::stash_state::StashState;
use crate::window::AppWindow;
use exilekit::trade::sales::Ledger;
use exilekit::{stash_jobs, trade::World};
use gpui::{AnyElement, Bounds, Context, FontWeight, PathBuilder, Pixels, Point, canvas, div, prelude::*, px};
use std::sync::Arc;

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
        let rows = Ledger::new(&stash.data_dir, &stash.settings.league, &pob_dir, Arc::new(World)).map(|l| l.rows).unwrap_or_default();
        if let Ok((listed, sold)) = stash_jobs::wealth(&stash.wealth_file, &rows) {
            self.listed_series = listed;
            self.sold_series = sold;
        }
        self.current_listed = self.listed_series.last().map_or(0.0, |p| p.1);
        self.total_sold = self.sold_series.last().map_or(0.0, |p| p.1);
    }

    /// Render the Wealth chart: full-height on `BACK`,
    /// 5 horizontal gridlines with `%.3g` unit ticks, line + dot markers, and local `%d %b %H:%M` dates.
    pub fn render_chart(&self) -> AnyElement {
        let listed = self.listed_series.clone();
        let sold = self.sold_series.clone();
        if listed.is_empty() && sold.is_empty() {
            return div()
                .flex_1()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.0))
                .text_color(hex(MUTED))
                .child("Nothing yet: price a tab, and record what you sell.")
                .into_any_element();
        }
        let all_t = listed.iter().chain(&sold).map(|p| p.0);
        let all_v = listed.iter().chain(&sold).map(|p| p.1);
        let t_min = all_t.clone().fold(f64::INFINITY, f64::min);
        let t_max = all_t.fold(f64::NEG_INFINITY, f64::max);
        let top = all_v.fold(0.0_f64, f64::max);
        let divine = self.rates.get("divine").copied().filter(|&d| d > 0.0);
        let (unit, per) = if let Some(d) = divine.filter(|&d| top >= d) { ("div", d) } else { ("ex", 1.0) };
        let high = if top > 0.0 { top / per } else { 1.0 };

        let fmt_val = |v: f64| -> String {
            let s = if v.abs() < 1e-9 {
                "0".to_owned()
            } else if v.abs() >= 100.0 {
                format!("{v:.0}")
            } else if v.abs() >= 10.0 {
                format!("{v:.1}").trim_end_matches('0').trim_end_matches('.').to_owned()
            } else {
                format!("{v:.2}").trim_end_matches('0').trim_end_matches('.').to_owned()
            };
            format!("{s} {unit}")
        };
        let fmt_date = |ts: f64| -> String {
            if !ts.is_finite() || ts <= 0.0 {
                return String::new();
            }
            chrono::DateTime::<chrono::Utc>::from_timestamp(ts as i64, 0).map(|dt| dt.with_timezone(&chrono::Local).format("%d %b %H:%M").to_string()).unwrap_or_default()
        };

        let listed_last = listed.last().map_or(0.0, |p| p.1 / per);
        let sold_last = sold.last().map_or(0.0, |p| p.1 / per);
        let x_start = fmt_date(t_min);
        let x_end = fmt_date(t_max);
        let sell_green: u32 = 0x7fd97f;

        let mut y_labels = div().w(px(74.0)).h_full().pr(px(10.0)).flex().flex_col().justify_between().items_end();
        for share in [1.0, 0.75, 0.5, 0.25, 0.0] {
            y_labels = y_labels.child(div().text_size(px(12.5)).line_height(px(14.0)).text_color(hex(MUTED)).child(fmt_val(high * share)));
        }

        div()
            .flex_1()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .pl(px(74.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(56.0))
                    .child(div().text_size(px(13.0)).text_color(hex(GOLD)).child(format!("Asked for the tabs, as last priced: {}", fmt_val(listed_last))))
                    .child(div().text_size(px(13.0)).text_color(hex(sell_green)).child(format!("Sold so far: {}", fmt_val(sold_last)))),
            )
            .child(
                div().flex_1().w_full().flex().flex_row().child(y_labels).child(
                    div().flex_1().h_full().pr(px(14.0)).child(
                        canvas(
                            move |bounds, _, _| bounds,
                            move |bounds: Bounds<Pixels>, _, window, _| {
                                let w = f32::from(bounds.size.width).max(1.0);
                                let h = f32::from(bounds.size.height).max(1.0);
                                let x0 = f32::from(bounds.origin.x);
                                let y0 = f32::from(bounds.origin.y);
                                let pad_y = 7.0_f32;
                                let inner_h = (h - 2.0 * pad_y).max(1.0);
                                let t_span = (t_max - t_min).max(1.0);
                                for share in [0.0_f32, 0.25, 0.5, 0.75, 1.0] {
                                    let gy = y0 + pad_y + (1.0 - share) * inner_h;
                                    let mut pb = PathBuilder::stroke(px(1.0));
                                    pb.move_to(Point::new(px(x0), px(gy)));
                                    pb.line_to(Point::new(px(x0 + w), px(gy)));
                                    if let Ok(path) = pb.build() {
                                        window.paint_path(path, hex(EDGE));
                                    }
                                }
                                let map_pt = |(t, v): (f64, f64)| -> Point<Pixels> {
                                    let fx = if t_max > t_min { ((t - t_min) / t_span) as f32 } else { 0.5 };
                                    let fy = ((v / per) / high).clamp(0.0, 1.0) as f32;
                                    Point::new(px(x0 + fx * w), px(y0 + pad_y + (1.0 - fy) * inner_h))
                                };
                                for (series, color) in [(&listed, hex(GOLD)), (&sold, hex(sell_green))] {
                                    if series.len() >= 2 {
                                        let mut pb = PathBuilder::stroke(px(2.0));
                                        pb.move_to(map_pt(series[0]));
                                        for &p in &series[1..] {
                                            pb.line_to(map_pt(p));
                                        }
                                        if let Ok(path) = pb.build() {
                                            window.paint_path(path, color);
                                        }
                                    }
                                    for &p in series {
                                        let pt = map_pt(p);
                                        let dot = Bounds::new(Point::new(pt.x - px(3.0), pt.y - px(3.0)), gpui::size(px(6.0), px(6.0)));
                                        window.paint_quad(gpui::fill(dot, color).corner_radii(px(3.0)));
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
                    .pl(px(74.0))
                    .pr(px(14.0))
                    .flex()
                    .flex_row()
                    .justify_between()
                    .child(div().text_size(px(12.5)).text_color(hex(MUTED)).child(x_start))
                    .child(div().text_size(px(12.5)).text_color(hex(MUTED)).child(x_end)),
            )
            .into_any_element()
    }
}

impl AppWindow {
    pub(crate) fn render_wealth(&self, _cx: &mut Context<Self>) -> AnyElement {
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
}
