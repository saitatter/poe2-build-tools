// SPDX-License-Identifier: AGPL-3.0-only
use super::{Into, TEMPLE_BUTTONS};
use crate::{
    look::{
        BACK, BUSY, EDGE, FIELD, GOLD, GOOD, MUTED, NAV_HOVER, PANEL, TEXT, checkbox_visual, hex, render_button_visual, render_icon_button, section_head, tooltip_view,
    },
    window::AppWindow,
};
use exilekit::temple::{
    KINDS, Room, Stat, Tile, card_name, cell_name,
    plan::{Goal, Wishes},
};
use gpui::{
    AnyElement, Bounds, ClickEvent, Context, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, SharedString, Stateful, canvas, div, img,
    prelude::*, px,
};
use std::{cell::Cell, rc::Rc};

pub const SIDE_PANEL: f32 = 356.0;
const WALKS: [(&str, f32, &str); 3] = [
    ("Any", 0.0, "The length of the walk does not count."),
    ("Short", 1.0, "A longer walk counts against a layout, as usual."),
    ("Shortest", 2.5, "Side branches and detours count much more than usual."),
];

/// Where the grid is in the window, for the mouse.
#[derive(Default)]
pub(crate) struct TempleView {
    bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl TempleView {
    pub(crate) fn size(&self) -> Option<(f32, f32)> {
        let b = self.bounds.get().size;
        (f32::from(b.width) > 1.0).then(|| (f32::from(b.width), f32::from(b.height)))
    }
}

fn help(label: &str) -> &'static str {
    TEMPLE_BUTTONS.iter().find(|(name, _)| *name == label).map_or("", |(_, text)| text)
}

impl AppWindow {
    pub(crate) fn temple_shortcut(&mut self, key: &str, ctrl: bool) -> bool {
        match key {
            "v" if ctrl => self.temple.paste(),
            "z" if ctrl => self.temple.undo(),
            "enter" => self.temple.start_plan(),
            "escape" if self.temple.chosen.is_some() => self.temple.chosen = None,
            _ => return false,
        }
        true
    }

