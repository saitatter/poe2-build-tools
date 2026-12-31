// SPDX-License-Identifier: AGPL-3.0-only
//! Floating item card placement (`spot`) matching `poe2/app/card.py`.

pub const GAP: i32 = 6;
pub const WIDE: i32 = 440;
pub const LEAST: i32 = 220;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Rect { x, y, w, h }
    }

    pub fn right(&self) -> i32 {
        self.x + self.w - 1
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.h - 1
    }

    pub fn center_x(&self) -> i32 {
        self.x + self.w / 2
    }

    pub fn center_y(&self) -> i32 {
        self.y + self.h / 2
    }

    pub fn contains_rect(&self, other: &Rect) -> bool {
        other.x >= self.x && other.y >= self.y && other.right() <= self.right() && other.bottom() <= self.bottom()
    }

    pub fn intersects(&self, other: &Rect) -> bool {
        self.x <= other.right() && other.x <= self.right() && self.y <= other.bottom() && other.y <= self.bottom()
    }
}

/// Place a card of size `(wide, high)` beside `anchor` inside `room`, without covering `anchor`.
/// Matches `poe2/app/card.py::spot` pixel-for-pixel (including Qt's inclusive right/bottom math).
pub fn spot(anchor: Rect, wide: i32, high: i32, room: Rect) -> Rect {
    let keep = |value: i32, low: i32, high_lim: i32| value.max(low).min(high_lim.max(low));
    let w = wide.min(room.w);
    let h = high.min(room.h);
    let cx = keep(anchor.center_x() - w / 2, room.x, room.right() - w + 1);
    let cy = keep(anchor.center_y() - h / 2, room.y, room.bottom() - h + 1);
    let candidates = [
        Rect::new(cx, anchor.y - GAP - h, w, h),
        Rect::new(cx, anchor.bottom() + GAP, w, h),
        Rect::new(anchor.right() + GAP, cy, w, h),
        Rect::new(anchor.x - GAP - w, cy, w, h),
    ];
    if let Some(best) = candidates.into_iter().find(|r| room.contains_rect(r)) {
        return best;
    }
    let above = anchor.y - GAP - room.y;
    let below = room.bottom() - anchor.bottom() - GAP;
    let right = room.right() - anchor.right() - GAP;
    let left = anchor.x - GAP - room.x;
    let spaces = [
        (above, Rect::new(cx, room.y, w, above)),
        (below, Rect::new(cx, anchor.bottom() + GAP, w, below)),
        (right, Rect::new(anchor.right() + GAP, cy, right, h)),
        (left, Rect::new(room.x, cy, left, h)),
    ];
    let (best_space, best_rect) = spaces.into_iter().max_by_key(|(s, _)| *s).unwrap();
    if best_space >= LEAST { best_rect } else { Rect::new(room.x, room.y, w, h) }
}
