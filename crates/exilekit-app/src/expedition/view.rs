// SPDX-License-Identifier: AGPL-3.0-only
use super::{DRAG, HINT as EXP_HINT};
use crate::{
    look::{BACK, EDGE, FIELD, GOLD, MUTED, PANEL, TEXT, checkbox_visual, hex, hex_alpha, render_icon_button, slider_visual, tooltip_view},
    window::{AppWindow, NARROW, TextFieldFocus, WIDE},
};
use gpui::{AnyElement, Bounds, Context, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, ScrollDelta, ScrollEvent, canvas, div, img, prelude::*, px};
use std::{cell::Cell, rc::Rc};
#[derive(Debug, Clone, Copy)]
struct ExpDrag {
    button: MouseButton,
    from_x: f64,
    from_y: f64,
    map_x: f64,
    map_y: f64,
    last_x: f64,
    last_y: f64,
    shift: bool,
    painted: bool,
}

#[derive(Default)]
pub(crate) struct MapView {
    drag: Option<ExpDrag>,
    pub(crate) slider_drag: Option<(usize, &'static str)>,
    slider_bounds: [Rc<Cell<Bounds<Pixels>>>; 4],
    canvas_bounds: Rc<Cell<Bounds<Pixels>>>,
    cursor: Option<(f32, f32)>,
    shift: bool,
}
impl AppWindow {
    pub(crate) fn edit_expedition_number(&mut self, val: u32) {
        match self.focused_field {
            TextFieldFocus::ExpCount => {
                if !self.num_edit_buf.trim().is_empty() {
                    self.expedition.count = (val as usize).clamp(1, 40);
                }
            }
            TextFieldFocus::ExpMost => {
                if self.num_edit_buf.trim().is_empty() {
                    self.expedition.most_remnants = None;
                } else {
                    self.expedition.most_remnants = Some((val as usize).min(40));
                }
            }
            _ => {}
        }
    }

    pub(crate) fn expedition_shortcut(&mut self, key: &str, ctrl: bool) -> bool {
        match key {
            "v" if ctrl => self.expedition.paste_clipboard(),
            "z" if ctrl => self.expedition.undo(),
            _ if self.focused_field != TextFieldFocus::None => return false,
            "space" => self.expedition.hide_marks(true),
            "[" => self.expedition.brush_radius = (self.expedition.brush_radius - 6.0).clamp(14.0, 96.0),
            "]" => self.expedition.brush_radius = (self.expedition.brush_radius + 6.0).clamp(14.0, 96.0),
            "enter" => self.expedition.start_plan(vec![]),
            _ => return false,
        }
        true
    }

    fn exp_local_pos(&self, pos: gpui::Point<gpui::Pixels>) -> (f64, f64) {
        let b = self.map_view.canvas_bounds.get();
        if f32::from(b.size.width) > 1.0 {
            ((f32::from(pos.x) - f32::from(b.origin.x)).max(0.0) as f64, (f32::from(pos.y) - f32::from(b.origin.y)).max(0.0) as f64)
        } else {
            let side_w = if self.narrow { NARROW } else { WIDE };
            ((f32::from(pos.x) - side_w).max(0.0) as f64, (f32::from(pos.y) - 80.0).max(0.0) as f64)
        }
    }

    fn slider_pct_from_x(&self, idx: usize, x: Pixels) -> u8 {
        let b = self.map_view.slider_bounds[idx].get();
        let w = f32::from(b.size.width).max(1.0);
        let share = ((f32::from(x) - f32::from(b.origin.x)) / w).clamp(0.0, 1.0);
        (share * 100.0).round() as u8
    }

    pub(crate) fn apply_exp_slider(&mut self, idx: usize, key: &'static str, x: Pixels) {
        let pct = self.slider_pct_from_x(idx, x);
        if key == "brush" {
            self.expedition.brush_radius = 14.0 + (f32::from(pct) / 100.0) * (96.0 - 14.0);
        } else {
            self.expedition.fade_live(key, pct);
        }
    }

