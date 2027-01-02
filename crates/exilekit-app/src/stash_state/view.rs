// SPDX-License-Identifier: AGPL-3.0-only
//! Stash tabs, item inspector, list, grid and context menu.
use super::LIST_COLUMNS;
use crate::{
    look::{
        BACK, DONE, EDGE, FIELD, FIELD_HOVER, GOLD, INK, MUTED, PANEL, TAB_ACTIVE_BG, TAB_ACTIVE_TEXT, TAB_BG, TAB_HOVER, TAB_TEXT, TEXT, badge_inline, glyph, hex,
        hex_alpha, pob_install_dir, price_inline, render_button_visual, render_icon_button, section_head, tooltip_view,
    },
    pages::ActiveDialog,
    plate::{ItemCard, large_card, rarity_color},
    window::{AppWindow, NARROW, TextFieldFocus, WIDE},
};
use exilekit::{
    stash_jobs::{self, ALL},
    stash_paint,
    stash_tab::{SAYS, listed_price, money, unsure},
};
use gpui::{
    AnyElement, Bounds, Context, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Render, Window, anchored, canvas, deferred, div, img, prelude::*, px,
};
use serde_json::{Map, json};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Debug, Clone)]
pub struct StashContextMenu {
    pub x: f32,
    pub y: f32,
    pub item_idx: Option<usize>,
}

/// A tab that is being dragged to another place in the strip.
#[derive(Clone)]
struct DraggedTab(String);

impl Render for DraggedTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(14.0))
            .py(px(5.0))
            .rounded(px(4.0))
            .bg(hex(TAB_ACTIVE_BG))
            .border_1()
            .border_color(hex(GOLD))
            .font_family("Fontin SmallCaps")
            .text_size(px(14.0))
            .text_color(hex(TAB_ACTIVE_TEXT))
            .child(self.0.strip_prefix("public ").unwrap_or(&self.0).to_uppercase())
    }
}

#[derive(Default)]
pub(crate) struct StashView {
    img_bounds: Rc<Cell<Bounds<Pixels>>>,
    canvas_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// The card in the panel, painted again only when something on it changes.
    card: RefCell<Option<(CardKey, ItemCard)>>,
}

/// The text of the item, its worth, the width of the card and the height of the window.
type CardKey = (String, Option<u64>, u32, u32);

/// The least width of the panel next to the stash, and of the card in it.
const PANEL_LEAST: f32 = 428.0;
const CARD_LEAST: f32 = 400.0;
/// 1.75 times the size in the game; more is not easier to read.
const CARD_MOST: f32 = 700.0;
/// Around the picture of a tab.
const GAP: f32 = 20.0;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Room {
    picture: f32,
    card: f32,
}

impl Room {
    fn of(wide: f32, high: f32, shows_picture: bool) -> Room {
        let picture = (wide - PANEL_LEAST - GAP).max(320.0).min(high.max(320.0));
        let left = if shows_picture { wide - picture - GAP } else { PANEL_LEAST };
        Room { picture, card: (left - (PANEL_LEAST - CARD_LEAST)).clamp(CARD_LEAST, CARD_MOST).round() }
    }
}

#[test]
fn the_panel_takes_what_the_tab_leaves() {
    // a wide window: the height limits the tab
    assert_eq!(Room::of(2374.0, 1233.0, true), Room { picture: 1233.0, card: CARD_MOST });
    assert_eq!(Room::of(1800.0, 1233.0, true), Room { picture: 1233.0, card: 519.0 });
    // a narrow one: the panel keeps its least width
    assert_eq!(Room::of(1300.0, 1233.0, true), Room { picture: 852.0, card: CARD_LEAST });
    assert_eq!(Room::of(2374.0, 1233.0, false).card, CARD_LEAST);
}

fn group_help(name: &str) -> &'static str {
    match name {
        "All" => "Every item of the tab.",
        "Craft first" => "Worth more after a cheap improvement: point at one for the steps.",
        "Sell" => "Worth listing as it is.",
        "Not known yet" => "No reliable price, or a base for crafting: check these by hand.",
        "For you" => "Better than what your character wears, measured in Path of Building as it is now.",
        "Salvage" => "Worth more as salvage than on the trade site.",
        "Disenchant" => "Worth more disenchanted than on the trade site.",
        "Little value" => "Not worth listing.",
        "Not done" => "Still waiting for a price.",
        _ => "Filter items by group.",
    }
}

