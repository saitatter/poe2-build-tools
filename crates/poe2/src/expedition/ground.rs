// SPDX-License-Identifier: AGPL-3.0-only
//! Where the ground is open on the map. Reading it from a picture is not ported yet.
use super::Point;

/// Ground is counted in cells of this many pixels.
const CELL: f64 = 4.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Ground {
    width: usize,
    height: usize,
    open: Vec<bool>,
    /// The open cells and those that touch one: beside a wall is no wall, for a wire.
    free: Vec<bool>,
}

impl Ground {
    /// open: whether an explosive can lie in a cell (column, row), which leaves some room beside walls.
    pub fn from_fn(width: usize, height: usize, open: impl Fn(usize, usize) -> bool) -> Self {
        let cells = || (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        let open: Vec<bool> = cells().map(|(x, y)| open(x, y)).collect();
        let is = |x: usize, y: usize| x < width && y < height && open[y * width + x];
        let free = cells().map(|(x, y)| is(x, y) || is(x + 1, y) || is(x, y + 1) || is(x.wrapping_sub(1), y) || is(x, y.wrapping_sub(1))).collect();
        Ground { width, height, open, free }
    }

    fn is(&self, cells: &[bool], (x, y): Point) -> bool {
        let (x, y) = ((x / CELL).floor(), (y / CELL).floor());
        x >= 0.0 && y >= 0.0 && x < self.width as f64 && y < self.height as f64 && cells[y as usize * self.width + x as usize]
    }

    pub fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    /// Outside of what was read nothing is known, and it counts as closed.
    pub fn is_open(&self, spot: Point) -> bool {
        self.is(&self.open, spot)
    }

    pub fn on(&self, spots: &[Point]) -> Vec<bool> {
        spots.iter().map(|&spot| self.is_open(spot)).collect()
    }

    /// Whether a wall lies on the straight way from each a to its b: explosives are joined by a wire, and walls stop that too.
    pub fn crossed(&self, a: &[Point], b: &[Point]) -> Vec<bool> {
        let far = a.iter().zip(b).map(|(a, b)| (a.0 - b.0).abs().max((a.1 - b.1).abs())).fold(0.0, f64::max);
        a.iter().zip(b).map(|(&a, &b)| self.crosses(a, b, far)).collect()
    }

    /// The same for one way; far: how long, sideways or up, the longest one is that it is compared with. All are looked at in as many places.
    pub(super) fn crosses(&self, a: Point, b: Point, far: f64) -> bool {
        let steps = (far / (CELL / 2.0)).floor() + 1.0;
        let closed = (0..=steps as usize).map(|n| n as f64 / steps).filter(|part| !self.is(&self.free, (a.0 + (b.0 - a.0) * part, a.1 + (b.1 - a.1) * part)));
        closed.take(2).count() == 2
    }
}
