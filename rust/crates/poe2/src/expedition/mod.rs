// SPDX-License-Identifier: AGPL-3.0-only
//! Plan where to place Expedition explosives. It only says where: placing them is up to the player.
pub mod counter;
mod fft2d;
pub mod follow;
mod ground;
mod marks;
mod plan;
pub mod vision;
pub mod walls;

pub use ground::Ground;
pub use marks::{Marks, State};
pub use plan::Plan;
use std::collections::HashMap;

/// (kind, relative value). The values are a judgement, not prices: parse_values() changes them.
pub const KINDS: [(&str, f64); 20] = [
    ("golden chest", 12.0),
    ("currency", 4.0),
    ("unique", 2.0),
    ("maps", 2.0),
    ("generic", 1.5),
    ("runes", 3.0),
    ("expedition", 3.0),
    ("fragments", 3.0),
    ("gems", 1.5),
    ("trinkets", 2.0),
    ("essence", 2.0),
    ("armour", 1.0),
    ("weapons", 1.0),
    ("boss", 8.0),
    ("point of interest", 3.0),
    ("cave", 3.0),
    ("remnant", 3.0),
    (MARKED, 3.0),
    ("detonator", 0.0),
    ("explosive", 0.0),
];
const MARKERS: [&str; 2] = ["detonator", "explosive"];
const MARKED: &str = "marked place";
const REMNANT: &str = "remnant";
/// The overlay is seen from an angle: up and down are this much shorter.
pub const SQUASH: f64 = 0.8;
/// Stay this far inside the reach, clicks are not exact.
pub const MARGIN: f64 = 0.92;
/// What one remnant adds to everything uncovered with it or later, a guess.
pub const BOOST: f64 = 0.04;

/// Pixels of the screenshot.
pub type Point = (f64, f64);
pub type Values = HashMap<String, f64>;
/// The explosives in their order.
pub type Chain = Vec<Spot>;

#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub kind: String,
    pub x: f64,
    pub y: f64,
}

impl Target {
    pub fn new(kind: &str, x: f64, y: f64) -> Self {
        Target { kind: kind.into(), x, y }
    }

    pub fn at(&self) -> Point {
        (self.x, self.y)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    pub at: Point,
    /// Indexes of the targets that none before it uncovered.
    pub uncovers: Vec<usize>,
}

/// The distance on the ground, in sideways pixels.
pub fn apart(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot((a.1 - b.1) / SQUASH)
}

/// Placed explosives in the likely order of the chain: always on to the nearest one.
pub fn in_order(start: Point, placed: &[Point]) -> Vec<Point> {
    let (mut left, mut out, mut from) = (placed.to_vec(), vec![], start);
    while let Some(next) = (0..left.len()).min_by(|&a, &b| apart(from, left[a]).total_cmp(&apart(from, left[b]))) {
        from = left.remove(next);
        out.push(from);
    }
    out
}

/// The usual values with those of a text like "currency=5,unique=1".
pub fn parse_values(text: &str) -> Result<Values, String> {
    let mut values: Values = KINDS.iter().map(|&(kind, value)| (kind.into(), value)).collect();
    for part in text.split(',').filter(|part| !part.is_empty()) {
        let (name, number) = part.split_once('=').unwrap_or((part, ""));
        let name = name.trim();
        let known = values.get_mut(name).filter(|_| !MARKERS.contains(&name)).ok_or_else(|| {
            let kinds: Vec<_> = KINDS.iter().map(|k| k.0).filter(|k| !MARKERS.contains(k)).collect();
            format!("unknown kind {name:?}; use: {}", kinds.join(", "))
        })?;
        *known = number.trim().parse().ok().filter(|n: &f64| n.is_finite()).ok_or_else(|| format!("{name} needs a number, not {number:?}"))?;
    }
    Ok(values)
}