fn hex_u32(h: &str) -> u32 {
    u32::from_str_radix(h.trim_start_matches('#'), 16).unwrap_or(TEXT)
}

impl AppWindow {
    pub(crate) fn render_stash(&self, cx: &mut Context<Self>) -> AnyElement {
        let (action_bar, filter_bar, tabs_row) = (self.render_stash_actions(cx), self.render_stash_filters(cx), self.render_stash_tabs(cx));
        let summary = self.stash.tab_summary();
        let strip = div()
            .w_full()
            .px(px(10.0))
            .pt(px(8.0))
            .pb(px(2.0))
            .bg(hex(BACK))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(tabs_row)
            .when(!summary.is_empty(), |el| el.child(price_inline(&summary, &self.stash.icons, 13.0, GOLD, false)));

        let picture_mode = self.shows_picture();
        let room = self.stash_room();
        let main_view: AnyElement = if picture_mode { self.render_stash_picture(cx) } else { self.render_stash_list(cx) };
        let right_panel = self.render_stash_right_panel(cx);

        div()
            .size_full()
            .bg(hex(BACK))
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
                    .child(
                        div().h_full().overflow_hidden().map(|el| if picture_mode { el.w(px(room.picture + GAP)).flex_shrink_0() } else { el.flex_1() }).child(main_view),
                    )
                    .child(right_panel),
            )
            .into_any_element()
    }

    /// The buttons at the top, and what the background work is doing.
    fn render_stash_actions(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let free = self.stash.running_kind.is_none();
        let collecting = self.stash.collector.is_some();
        let check_label = format!("{}{}", if self.stash.checking { "Stop price on " } else { "Price on " }, self.stash.key_label);
        let check_help = format!(
            "While this is on, {} in the game prices the item under the mouse and shows it over the game; with the list of a remnant open it shows what each choice is worth.",
            self.stash.key_label
        );
        let idle_words = self.stash.idle_bar_text();

        let check_title = format!("Price on {}", self.stash.key_label);
        div()
            .w_full()
            .px(px(10.0))
            .py(px(8.0))
            .bg(hex(PANEL))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .child(
                render_icon_button("Import public tabs", Some("import"), false, false, free && !collecting)
                    .id("btn-import")
                    .tooltip(|_, cx| tooltip_view("Import public tabs", "Reads the items and prices of your public tabs from the trade site. Nothing to copy; takes minutes, because the site allows few requests.", "", cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let acc = exilekit::config::account(&this.home);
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
                    })),
            )
            .child(
                render_icon_button(if collecting { "Done collecting" } else { "Collect a tab" }, Some("collect"), collecting, false, free)
                    .id("btn-collect")
                    .tooltip(|_, cx| tooltip_view("Collect a tab", "For a tab that is not public: press PrintScreen in the game with the stash open, then Ctrl+C on each item. Press the button again when done.", "", cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.stash.toggle_collect();
                        cx.notify();
                    })),
            )
            .child(
                render_icon_button("Price this tab", Some("price"), true, false, free && !collecting)
                    .id("btn-price-tab")
                    .tooltip(|_, cx| tooltip_view("Price this tab", "Looks up every item of the open tab on the trade site, one after the other. What was priced is kept when you stop.", "", cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.stash.start_price_tab();
                        cx.notify();
                    })),
            )
            .child(
                render_icon_button("Price all tabs", Some("all"), false, false, free && !collecting)
                    .id("btn-price-all")
                    .tooltip(|_, cx| tooltip_view("Price all tabs", "Prices what has no price yet in every tab, the most promising items first. You can look through the tabs meanwhile.", "", cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.stash.start_price_all();
                        cx.notify();
                    })),
            )
            .child(
                render_icon_button(&check_label, Some("copy"), false, false, !collecting)
                    .id("btn-price-check")
                    .tooltip(move |_, cx| tooltip_view(check_title.clone(), check_help.clone(), "", cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.stash.toggle_price_check();
                        cx.notify();
                    })),
            )
            .child(
                render_icon_button("Stop", Some("stop"), false, false, !free)
                    .id("btn-stop")
                    .tooltip(|_, cx| tooltip_view("Stop", "Ends what runs now. Everything done so far is kept.", "", cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.stash.stop_work();
                        cx.notify();
                    })),
            )
            .child(self.stash.bar.render_inline(&idle_words))
    }

    /// The groups to show and the search field.
    fn render_stash_filters(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let group_verdict = |name: &str| -> Option<Option<&'static str>> {
            match name {
                "Craft first" => Some(Some("CRAFT")),
                "Sell" => Some(Some("SELL")),
                "Not known yet" => Some(Some("CHECK")),
                "For you" => Some(Some("EQUIP")),
                "Salvage" => Some(Some("SALVAGE")),
                "Disenchant" => Some(Some("DISENCHANT")),
                "Little value" => Some(Some("KEEP")),
                "Not done" => Some(None),
                _ => None,
            }
        };

        let mut chips = div().flex().flex_row().flex_wrap().items_center().gap(px(5.0));
        for (name, count) in self.stash.group_counts() {
            let active = self.stash.group == name;
            let help = group_help(name);
            let dot_col = group_verdict(name).map(|v| self.stash.color_u32_for(v));
            chips = chips.child(
                div()
                    .id(gpui::SharedString::from(format!("grp-{name}")))
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(12.0))
                    .bg(hex(if active { GOLD } else { FIELD }))
                    .hover(move |s| s.bg(hex(if active { GOLD } else { FIELD_HOVER })))
                    .cursor_pointer()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .when_some(dot_col, |el, col| el.child(div().w(px(7.0)).h(px(7.0)).rounded(px(4.0)).bg(hex(if active { INK } else { col }))))
                    .child(div().text_size(px(12.5)).text_color(hex(if active { INK } else { TEXT })).child(format!("{name}  {count}")))
                    .tooltip(move |_, cx| tooltip_view(name, help, "", cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.stash.group = name.to_owned();
                        this.stash.rebuild_tab_picture();
                        cx.notify();
                    })),
            );
        }

        let search_focused = self.focused_field == TextFieldFocus::StashSearch;
        let search_box = div()
            .id("stash-search-box")
            .w(px(210.0))
            .px(px(8.0))
            .py(px(5.0))
            .rounded(px(4.0))
            .bg(hex(FIELD))
            .border_1()
            .border_color(hex(if search_focused { GOLD } else { EDGE }))
            .cursor_text()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .child(glyph("show", 13.0, MUTED))
            .child(div().flex_1().text_size(px(13.0)).text_color(hex(if self.stash.search.is_empty() { MUTED } else { TEXT })).child(if self.stash.search.is_empty() {
                if search_focused { "|".into() } else { "Search".into() }
            } else if search_focused {
                format!("{}|", self.stash.search)
            } else {
                self.stash.search.clone()
            }))
            .tooltip(|_, cx| tooltip_view("Search", "Shows only items with these words in the name, class or modifiers. Enter searches in all tabs.", "Ctrl+F", cx))
            .on_click(cx.listener(|this, _, _, cx| {
                this.focused_field = TextFieldFocus::StashSearch;
                cx.notify();
            }));

        div().w_full().px(px(10.0)).pt(px(0.0)).pb(px(8.0)).bg(hex(PANEL)).flex().flex_row().items_center().justify_between().gap(px(8.0)).child(chips).child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(search_box)
                .child(
                    render_icon_button(
                        if self.stash.listing_mode { "Picture" } else { "List" },
                        Some(if self.stash.listing_mode { "picture" } else { "list" }),
                        false,
                        false,
                        self.stash.tab != ALL,
                    )
                    .id("btn-view-mode")
                    .tooltip(|_, cx| tooltip_view("List / Picture", "Switches between the picture of the tab and a list that can be sorted.", "", cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.stash.listing_mode = !this.stash.listing_mode;
                        cx.notify();
                    })),
                )
                .child(
                    render_icon_button("", Some("help"), false, self.stash.legend_open, true)
                        .id("btn-legend")
                        .tooltip(|_, cx| tooltip_view("Legend", "What the colours and marks on the items mean.", "", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.stash.legend_open = !this.stash.legend_open;
                            cx.notify();
                        })),
                ),
        )
    }

    fn render_stash_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut tabs_row = div().flex().flex_row().flex_wrap().items_center().gap(px(2.0));
        let can_close = self.stash.tab_names.len() > 2;
        for name in &self.stash.tab_names {
            let active = &self.stash.tab == name;
            let tab_open = name.clone();
            let tab_close = name.clone();
            let raw_label = if let Some(rest) = name.strip_prefix("public ") { format!("{rest} (public)") } else { name.clone() };
            let label = raw_label.to_uppercase();
            let tab_title = raw_label.clone();
            let tab_help = if name == ALL {
                "The items of every tab in one list."
            } else if name.starts_with("public ") {
                "From the trade site; Import public tabs reads it again. Drag it to change the order."
            } else {
                "Collected by hand with Ctrl+C. Drag it to change the order."
            };
            let has_close = can_close && name != ALL;
            let (dragged, target) = (DraggedTab(name.clone()), name.clone());
            let mut pill = div()
                .id(gpui::SharedString::from(format!("tab-pill-{name}")))
                .when(name != ALL, |el| {
                    el.on_drag(dragged, |tab, _, _, cx| cx.new(|_| tab.clone())).drag_over::<DraggedTab>(|style, _, _, _| style.bg(hex(GOLD))).on_drop(cx.listener(
                        move |this, tab: &DraggedTab, _, cx| {
                            this.stash.move_tab(&tab.0, &target);
                            cx.notify();
                        },
                    ))
                })
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .pl(px(14.0))
                .pr(px(if has_close { 6.0 } else { 14.0 }))
                .py(px(5.0))
                .rounded_t(px(4.0))
                .bg(hex(if active { TAB_ACTIVE_BG } else { TAB_BG }))
                .hover(move |s| s.bg(hex(if active { TAB_ACTIVE_BG } else { TAB_HOVER })))
                .child(
                    div()
                        .id(gpui::SharedString::from(format!("tab-{name}")))
                        .cursor_pointer()
                        .font_family("Fontin SmallCaps")
                        .text_size(px(14.0))
                        .text_color(hex(if active { TAB_ACTIVE_TEXT } else { TAB_TEXT }))
                        .child(label)
                        .tooltip(move |_, cx| tooltip_view(tab_title.clone(), tab_help, "", cx))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.stash.open_tab(&tab_open);
                            cx.notify();
                        })),
                );
            if has_close {
                pill = pill.child(
                    div()
                        .id(gpui::SharedString::from(format!("tab-x-{name}")))
                        .w(px(20.0))
                        .h(px(20.0))
                        .rounded(px(10.0))
                        .hover(|s| s.bg(hex(0xa33a2c)))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(glyph("withdrawn", 11.5, if active { TAB_ACTIVE_TEXT } else { TAB_TEXT }))
                        .tooltip(|_, cx| tooltip_view("Remove tab", "Takes the tab away. Click Bring back tab to restore it.", "", cx))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.stash.remove_tab(&tab_close);
                            cx.notify();
                        })),
                );
            }
            tabs_row = tabs_row.child(pill);
        }
        tabs_row = tabs_row.child(
            div().pl(px(4.0)).child(
                render_icon_button("", Some("add"), false, false, true)
                    .id("btn-new-tab")
                    .tooltip(|_, cx| tooltip_view("New tab", "Makes an empty tab to collect items in.", "", cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.dialog = Some(ActiveDialog::Input {
                            title: "New stash tab".into(),
                            prompt: "Name of the new tab:".into(),
                            value: String::new(),
                            kind: "new_tab".into(),
                        });
                        this.focused_field = TextFieldFocus::DialogInput;
                        cx.notify();
                    })),
            ),
        );
        if stash_jobs::removed_tab(&self.stash.base_scan).is_some() {
            tabs_row =
                tabs_row.child(render_icon_button("Bring back tab", Some("back"), false, false, true).id("btn-restore-tab").on_click(cx.listener(|this, _, _, cx| {
                    this.stash.restore_removed_tab();
                    cx.notify();
                })));
        }
        tabs_row
    }

    fn render_stash_detail_body(&self, idx: usize, pinned: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.stash.items.get(idx)?;
        let pob_dir = pob_install_dir(&self.home);
        let wide = self.stash_room().card;
        // the modifiers the trade site sent can come with the price
        let key = (d.item.text.clone(), d.item.worth.map(f64::to_bits), wide.to_bits(), self.viewport_h.to_bits());
        let mut kept = self.stash_view.card.borrow_mut();
        if kept.as_ref().is_none_or(|(of, _)| *of != key) {
            let sent = exilekit::affixes::sent(&self.stash.data_dir, &d.item.text).ok().flatten();
            *kept = Some((key, large_card(&d.item.text, sent.as_ref(), &pob_dir, wide, self.viewport_h * 0.62, &self.plate_assets)));
        }
        let plate_el = kept.as_ref().map(|(_, card)| card.element());
        let worth_str =
            d.item.worth.map_or_else(|| "No price".into(), |w| format!("{}{}", money(Some(w), &self.stash.rates, false), if unsure(&d.item) { "?" } else { "" }));
        let verdict = d.item.verdict.as_deref();
        let v_str = verdict.unwrap_or("");
        let says = SAYS.iter().find(|(k, _)| *k == verdict).map_or(v_str, |(_, v)| *v);
        let v_col = self.stash.color_u32_for(verdict);
        let why_text = d.item.why.clone();
        let fit = d.fit.clone();
        let plan_text = self.stash.plans.get(&d.item.text).cloned();
        let item_text = d.item.text.clone();
        let item_title = d.item.title.clone();
        let tab_of = d.tab.clone();

        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .children(plate_el)
                .child(
                    div().flex().flex_row().items_center().justify_between().child(price_inline(&worth_str, &self.stash.icons, 20.0, GOLD, true)).child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(div().w(px(8.0)).h(px(8.0)).rounded(px(4.0)).bg(hex(v_col)))
                            .child(div().text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD).text_color(hex(v_col)).child(says.to_owned())),
                    ),
                )
                .when(!why_text.is_empty(), |el| el.child(div().text_size(px(13.5)).text_color(hex(MUTED)).child(why_text)))
                .when_some(fit, |el, fit| {
                    el.child(
                        div().flex().flex_col().children(
                            crate::price_panel::fit_lines(&crate::stash_state::OnYou::Known(fit))
                                .into_iter()
                                .map(|(words, color)| div().text_size(px(13.5)).text_color(hex(color)).child(words)),
                        ),
                    )
                })
                .when(!pinned, |el| el.child(div().text_size(px(11.5)).text_color(hex(MUTED)).child("Click the item in the stash to pin it and show actions.")))
                .when_some(plan_text, |el, plan| {
                    el.child(div().p(px(6.0)).bg(hex(BACK)).border_1().border_color(hex(EDGE)).rounded(px(4.0)).text_size(px(13.0)).text_color(hex(TEXT)).child(plan))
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

    /// Dedicated right-hand Stash inspector panel: shows hovered/pinned item details (Plate + actions),
    /// or the interactive Color Coding editor / tab summary when toggled or when no item is selected.
    fn render_stash_right_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        const SWATCHES: &[&str] = &["#7fd97f", "#c58bff", "#5fb8ff", "#ffb454", "#f06a6a", "#3dd6c6", "#e8d858", "#e68ac3", "#a8806a", "#8d929c"];
        let showing_colors = self.stash.legend_open;
        let idx = self.stash.pinned.or(self.stash.hovered);
        let pinned = self.stash.pinned.is_some();

        let title = if showing_colors {
            "Color coding"
        } else if pinned {
            "Pinned item"
        } else if idx.is_some() {
            "Item details"
        } else {
            "Stash info"
        };

        let header = div()
            .w_full()
            .pb(px(8.0))
            .mb(px(8.0))
            .border_b_1()
            .border_color(hex(EDGE))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(6.0))
            .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(hex(GOLD)).child(title))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .when(pinned && !showing_colors, |el| {
                        el.child(render_button_visual("Unpin", false, false, true).id("panel-unpin").on_click(cx.listener(|this, _, _, cx| {
                            this.stash.pinned = None;
                            this.stash.rebuild_tab_picture();
                            cx.notify();
                        })))
                    })
                    .child(
                        render_button_visual(if showing_colors { "Done" } else { "Colors" }, false, showing_colors, true)
                            .id("panel-colors")
                            .tooltip(|_, cx| tooltip_view("Color coding", "Customize the border and tint color of each stash verdict.", "", cx))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.stash.legend_open = !this.stash.legend_open;
                                cx.notify();
                            })),
                    ),
            );

        let content: AnyElement = if showing_colors {
            let mut rows = div().flex().flex_col().gap(px(8.0)).child(
                div()
                    .text_size(px(12.0))
                    .text_color(hex(MUTED))
                    .child("Pick a colour for each verdict. Changes apply live to the stash picture, list, and filter chips."),
            );
            for &(key, label) in stash_paint::COLOR_CATEGORIES {
                let verdict_opt = if key == "PENDING" { None } else { Some(key) };
                let current_hex = self.stash.color_hex_for(verdict_opt);
                let current_u32 = self.stash.color_u32_for(verdict_opt);
                let mut sw_row = div().flex().flex_row().items_center().gap(px(5.0));
                for (si, &sw) in SWATCHES.iter().enumerate() {
                    let sw_u32 = hex_u32(sw);
                    let selected = current_hex.eq_ignore_ascii_case(sw);
                    let k_owned = key.to_owned();
                    let sw_owned = sw.to_owned();
                    sw_row = sw_row.child(
                        div()
                            .id(gpui::SharedString::from(format!("col-{key}-{si}")))
                            .w(px(18.0))
                            .h(px(18.0))
                            .rounded(px(4.0))
                            .bg(hex(sw_u32))
                            .border_2()
                            .border_color(hex(if selected { 0xffffff } else { 0x1a1c22 }))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.stash.set_color(&k_owned, &sw_owned);
                                cx.notify();
                            })),
                    );
                }
                rows = rows.child(
                    div()
                        .p(px(7.0))
                        .bg(hex(BACK))
                        .border_1()
                        .border_color(hex(EDGE))
                        .rounded(px(4.0))
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(7.0))
                                        .child(div().w(px(10.0)).h(px(10.0)).rounded(px(5.0)).bg(hex(current_u32)))
                                        .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(hex(TEXT)).child(label)),
                                )
                                .child(div().font_family("Consolas").text_size(px(11.0)).text_color(hex(MUTED)).child(current_hex)),
                        )
                        .child(sw_row),
                );
            }
            rows = rows.child(div().flex().pt(px(4.0)).child(
                render_button_visual("Reset defaults", false, false, !self.stash.colors.is_empty()).id("col-reset").on_click(cx.listener(|this, _, _, cx| {
                    this.stash.reset_colors();
                    cx.notify();
                })),
            ));
            rows.into_any_element()
        } else if let Some(body) = idx.and_then(|i| self.render_stash_detail_body(i, pinned, cx)) {
            body
        } else {
            let mut legend = div().flex().flex_col().gap(px(5.0));
            for &(key, label) in stash_paint::COLOR_CATEGORIES {
                let verdict_opt = if key == "PENDING" { None } else { Some(key) };
                let col = self.stash.color_u32_for(verdict_opt);
                let count = self.stash.items.iter().filter(|d| d.item.verdict.as_deref() == verdict_opt).count();
                legend = legend.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .px(px(6.0))
                        .py(px(4.0))
                        .bg(hex(BACK))
                        .rounded(px(4.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(div().w(px(10.0)).h(px(10.0)).rounded(px(5.0)).bg(hex(col)))
                                .child(div().text_size(px(12.5)).text_color(hex(TEXT)).child(label)),
                        )
                        .child(div().text_size(px(12.0)).text_color(hex(MUTED)).child(count.to_string())),
                );
            }
            let summary = self.stash.tab_summary();
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(div().text_size(px(12.5)).text_color(hex(MUTED)).child("Point at an item to inspect it, or click an item to pin it here for actions."))
                .when(!summary.is_empty(), |el| {
                    el.child(div().p(px(8.0)).bg(hex(BACK)).border_1().border_color(hex(EDGE)).rounded(px(4.0)).child(price_inline(
                        &summary,
                        &self.stash.icons,
                        13.0,
                        GOLD,
                        false,
                    )))
                })
                .child(section_head("Color coding"))
                .child(legend)
                .child(div().flex().pt(px(2.0)).child(render_button_visual("Edit colors", false, false, true).id("panel-edit-colors").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.stash.legend_open = true;
                        cx.notify();
                    },
                ))))
                .into_any_element()
        };

        div()
            .id("stash-right-panel")
            .map(|el| if self.shows_picture() { el.flex_1() } else { el.w(px(PANEL_LEAST)).flex_shrink_0() })
            .h_full()
            .overflow_y_scroll()
            .bg(hex(PANEL))
            .border_l_1()
            .border_color(hex(EDGE))
            .p(px(12.0))
            .flex()
            .flex_col()
            .child(div().w_full().max_w(px(self.stash_room().card)).flex().flex_col().child(header).child(content))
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
            let verdict = d.item.verdict.as_deref();
            let says = SAYS.iter().find(|(k, _)| *k == verdict).map_or(verdict.unwrap_or(""), |(_, v)| *v);
            let v_col = self.stash.color_u32_for(verdict);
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
                    .child(div().w(px(170.0)).text_size(px(12.0)).text_color(hex(v_col)).child(says.to_owned()))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            this.stash.pinned = Some(idx);
                            this.stash.rebuild_tab_picture();
                            this.context_menu = Some(StashContextMenu { x: f32::from(ev.position.x), y: f32::from(ev.position.y), item_idx: Some(idx) });
                            cx.notify();
                        }),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.context_menu = None;
                        this.stash.pinned = Some(idx);
                        this.stash.rebuild_tab_picture();
                        cx.notify();
                    })),
            );
        }

        div().size_full().flex().flex_col().child(header).child(rows).into_any_element()
    }

    fn stash_hit(&self, pos: gpui::Point<gpui::Pixels>) -> Option<usize> {
        let grid = self.stash.tab_grid?;
        let b = self.stash_view.img_bounds.get();
        let bw = f32::from(b.size.width);
        let bh = f32::from(b.size.height);
        if bw <= 1.0 || bh <= 1.0 {
            return None;
        }
        let lx = ((f32::from(pos.x) - f32::from(b.origin.x)) * (900.0 / bw)).round() as i32;
        let ly = ((f32::from(pos.y) - f32::from(b.origin.y)) * (900.0 / bh)).round() as i32;
        if !(0..=900).contains(&lx) || !(0..=900).contains(&ly) {
            return None;
        }
        let raw_items: Vec<_> = self.stash.items.iter().map(|d| d.item.clone()).collect();
        stash_paint::item_at(&raw_items, grid, self.stash.tab_scale, self.stash.tab_at, lx, ly).filter(|&i| self.stash.item_matches(&self.stash.items[i]))
    }

    /// The picture of the tab is as large as the window lets it, and the panel takes all that is left next to it.
    fn stash_room(&self) -> Room {
        let side = if self.narrow { NARROW } else { WIDE };
        let banners = if self.pob_installed { 0.0 } else { 46.0 } + if self.version_banner.is_some() { 44.0 } else { 0.0 };
        Room::of(self.viewport_w - side, self.viewport_h - banners - 136.0, self.shows_picture())
    }

    fn shows_picture(&self) -> bool {
        !self.stash.listing_mode && self.stash.tab != ALL && self.stash.tab_render.is_some()
    }

    fn render_stash_picture(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(pic) = self.stash.tab_render.clone() else {
            return div().size_full().bg(hex(BACK)).flex().items_center().justify_center().text_color(hex(MUTED)).child("No stash tab picture yet.").into_any_element();
        };
        let pic_side = self.stash_room().picture;
        let display_scale = pic_side / 900.0;

        let img_bounds_tracker = self.stash_view.img_bounds.clone();
        let canvas_bounds_tracker = self.stash_view.canvas_bounds.clone();

        let mut img_box = div().relative().w(px(pic_side)).h(px(pic_side)).child(img(pic).size_full());

        if let Some(grid) = self.stash.tab_grid {
            let badge_h = (grid.cell as f32 * self.stash.tab_scale as f32 * display_scale * 0.28).clamp(16.0, 30.0);
            let font_sz = (badge_h * 0.66).clamp(11.0, 19.0);
            for (idx, d) in self.stash.items.iter().enumerate() {
                if !self.stash.item_matches(d) {
                    continue;
                }
                let (x0, y0, x1, y1) = stash_paint::box_of(d.item.cell, grid, self.stash.tab_scale, self.stash.tab_at);
                let lx = x0 as f32 * display_scale;
                let ty = y0 as f32 * display_scale;
                let rx = x1 as f32 * display_scale;
                let by = y1 as f32 * display_scale;
                let bw = (rx - lx).max(8.0);
                let (sockets, runes) = stash_paint::sockets(&d.item, (bw, by - ty), (grid.cell * self.stash.tab_scale) as f32 * display_scale);
                for (x, y, side) in sockets {
                    let socket = div().absolute().left(px(lx + x)).top(px(ty + y)).w(px(side)).h(px(side)).rounded_full();
                    let socket = socket.border_2().border_color(hex(0xb08d57)).bg(hex_alpha(if runes { 0x4fa3c7 } else { 0x0a0908 }, 220));
                    img_box = img_box.child(socket);
                }
                let lines = stash_paint::badge(&d.item, &self.stash.rates);
                for (n, (text, hex_col)) in lines.iter().rev().enumerate() {
                    let top = by - badge_h * (n + 1) as f32 - 1.5;
                    if top <= ty + 2.0 {
                        break;
                    }
                    let fg = hex_u32(hex_col);
                    img_box = img_box.child(
                        div()
                            .absolute()
                            .left(px(lx + 2.0))
                            .top(px(top))
                            .w(px((bw - 4.0).max(4.0)))
                            .h(px(badge_h))
                            .bg(hex_alpha(0x000000, 195))
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(badge_inline(text, &self.stash.icons, font_sz, fg)),
                    );
                }
                if self.stash.hovered == Some(idx) {
                    img_box = img_box.child(div().absolute().left(px(lx)).top(px(ty)).w(px(bw)).h(px((by - ty).max(8.0))).border_2().border_color(hex(0xffffff)));
                }
            }
        }

        if self.stash.items.is_empty() {
            img_box = img_box.child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(hex_alpha(0x0a0b0d, 190))
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(px(24.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(hex(TEXT))
                            .text_center()
                            .child("This tab is empty.\n\nImport public tabs: reads what you list on the trade site, nothing to copy.\nCollect a tab: for any other tab, you press Ctrl+C on each item in the game."),
                    ),
            );
        }

        img_box = img_box.child(
            canvas(
                move |bounds, _, _| {
                    img_bounds_tracker.set(bounds);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        );

        div()
            .id("stash-picture-canvas")
            .size_full()
            .bg(hex(BACK))
            .relative()
            .pl(px(10.0))
            .pt(px(6.0))
            .flex()
            .items_start()
            .justify_start()
            .child(
                canvas(
                    move |bounds, _, _| {
                        canvas_bounds_tracker.set(bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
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
                    let hit = this.stash_hit(ev.position);
                    this.stash.pinned = if hit.is_some() && hit == this.stash.pinned { None } else { hit };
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
                        this.stash.rebuild_tab_picture();
                    }
                    this.context_menu = Some(StashContextMenu { x: f32::from(ev.position.x), y: f32::from(ev.position.y), item_idx: hit });
                    cx.notify();
                }),
            )
            .child(img_box)
            .into_any_element()
    }

    pub(crate) fn render_context_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.context_menu.as_ref()?;
        let mut col = div()
            .id("context-menu")
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.context_menu = None;
                cx.notify();
            }))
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
            let opts = stash_jobs::options(&self.stash.data_dir);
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
                        let _ = stash_jobs::remember(&this.stash.data_dir, &m);
                        cx.notify();
                    },
                )))
                .child(item_btn("cm-opt-hist", if opts.reuse_history { "[x] Use learned prices" } else { "[ ] Use learned prices" }).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.context_menu = None;
                        let mut m = Map::new();
                        m.insert("reuse_history".into(), json!(!opts.reuse_history));
                        let _ = stash_jobs::remember(&this.stash.data_dir, &m);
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
        // at the mouse, and moved only as far as it needs to stay in the window
        let at = gpui::point(px(menu.x), px(menu.y));
        Some(deferred(anchored().position(at).snap_to_window_with_margin(px(8.0)).child(col)).with_priority(1).into_any_element())
    }
}
