// SPDX-License-Identifier: AGPL-3.0-only
use crate::{
    look::{BACK, BAD, EDGE, MUTED, PANEL, TEXT, hex, render_button_visual},
    overlay,
    pages::text_box,
    window::{AppWindow, TextFieldFocus},
};
use exilekit::waystone::{LIMIT, RARITIES, REVIVES, TIERS, TOTALS};
use gpui::{AnyElement, Context, div, prelude::*, px};

impl AppWindow {
    pub(crate) fn edit_waystone_number(&mut self, val: u32) {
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

    pub(crate) fn render_waystones(&self, cx: &mut Context<Self>) -> AnyElement {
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
}
