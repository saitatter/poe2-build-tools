// SPDX-License-Identifier: AGPL-3.0-only
use crate::look::{EDGE, LocalRates, MUTED, PANEL, TEXT, hex, pob_install_dir, render_button_visual, section_head};
use crate::overlay;
use crate::stash_state::StashState;
use crate::window::AppWindow;
use exilekit::stash_tab::{self, money};
use exilekit::store;
use exilekit::trade::sales::Ledger;
use exilekit::{stash_jobs, trade::World};
use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};
use serde_json::json;
use std::path::Path;
use std::sync::Arc;

pub const TODO_BUTTONS: &[(&str, &str)] = &[
    ("Refresh", "Reloads the to do list from your stash tabs and sales ledger."),
    ("Sold", "Records the item as sold for the suggested price."),
    ("Not sold", "Dismisses this item without recording a sale."),
    ("Copy price", "Copies the ~price note for pasting in the game."),
    ("Done listed", "Marks the item as listed at the suggested price."),
    ("Show in tab", "Opens the stash tab containing this item."),
];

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
        let Ok(mut ledger) = Ledger::new(&stash.data_dir, &stash.settings.league, &pob_dir, Arc::new(World)) else {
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
        let Ok(mut ledger) = Ledger::new(&stash.data_dir, &stash.settings.league, &pob_dir, Arc::new(World)) else {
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

impl AppWindow {
    pub(crate) fn render_todo(&self, cx: &mut Context<Self>) -> AnyElement {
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
}