    pub(crate) fn render_expedition(&self, cx: &mut Context<Self>) -> AnyElement {
        let has_marks = self.expedition.marks.is_some();
        let count_focused = self.focused_field == TextFieldFocus::ExpCount;
        let most_focused = self.focused_field == TextFieldFocus::ExpMost;
        let count_text = if count_focused { format!("{}|", self.num_edit_buf) } else { self.expedition.count.to_string() };
        let most_text = if most_focused {
            if self.num_edit_buf.is_empty() { "|".into() } else { format!("{}|", self.num_edit_buf) }
        } else {
            self.expedition.most_remnants.map_or_else(|| "any".into(), |n| n.to_string())
        };
        let brush_pct = (((self.expedition.brush_radius - 14.0) / (96.0 - 14.0)).clamp(0.0, 1.0) * 100.0).round() as u8;

        let make_slider = |idx: usize, key: &'static str, title: &'static str, val: u8, help_txt: String, width: f32, cx: &mut Context<Self>| {
            let bounds_cell = self.map_view.slider_bounds[idx].clone();
            div().flex().flex_row().items_center().gap(px(5.0)).child(div().text_size(px(12.5)).text_color(hex(MUTED)).child(title)).child(
                slider_visual(val, width)
                    .id(gpui::SharedString::from(format!("exp-sl-{key}")))
                    .tooltip(move |_, cx| tooltip_view(title, help_txt.clone(), "", cx))
                    .child(
                        canvas(
                            move |bounds, _, _| {
                                bounds_cell.set(bounds);
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            this.map_view.slider_drag = Some((idx, key));
                            this.apply_exp_slider(idx, key, ev.position.x);
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                        if this.map_view.slider_drag == Some((idx, key)) {
                            this.apply_exp_slider(idx, key, ev.position.x);
                            cx.notify();
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, _| {
                            if this.map_view.slider_drag.take().is_some() && key != "brush" {
                                this.expedition.save_view();
                            }
                        }),
                    ),
            )
        };

        let bar = div()
            .w_full()
            .px(px(10.0))
            .py(px(8.0))
            .bg(hex(PANEL))
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        render_icon_button("Copied screenshot", Some("paste"), false, false, true)
                            .id("exp-paste")
                            .tooltip(|_, cx| tooltip_view("Copied screenshot", "Uses the picture you copied last: take it with the map overlay open.", "Ctrl+V", cx))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.expedition.paste_clipboard();
                                cx.notify();
                            })),
                    )
                    .child(
                        render_icon_button("Open file", Some("open"), false, false, true)
                            .id("exp-open")
                            .tooltip(|_, cx| tooltip_view("Open file", "Chooses a screenshot from a file.", "", cx))
                            .on_click(cx.listener(|_this, _, _, cx| {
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
                            })),
                    )
                    .child(div().w(px(6.0)))
                    .child(div().text_size(px(12.5)).text_color(hex(MUTED)).child("Explosives"))
                    .child(
                        div()
                            .id("exp-count-box")
                            .w(px(44.0))
                            .px(px(8.0))
                            .py(px(4.5))
                            .rounded(px(4.0))
                            .bg(hex(FIELD))
                            .border_1()
                            .border_color(hex(if count_focused { GOLD } else { EDGE }))
                            .cursor_text()
                            .text_size(px(13.0))
                            .text_color(hex(TEXT))
                            .child(count_text)
                            .tooltip(|_, cx| {
                                tooltip_view("Explosives", "How many explosives you have in the game, with those already placed. Scroll or type to change.", "", cx)
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.focused_field = TextFieldFocus::ExpCount;
                                this.num_edit_buf = this.expedition.count.to_string();
                                cx.notify();
                            }))
                            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                                let dy = match ev.delta {
                                    ScrollDelta::Lines(pt) => pt.y,
                                    ScrollDelta::Pixels(pt) => f32::from(pt.y),
                                };
                                if dy > 0.0 {
                                    this.expedition.count = (this.expedition.count + 1).min(40);
                                } else if dy < 0.0 {
                                    this.expedition.count = this.expedition.count.saturating_sub(1).max(1);
                                }
                                cx.notify();
                            })),
                    )
                    .child(div().text_size(px(12.5)).text_color(hex(MUTED)).child("Most remnants"))
                    .child(
                        div()
                            .id("exp-most-box")
                            .w(px(48.0))
                            .px(px(8.0))
                            .py(px(4.5))
                            .rounded(px(4.0))
                            .bg(hex(FIELD))
                            .border_1()
                            .border_color(hex(if most_focused { GOLD } else { EDGE }))
                            .cursor_text()
                            .text_size(px(13.0))
                            .text_color(hex(if self.expedition.most_remnants.is_none() && !most_focused { MUTED } else { TEXT }))
                            .child(most_text)
                            .tooltip(|_, cx| tooltip_view("Most remnants", "Every remnant makes the monsters harder. The plan sets off no more than this many.", "", cx))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.focused_field = TextFieldFocus::ExpMost;
                                this.num_edit_buf = this.expedition.most_remnants.map_or_else(String::new, |n| n.to_string());
                                cx.notify();
                            }))
                            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                                let dy = match ev.delta {
                                    ScrollDelta::Lines(pt) => pt.y,
                                    ScrollDelta::Pixels(pt) => f32::from(pt.y),
                                };
                                let cur = this.expedition.most_remnants.map_or(-1_i32, |n| n as i32);
                                let next = if dy > 0.0 {
                                    (cur + 1).min(40)
                                } else if dy < 0.0 {
                                    (cur - 1).max(-1)
                                } else {
                                    cur
                                };
                                this.expedition.most_remnants = if next < 0 { None } else { Some(next as usize) };
                                cx.notify();
                            })),
                    )
                    .child(
                        checkbox_visual("Keep out of walls", self.expedition.use_walls)
                            .id("exp-walls")
                            .px(px(4.0))
                            .tooltip(|_, cx| {
                                tooltip_view(
                                    "Keep out of walls",
                                    "Places no explosive in the red shaded parts, read from the outlines of the walls on the map. If open ground is red, click on it.",
                                    "",
                                    cx,
                                )
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                let enabled = !this.expedition.use_walls;
                                this.expedition.toggle_walls(enabled);
                                cx.notify();
                            })),
                    )
                    .child(div().w(px(6.0)))
                    .child(
                        render_icon_button("Plan", Some("plan"), true, false, has_marks)
                            .id("exp-plan")
                            .tooltip(|_, cx| tooltip_view("Plan", "Looks for the chain of explosives that uncovers the most, around your marks.", "Enter", cx))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.expedition.start_plan(vec![]);
                                cx.notify();
                            })),
                    )
                    .child(
                        render_icon_button("Undo", Some("undo"), false, false, has_marks)
                            .id("exp-undo")
                            .tooltip(|_, cx| tooltip_view("Undo", "Takes back the last mark.", "Ctrl+Z", cx))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.expedition.undo();
                                cx.notify();
                            })),
                    )
                    .child(
                        render_icon_button("Clear marks", Some("clear"), false, false, has_marks)
                            .id("exp-clear")
                            .tooltip(|_, cx| tooltip_view("Clear marks", "Removes every mark you made. Undo brings them back.", "", cx))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.expedition.clear_marks();
                                cx.notify();
                            })),
                    )
                    .child(
                        render_icon_button(
                            if self.expedition.over_on { "Hide from the game" } else { "On the game's map" },
                            Some("place"),
                            false,
                            self.expedition.over_on,
                            true,
                        )
                        .id("exp-over")
                        .tooltip(|_, cx| {
                            tooltip_view(
                                "On the game's map",
                                "Draws the planned explosives over the map in the game. Open the map there: a map without a plan is read and planned first.",
                                "",
                                cx,
                            )
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.expedition.toggle_on_game();
                            cx.notify();
                        })),
                    )
                    .child(div().flex_1())
                    .child(make_slider(
                        3,
                        "brush",
                        "Brush",
                        brush_pct,
                        "Brush radius for left-drag (priority) and right-drag (avoid) painting. Keys: [ and ].".into(),
                        66.0,
                        cx,
                    ))
                    .child(div().w(px(6.0)))
                    .child(make_slider(
                        0,
                        "lines",
                        "Lines",
                        self.expedition.shown.lines,
                        "How strongly the blast circles and connecting lines are drawn.".into(),
                        78.0,
                        cx,
                    ))
                    .child(div().w(px(6.0)))
                    .child(make_slider(1, "numbers", "Numbers", self.expedition.shown.numbers, "How strongly the numbers and START label are drawn.".into(), 78.0, cx))
                    .child(div().w(px(6.0)))
                    .child(make_slider(
                        2,
                        "frames",
                        "Icon frames",
                        self.expedition.shown.frames,
                        "How strongly the colored icon frames are drawn (does not affect the mask).".into(),
                        78.0,
                        cx,
                    )),
            )
            .when(!self.expedition.status.is_empty() || self.expedition.bar.share > 0.0, |el| {
                el.child(div().w_full().h(px(28.0)).flex().items_center().child(self.expedition.bar.render_inline("")))
            });

        let exp_canvas_tracker = self.map_view.canvas_bounds.clone();
        let body: AnyElement = if let (Some(base_pic), Some(raw_img)) = (self.expedition.rendered.clone(), &self.expedition.image) {
            let scale = self.expedition.scale();
            let (left_c, top_c) = self.expedition.corner();
            let img_left = -(left_c * scale) as f32;
            let img_top = -(top_c * scale) as f32;
            let img_w = (f64::from(raw_img.width()) * scale) as f32;
            let img_h = (f64::from(raw_img.height()) * scale) as f32;

            let mut layers = div().absolute().left(px(img_left)).top(px(img_top)).w(px(img_w)).h(px(img_h)).child(img(base_pic).absolute().inset_0().size_full());

            if !self.expedition.hidden {
                if let Some(m) = self.expedition.mask_render.clone() {
                    layers = layers.child(img(m).absolute().inset_0().size_full());
                }
                if self.expedition.shown.frames > 0
                    && let Some(f) = self.expedition.frames_render.clone()
                {
                    layers = layers.child(div().absolute().inset_0().opacity(f32::from(self.expedition.shown.frames) / 100.0).child(img(f).size_full()));
                }
                if let Some(u) = self.expedition.marks_render.clone() {
                    layers = layers.child(img(u).absolute().inset_0().size_full());
                }
                if self.expedition.shown.lines > 0
                    && let Some(l) = self.expedition.lines_render.clone()
                {
                    layers = layers.child(div().absolute().inset_0().opacity(f32::from(self.expedition.shown.lines) / 100.0).child(img(l).size_full()));
                }
                if self.expedition.shown.numbers > 0
                    && let Some(n) = self.expedition.numbers_render.clone()
                {
                    layers = layers.child(div().absolute().inset_0().opacity(f32::from(self.expedition.shown.numbers) / 100.0).child(img(n).size_full()));
                }
            }

            let cursor_ring = self.map_view.cursor.map(|(cx_p, cy_p)| {
                if self.map_view.shift {
                    // Distinct gold detonator target reticle + label when holding Shift
                    let r = 14.0_f32;
                    div()
                        .absolute()
                        .left(px(cx_p - r))
                        .top(px(cy_p - r))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .relative()
                                .w(px(r * 2.0))
                                .h(px(r * 2.0))
                                .rounded(px(r))
                                .bg(hex_alpha(GOLD, 48))
                                .border_2()
                                .border_color(hex(GOLD))
                                .child(div().absolute().left(px(r - 1.0)).top(px(2.0)).w(px(2.0)).h(px(r * 2.0 - 4.0)).bg(hex(0xfff1c4)))
                                .child(div().absolute().left(px(2.0)).top(px(r - 1.0)).w(px(r * 2.0 - 4.0)).h(px(2.0)).bg(hex(0xfff1c4))),
                        )
                        .child(
                            div()
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(3.0))
                                .bg(hex_alpha(0x14120f, 230))
                                .border_1()
                                .border_color(hex(GOLD))
                                .text_size(px(10.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(hex(GOLD))
                                .child("DETONATOR"),
                        )
                        .into_any_element()
                } else {
                    let rw = (f64::from(self.expedition.brush_radius) * scale) as f32;
                    let rh = (f64::from(self.expedition.brush_radius) * exilekit::expedition::SQUASH * scale) as f32;
                    let (border_col, fill_col) = match self.map_view.drag.map(|d| d.button) {
                        Some(MouseButton::Left) => (hex(0x40ff98), hex_alpha(0x30ff90, 40)),
                        Some(MouseButton::Right) => (hex(0xff4050), hex_alpha(0xff3848, 45)),
                        _ => (hex_alpha(0xffffff, 145), hex_alpha(0xffffff, 14)),
                    };
                    div()
                        .absolute()
                        .left(px(cx_p - rw))
                        .top(px(cy_p - rh))
                        .w(px(rw * 2.0))
                        .h(px(rh * 2.0))
                        .rounded(px(rw.max(rh)))
                        .bg(fill_col)
                        .border_1()
                        .border_color(border_col)
                        .into_any_element()
                }
            });

            div()
                .id("exp-map-canvas")
                .flex_1()
                .w_full()
                .relative()
                .overflow_hidden()
                .bg(hex(BACK))
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    if !*hovered && this.map_view.cursor.take().is_some() {
                        cx.notify();
                    }
                }))
                .on_modifiers_changed(cx.listener(|this, ev: &gpui::ModifiersChangedEvent, _, cx| {
                    if this.map_view.shift != ev.modifiers.shift {
                        this.map_view.shift = ev.modifiers.shift;
                        cx.notify();
                    }
                }))
                .when(self.map_view.shift, |el| el.cursor_pointer())
                .when(!self.map_view.shift, |el| el.cursor_crosshair())
                .child(layers)
                .when_some(cursor_ring, |el, ring| el.child(ring))
                .child(
                    canvas(
                        move |bounds, _, _| {
                            exp_canvas_tracker.set(bounds);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                        let (lx, ly) = this.exp_local_pos(ev.position);
                        let (mx, my) = this.expedition.on_map(lx, ly);
                        if !ev.modifiers.shift {
                            this.expedition.begin_stroke();
                        }
                        this.map_view.drag = Some(ExpDrag {
                            button: MouseButton::Left,
                            from_x: lx,
                            from_y: ly,
                            map_x: mx,
                            map_y: my,
                            last_x: mx,
                            last_y: my,
                            shift: ev.modifiers.shift,
                            painted: false,
                        });
                        cx.notify();
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                        let (lx, ly) = this.exp_local_pos(ev.position);
                        let (mx, my) = this.expedition.on_map(lx, ly);
                        this.expedition.begin_stroke();
                        this.map_view.drag = Some(ExpDrag {
                            button: MouseButton::Right,
                            from_x: lx,
                            from_y: ly,
                            map_x: mx,
                            map_y: my,
                            last_x: mx,
                            last_y: my,
                            shift: false,
                            painted: false,
                        });
                        cx.notify();
                    }),
                )
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(|this, ev: &MouseDownEvent, _, _| {
                        let (lx, ly) = this.exp_local_pos(ev.position);
                        let (mx, my) = this.expedition.on_map(lx, ly);
                        this.map_view.drag = Some(ExpDrag {
                            button: MouseButton::Middle,
                            from_x: lx,
                            from_y: ly,
                            map_x: mx,
                            map_y: my,
                            last_x: mx,
                            last_y: my,
                            shift: false,
                            painted: false,
                        });
                    }),
                )
                .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                    let (lx, ly) = this.exp_local_pos(ev.position);
                    this.map_view.cursor = Some((lx as f32, ly as f32));
                    this.map_view.shift = ev.modifiers.shift;
                    if let Some(mut drag) = this.map_view.drag {
                        let now = this.expedition.on_map(lx, ly);
                        match drag.button {
                            MouseButton::Middle => {
                                this.expedition.move_view(drag.map_x - now.0, drag.map_y - now.1);
                            }
                            MouseButton::Left if !drag.shift => {
                                let moved = (lx - drag.from_x).abs().max((ly - drag.from_y).abs()) >= DRAG;
                                if drag.painted || moved {
                                    let prev = if drag.painted { (drag.last_x, drag.last_y) } else { (drag.map_x, drag.map_y) };
                                    this.expedition.paint_brush_segment(prev, now, 1);
                                    drag.painted = true;
                                    drag.last_x = now.0;
                                    drag.last_y = now.1;
                                    this.map_view.drag = Some(drag);
                                }
                            }
                            MouseButton::Right => {
                                let moved = (lx - drag.from_x).abs().max((ly - drag.from_y).abs()) >= DRAG;
                                if drag.painted || moved {
                                    let prev = if drag.painted { (drag.last_x, drag.last_y) } else { (drag.map_x, drag.map_y) };
                                    this.expedition.paint_brush_segment(prev, now, -1);
                                    drag.painted = true;
                                    drag.last_x = now.0;
                                    drag.last_y = now.1;
                                    this.map_view.drag = Some(drag);
                                }
                            }
                            _ => {}
                        }
                    }
                    cx.notify();
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        if let Some(drag) = this.map_view.drag.take()
                            && drag.button == MouseButton::Left
                        {
                            this.expedition.finish_stroke((drag.map_x, drag.map_y), true, drag.shift, drag.painted);
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_up(
                    MouseButton::Right,
                    cx.listener(|this, _, _, cx| {
                        if let Some(drag) = this.map_view.drag.take()
                            && drag.button == MouseButton::Right
                        {
                            this.expedition.finish_stroke((drag.map_x, drag.map_y), false, false, drag.painted);
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_up(
                    MouseButton::Middle,
                    cx.listener(|this, _, _, _| {
                        this.map_view.drag = None;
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
                .into_any_element()
        } else {
            div()
                .flex_1()
                .w_full()
                .bg(hex(BACK))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .child(div().text_size(px(20.0)).font_weight(FontWeight::SEMIBOLD).text_color(hex(TEXT)).child("Plan where the explosives go"))
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(hex(MUTED))
                        .text_center()
                        .child("Open the map overlay in the game, press PrintScreen, then come back here.\nThe icons are found, and a chain that uncovers the most is drawn on the map."),
                )
                .child(
                    div().pt(px(6.0)).child(
                        render_icon_button("Use the copied screenshot", Some("paste"), true, false, true)
                            .id("exp-paste-hero")
                            .tooltip(|_, cx| tooltip_view("Use the copied screenshot", "Uses the picture you copied last.", "Ctrl+V", cx))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.expedition.paste_clipboard();
                                cx.notify();
                            })),
                    ),
                )
                .into_any_element()
        };

        div()
            .size_full()
            .bg(hex(BACK))
            .flex()
            .flex_col()
            .child(bar)
            .child(body)
            .child(div().px(px(12.0)).py(px(5.0)).bg(hex(BACK)).text_size(px(12.0)).text_color(hex(MUTED)).child(EXP_HINT))
            .into_any_element()
    }
}