    fn temple_button(
        &self,
        label: &'static str,
        icon: &'static str,
        primary: bool,
        enabled: bool,
        keys: &'static str,
        act: fn(&mut AppWindow),
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        render_icon_button(label, Some(icon), primary, false, enabled)
            .id(SharedString::from(format!("temple-{label}")))
            .tooltip(move |_, cx| tooltip_view(label, help(label), keys, cx))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if enabled {
                    act(this);
                    cx.notify();
                }
            }))
    }

    pub(crate) fn render_temple(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .size_full()
            .bg(hex(BACK))
            .flex()
            .flex_col()
            .child(self.temple_bar(cx))
            .child(div().flex_1().w_full().min_h_0().flex().flex_row().child(self.temple_grid(cx)).child(self.temple_side(cx)))
            .into_any_element()
    }

    fn temple_bar(&self, cx: &mut Context<Self>) -> gpui::Div {
        let t = &self.temple;
        let watch = render_icon_button(if t.watching.is_some() { "Stop looking" } else { "Read from the game" }, Some("collect"), false, t.watching.is_some(), true)
            .id("temple-watch")
            .tooltip(|_, cx| tooltip_view("Read from the game", help("Read from the game"), "", cx))
            .on_click(cx.listener(|this, _, _, cx| {
                this.temple.watch();
                cx.notify();
            }));
        let over = render_icon_button("Show over the game", Some("show"), false, t.over.on(), true)
            .id("temple-over")
            .tooltip(|_, cx| tooltip_view("Show over the game", help("Show over the game"), "", cx))
            .on_click(cx.listener(|this, _, _, cx| {
                this.temple.toggle_over();
                cx.notify();
            }));
        let open = render_icon_button("Open file", Some("open"), false, false, true)
            .id("temple-open")
            .tooltip(|_, cx| tooltip_view("Open file", help("Open file"), "", cx))
            .on_click(cx.listener(|_, _, _, cx| {
                let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some("Screenshot with the Temple Console open".into()),
                });
                cx.spawn(async move |this, cx| {
                    if let Ok(Ok(Some(paths))) = paths.await
                        && let Some(path) = paths.first().cloned()
                    {
                        let _ = this.update(cx, |win, cx| {
                            win.temple.open_file(&path);
                            cx.notify();
                        });
                    }
                })
                .detach();
            }));
        div()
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
                    .flex_wrap()
                    .child(watch)
                    .child(over)
                    .child(self.temple_button("Copied screenshot", "paste", false, true, "Ctrl+V", |w| w.temple.paste(), cx))
                    .child(open)
                    .child(div().w(px(8.0)))
                    .child(self.temple_button("Plan", "plan", true, !t.hand.is_empty(), "Enter", |w| w.temple.start_plan(), cx))
                    .child(self.temple_button("I placed these", "check", false, t.plan.as_ref().is_some_and(|p| !p.moves.is_empty()), "", |w| w.temple.placed(), cx))
                    .child(self.temple_button("Undo", "undo", false, true, "Ctrl+Z", |w| w.temple.undo(), cx))
                    .child(self.temple_button("Clear", "clear", false, true, "", |w| w.temple.clear(), cx)),
            )
            .child(
                div()
                    .w_full()
                    .min_h(px(28.0))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .text_size(px(12.5))
                    .when(t.bar.share > 0.0, |el| {
                        let done = div().h_full().w(gpui::relative(t.bar.share)).rounded(px(3.0)).bg(hex(BUSY));
                        el.child(div().flex_none().w(px(220.0)).h(px(6.0)).rounded(px(3.0)).bg(hex(FIELD)).child(done))
                    })
                    .text_color(hex(if t.bar.color == 0 { MUTED } else { t.bar.color }))
                    .child(if t.bar.words.is_empty() { "Read the temple from the game or a screenshot, or build it here.".to_owned() } else { t.bar.words.clone() }),
            )
    }

    fn temple_cell(&self, at: Point<Pixels>) -> Option<usize> {
        let b = self.temple_view.bounds.get();
        self.temple.cell_at(f32::from(at.x - b.origin.x), f32::from(at.y - b.origin.y))
    }

    fn temple_grid(&self, cx: &mut Context<Self>) -> AnyElement {
        let bounds = self.temple_view.bounds.clone();
        let words = self
            .temple
            .hover
            .map_or_else(|| "Left click: put the chosen room, or raise the tier of the one there  |  Right click: remove".to_owned(), |cell| self.temple.about(cell));
        div()
            .flex_1()
            .h_full()
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("temple-grid")
                    .flex_1()
                    .w_full()
                    .relative()
                    .overflow_hidden()
                    .cursor_pointer()
                    .when_some(self.temple.drawn.clone(), |el, picture| el.child(img(picture).absolute().inset_0().size_full()))
                    .child(canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {}).absolute().inset_0())
                    .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                        let cell = this.temple_cell(ev.position);
                        if this.temple.hover != cell {
                            this.temple.hover = cell;
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                            if let Some(cell) = this.temple_cell(ev.position) {
                                this.temple.click_cell(cell);
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                            if let Some(cell) = this.temple_cell(ev.position) {
                                this.temple.empty_cell(cell);
                                cx.notify();
                            }
                        }),
                    ),
            )
            .child(div().w_full().px(px(12.0)).py(px(5.0)).text_size(px(12.5)).text_color(hex(MUTED)).child(words))
            .into_any_element()
    }

    fn temple_side(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("temple-side")
            .w(px(SIDE_PANEL))
            .h_full()
            .flex_none()
            .overflow_y_scroll()
            .bg(hex(PANEL))
            .border_l_1()
            .border_color(hex(EDGE))
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(self.temple_wishes(cx))
            .child(self.temple_hand(cx))
            .when_some(self.temple_steps(), |el, steps| el.child(steps))
            .when_some(self.temple_medals(cx), |el, medals| el.child(medals))
            .child(self.temple_gives())
            .into_any_element()
    }

    fn temple_choice(&self, label: &'static str, text: &'static str, on: bool, act: impl Fn(&mut AppWindow) + 'static, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        render_button_visual(label, false, on, true)
            .id(SharedString::from(format!("temple-choice-{label}")))
            .tooltip(move |_, cx| tooltip_view(label, text, "", cx))
            .on_click(cx.listener(move |this, _, _, cx| {
                act(this);
                cx.notify();
            }))
    }

    fn temple_wishes(&self, cx: &mut Context<Self>) -> gpui::Div {
        let Wishes { goal, walk, most_tier } = self.temple.wishes;
        let mut goals = div().flex().flex_row().gap(px(6.0));
        for (one, id, text) in Goal::ALL {
            let label = match id {
                "loot" => "Loot",
                "experience" => "Experience",
                _ => "Atziri",
            };
            goals = goals.child(self.temple_choice(label, text, goal == one, move |w| w.temple.wish(|wish| wish.goal = one), cx));
        }
        let mut walks = div().flex().flex_row().items_center().gap(px(6.0)).child(div().text_size(px(12.5)).text_color(hex(MUTED)).child("Walk"));
        for (label, value, text) in WALKS {
            walks = walks.child(self.temple_choice(label, text, (walk - value).abs() < 0.1, move |w| w.temple.wish(|wish| wish.walk = value), cx));
        }
        let tick = |label: &'static str, on: bool, act: fn(&mut AppWindow), cx: &mut Context<Self>| {
            checkbox_visual(label, on).id(SharedString::from(format!("temple-tick-{label}"))).tooltip(move |_, cx| tooltip_view(label, help(label), "", cx)).on_click(
                cx.listener(move |this, _, _, cx| {
                    act(this);
                    cx.notify();
                }),
            )
        };
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(section_head("What the temple is for"))
            .child(goals)
            .child(walks)
            .child(tick("Tier 4", most_tier == 4, |w| w.temple.wish(|wish| wish.most_tier = 7 - wish.most_tier), cx))
            .child(tick("Show the layout to grow into", self.temple.show_target, |w| w.temple.toggle_target(), cx))
    }

    fn temple_card(&self, id: String, tile: Tile, on: bool, hint: &'static str) -> Stateful<gpui::Div> {
        let name = card_name(tile);
        let picture = self.temple.small.get(&(tile.room, if tile.room == Room::Path { tile.exits } else { 0 })).cloned();
        div()
            .id(SharedString::from(id))
            .size(px(40.0))
            .rounded(px(4.0))
            .bg(hex(FIELD))
            .border_1()
            .border_color(hex(if on { GOLD } else { EDGE }))
            .hover(|s| s.bg(hex(NAV_HOVER)).border_color(hex(GOLD)))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .when_some(picture, |el, picture| el.child(img(picture).size(px(32.0))))
            .tooltip(move |_, cx| tooltip_view(name.clone(), hint, "", cx))
    }

    fn temple_hand(&self, cx: &mut Context<Self>) -> gpui::Div {
        let t = &self.temple;
        let mut hand = div().flex().flex_row().flex_wrap().gap(px(5.0));
        for (n, tile) in t.hand.iter().enumerate() {
            hand = hand.child(self.temple_card(format!("temple-hand-{n}"), *tile, false, "In your hand. Click to take it out.").on_click(cx.listener(
                move |this, _, _, cx| {
                    this.temple.drop_card(n);
                    cx.notify();
                },
            )));
        }
        if t.hand.is_empty() {
            hand = hand.child(div().text_size(px(12.5)).text_color(hex(MUTED)).child("No cards yet."));
        }
        let to_hand = t.into == Into::Hand;
        let hint = if to_hand { "Click to add it to your hand." } else { "Click, then click on the grid." };
        let list = |tiles: Vec<Tile>, cx: &mut Context<Self>| {
            let mut row = div().flex().flex_row().flex_wrap().gap(px(4.0));
            for tile in tiles {
                row =
                    row.child(self.temple_card(format!("temple-list-{}-{}", tile.room.kind().id, tile.exits), tile, !to_hand && t.chosen == Some(tile), hint).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.temple.pick(tile);
                            cx.notify();
                        }),
                    ));
            }
            row
        };
        let paths = [5, 10, 3, 6, 12, 9, 7, 14, 13, 11, 15].map(Tile::path).to_vec();
        let rooms = KINDS.iter().filter(|k| k.room != Room::Path && !k.room.special() && (!to_hand || k.room.offered())).map(|k| Tile::new(k.room)).collect();
        let special = KINDS.iter().filter(|k| k.room.special() && (!to_hand || k.room != Room::Architect)).map(|k| Tile::new(k.room)).collect();
        let small = |text: &'static str| div().text_size(px(12.0)).text_color(hex(MUTED)).child(text);
        div()
            .flex()
            .flex_col()
            .gap(px(7.0))
            .child(section_head("Your hand"))
            .child(hand)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(6.0))
                    .child(self.temple_choice("Cards in hand", help("Cards in hand"), to_hand, |w| (w.temple.into, w.temple.chosen) = (Into::Hand, None), cx))
                    .child(self.temple_choice("Rooms in the temple", help("Rooms in the temple"), !to_hand, |w| w.temple.into = Into::Temple, cx)),
            )
            .child(small("Paths, by their open sides"))
            .child(list(paths, cx))
            .child(small("Rooms"))
            .child(list(rooms, cx))
            .child(small("Restricted rooms"))
            .child(list(special, cx))
    }

    fn temple_steps(&self) -> Option<gpui::Div> {
        let plan = self.temple.plan.as_ref()?;
        let line = |mark: String, words: String, color: u32| {
            div()
                .flex()
                .flex_row()
                .gap(px(8.0))
                .text_size(px(13.0))
                .child(div().w(px(18.0)).font_weight(FontWeight::BOLD).text_color(hex(GOOD)).child(mark))
                .child(div().flex_1().text_color(hex(color)).child(words))
        };
        let mut out = div().flex().flex_col().gap(px(4.0)).child(section_head("Place in this order"));
        for (n, step) in plan.moves.iter().enumerate() {
            out = out.child(line((n + 1).to_string(), format!("{} on {}", card_name(step.tile), cell_name(step.cell)), TEXT));
        }
        for card in &plan.unused {
            let Some(tile) = self.temple.hand.get(*card) else { continue };
            let why = if tile.room.special() { "on a lit cell beside your way" } else { "leave it, no cell makes the temple better" };
            out = out.child(line(String::new(), format!("{}: {why}", card_name(*tile)), MUTED));
        }
        Some(out)
    }

    fn temple_medals(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let t = &self.temple;
        if t.medals.is_empty() {
            return None;
        }
        let letters: Vec<(usize, &str)> = t.used_medals().map(|(a, letter)| (a.medal, letter)).collect();
        let mut out = div().flex().flex_col().gap(px(5.0)).child(section_head("Medallions, after the cards"));
        for (n, medal) in t.medals.iter().enumerate() {
            let advice = t.advice.iter().find(|a| a.medal == n);
            let letter = letters.iter().find(|(at, _)| *at == n).map_or("", |(_, letter)| letter);
            let (name, does) = (medal.name(), format!("It {}. Click to take it off this list.", medal.does()));
            out = out.child(
                div()
                    .id(SharedString::from(format!("temple-medal-{n}")))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .cursor_pointer()
                    .child(div().w(px(12.0)).text_size(px(13.0)).font_weight(FontWeight::BOLD).text_color(hex(0x78c8ff)).child(letter))
                    .child(div().size(px(32.0)).flex_none().when_some(t.medal_picture(*medal), |el, picture| el.child(img(picture).size(px(32.0)))))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.5))
                            .text_color(hex(if advice.is_some_and(|a| a.now) { TEXT } else { MUTED }))
                            .child(advice.map_or_else(|| medal.does(), |a| a.words.clone())),
                    )
                    .tooltip(move |_, cx| tooltip_view(name.clone(), does.clone(), "", cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.temple.drop_medal(n);
                        cx.notify();
                    })),
            );
        }
        Some(out)
    }

    fn temple_gives(&self) -> gpui::Div {
        let t = &self.temple;
        let now = t.board.yields(t.wishes.most_tier);
        let then = t.plan.as_ref().map(|p| p.board.yields(t.wishes.most_tier));
        let mut out = div().flex().flex_col().gap(px(3.0)).child(section_head("What the temple gives"));
        let row = |name: String, before: String, after: Option<String>| {
            div()
                .flex()
                .flex_row()
                .text_size(px(12.5))
                .child(div().flex_1().text_color(hex(MUTED)).child(name))
                .child(div().text_color(hex(TEXT)).child(before))
                .when_some(after, |el, after| el.child(div().w(px(70.0)).flex().justify_end().text_color(hex(GOOD)).child(after)))
        };
        let differs = |a: String, b: Option<String>| b.filter(|b| *b != a).map(|b| format!("-> {b}"));
        for stat in Stat::ALL {
            let (a, b) = (now.of(stat), then.as_ref().map(|y| y.of(stat)));
            if a.max(b.unwrap_or(0.0)) >= 0.5 {
                let text = |v: f32| format!("{v:.0}%");
                out = out.child(row(stat.label().into(), text(a), differs(text(a), b.map(text))));
            }
        }
        let walk = t.board.route().to_string();
        let after = differs(walk.clone(), t.plan.as_ref().map(|p| p.board.route().to_string()));
        let atziri = |yes: bool| if yes { "reached" } else { "not yet" }.to_owned();
        let door = atziri(t.board.reaches_atziri());
        let door_after = differs(door.clone(), t.plan.as_ref().map(|p| atziri(p.board.reaches_atziri())));
        out.child(row("Steps to walk through every room".into(), walk, after)).child(row("Atziri's door".into(), door, door_after))
    }
}
