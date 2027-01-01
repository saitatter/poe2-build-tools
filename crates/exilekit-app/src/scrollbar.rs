// SPDX-License-Identifier: AGPL-3.0-only
//! A slim scrollbar for lists: the thumb can be dragged, and a click beside it goes there.
use crate::look::{FIELD_HOVER, GOLD, hex, hex_alpha};
use gpui::{
    AnyElement, Bounds, DispatchPhase, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, ScrollHandle, canvas, fill, point, prelude::*, px, size,
};
use std::{cell::Cell, rc::Rc};

const WIDTH: f32 = 10.0;
const SHORTEST: f32 = 32.0;

/// (top, height) of the thumb on a track, or None when everything fits. offset: how far it is scrolled.
pub fn thumb(track: f32, view: f32, hidden: f32, offset: f32) -> Option<(f32, f32)> {
    if hidden < 1.0 || view < 1.0 || track <= SHORTEST {
        return None;
    }
    let height = (track * view / (view + hidden)).clamp(SHORTEST, track);
    Some(((track - height) * (offset / hidden).clamp(0.0, 1.0), height))
}

/// How far the list is scrolled when the thumb begins at top.
pub fn scrolled(track: f32, height: f32, hidden: f32, top: f32) -> f32 {
    if track <= height { 0.0 } else { (top / (track - height)).clamp(0.0, 1.0) * hidden }
}

/// What a scrollbar remembers between frames: where the thumb is held.
#[derive(Clone, Default)]
pub struct Grip(Rc<Cell<Option<f32>>>);

/// The bar along the right edge of the (relative) parent of the list that the handle belongs to.
pub fn scrollbar(handle: &ScrollHandle, grip: &Grip) -> AnyElement {
    let (handle, grip) = (handle.clone(), grip.0.clone());
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, (), window, _| {
            let track = f32::from(bounds.size.height);
            let hidden = f32::from(handle.max_offset().y);
            let Some((top, height)) = thumb(track, f32::from(handle.bounds().size.height), hidden, -f32::from(handle.offset().y)) else {
                grip.set(None);
                return;
            };
            let place = Bounds::new(bounds.origin + point(px(2.0), px(top)), size(px(WIDTH - 4.0), px(height)));
            let mouse = window.mouse_position();
            let color = if grip.get().is_some() {
                hex(GOLD)
            } else if bounds.contains(&mouse) {
                hex_alpha(GOLD, 170)
            } else {
                hex(FIELD_HOVER)
            };
            window.paint_quad(fill(place, color).corner_radii(px(3.0)));

            let go = {
                let handle = handle.clone();
                move |top: f32| handle.set_offset(point(handle.offset().x, px(-scrolled(track, height, hidden, top))))
            };
            let (held, moved) = (grip.clone(), go.clone());
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture || event.button != MouseButton::Left || !bounds.contains(&event.position) {
                    return;
                }
                let y = f32::from(event.position.y - bounds.origin.y);
                let inside = if (top..top + height).contains(&y) { y - top } else { height / 2.0 };
                held.set(Some(inside));
                moved(y - inside);
                cx.stop_propagation();
                window.refresh();
            });
            let held = grip.clone();
            let was_over = bounds.contains(&mouse);
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, _| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                match held.get() {
                    Some(inside) if event.dragging() => {
                        go(f32::from(event.position.y - bounds.origin.y) - inside);
                        window.refresh();
                    }
                    // released outside of the window
                    Some(_) => {
                        held.set(None);
                        window.refresh();
                    }
                    None if bounds.contains(&event.position) != was_over => window.refresh(),
                    None => {}
                }
            });
            let held = grip.clone();
            window.on_mouse_event(move |_: &MouseUpEvent, _, window, _| {
                if held.take().is_some() {
                    window.refresh();
                }
            });
        },
    )
    .absolute()
    .top_0()
    .right_0()
    .h_full()
    .w(px(WIDTH))
    .into_any_element()
}

#[test]
fn the_thumb_shows_the_place_and_leads_back_to_it() {
    assert_eq!(thumb(400.0, 400.0, 0.0, 0.0), None);
    let (top, height) = thumb(400.0, 400.0, 1200.0, 600.0).unwrap();
    assert_eq!((top, height), (150.0, 100.0));
    assert_eq!(scrolled(400.0, height, 1200.0, top), 600.0);
    // a long list keeps a thumb that can be held, and it stops at the ends
    let (top, height) = thumb(400.0, 400.0, 1e6, 1e6).unwrap();
    assert_eq!((top, height), (400.0 - SHORTEST, SHORTEST));
    assert_eq!(scrolled(400.0, height, 1e6, 9000.0), 1e6);
}
