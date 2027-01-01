// SPDX-License-Identifier: AGPL-3.0-only
//! What is marked by hand on the map of an Expedition, and the plan that follows from it.
use super::{Chain, Ground, MARGIN, MARKED, Plan, Point, REMNANT, SQUASH, Spot, Target, Values, apart, in_order};
use std::{collections::BTreeSet, sync::atomic::AtomicBool};

/// So far beside its place an explosive still counts as the planned one.
const ASIDE: f64 = 12.0;
/// How good a plan close to the one until now has to be, next to the best.
const KEEP: f64 = 0.95;
/// A click this close to an icon means the icon.
const NEAR: f64 = 16.0;

/// What is saved of the marks.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct State {
    pub start: Option<Point>,
    pub added: Vec<Target>,
    pub must: Vec<Point>,
    pub forbid: Vec<Point>,
    pub avoid: Vec<(f64, f64, f64)>,
}

/// In pixels of the screenshot. Targets are named by place, so that saved marks fit again.
#[derive(Debug, Clone, Default)]
pub struct Marks {
    pub found: Vec<Target>,
    pub start: Option<Point>,
    pub added: Vec<Target>,
    pub must: Vec<Point>,
    pub forbid: Vec<Point>,
    /// Circles (x, y, radius) in which nothing is placed.
    pub avoid: Vec<(f64, f64, f64)>,
    /// None to place explosives anywhere.
    pub ground: Option<Ground>,
    /// The explosives that lie in the game already, in the order of the chain.
    pub placed: Vec<Point>,
    /// (how many the game says are left, whether any is placed)
    pub left: Option<(usize, bool)>,
    /// Placed ones that were never seen.
    pub unseen: usize,
    /// The one that was placed last, when that was seen.
    pub last: Option<Point>,
    past: Vec<State>,
}

/// Inside a circle on the ground, which the overlay shows flattened.
fn inside(p: Point, (x, y, r): (f64, f64, f64)) -> bool {
    (p.0 - x).powi(2) + ((p.1 - y) / SQUASH).powi(2) <= r * r
}

impl Marks {
    pub fn new(found: Vec<Target>, start: Option<Point>) -> Self {
        Marks { found, start, ..Marks::default() }
    }

    pub fn targets(&self) -> Vec<Target> {
        [&self.found[..], &self.added].concat()
    }

    fn places(&self) -> impl Iterator<Item = Point> {
        self.found.iter().chain(&self.added).map(Target::at)
    }

    pub fn state(&self) -> State {
        State { start: self.start, added: self.added.clone(), must: self.must.clone(), forbid: self.forbid.clone(), avoid: self.avoid.clone() }
    }

    pub fn restore(&mut self, state: &State) {
        self.start = state.start.or(self.start);
        self.added = state.added.clone();
        let places: Vec<Point> = self.places().collect();
        let known = |marked: &[Point]| marked.iter().copied().filter(|p| places.contains(p)).collect();
        (self.must, self.forbid) = (known(&state.must), known(&state.forbid));
        self.avoid = state.avoid.clone();
    }

    pub fn remember(&mut self) {
        self.past.push(self.state());
    }

    pub fn undo(&mut self) {
        if let Some(state) = self.past.pop() {
            self.start = None;
            self.restore(&state);
        }
    }

    pub fn clear(&mut self) {
        self.remember();
        self.added.clear();
        self.must.clear();
        self.forbid.clear();
        self.avoid.clear();
    }

    fn at(&self, x: f64, y: f64) -> Option<Point> {
        let far = |p: &Point| (p.0 - x).hypot(p.1 - y);
        self.places().min_by(|a, b| far(a).total_cmp(&far(b))).filter(|p| far(p) <= NEAR)
    }

    pub fn add(&mut self, x: f64, y: f64) {
        let place = Target::new(MARKED, x.trunc(), y.trunc());
        self.must.push(place.at());
        self.added.push(place);
    }

    /// A click (r = 0) or a circle.
    pub fn important(&mut self, x: f64, y: f64, r: f64) {
        self.remember();
        if r > 0.0 {
            let places: Vec<Point> = self.places().filter(|&p| inside(p, (x, y, r))).collect();
            self.forbid.retain(|p| !places.contains(p));
            for &place in &places {
                if !self.must.contains(&place) {
                    self.must.push(place);
                }
            }
            if places.is_empty() {
                self.add(x, y);
            }
            return;
        }
        match self.at(x, y) {
            None => self.add(x, y),
            Some(place) if self.must.contains(&place) => {
                self.must.retain(|&p| p != place);
                self.added.retain(|t| t.at() != place);
            }
            Some(place) => {
                self.must.push(place);
                self.forbid.retain(|&p| p != place);
            }
        }
    }

    /// A click on an icon: no blast on it. A circle: no explosive placed in it. A click in a circle removes the circle.
    pub fn keep_off(&mut self, x: f64, y: f64, r: f64) {
        self.remember();
        if r > 0.0 {
            self.avoid.push((x.trunc(), y.trunc(), r.trunc()));
            return;
        }
        match self.at(x, y) {
            None => self.avoid.retain(|&circle| !inside((x, y), circle)),
            Some(place) if self.forbid.contains(&place) => self.forbid.retain(|&p| p != place),
            Some(place) => {
                self.forbid.push(place);
                self.must.retain(|&p| p != place);
            }
        }
    }

    pub fn indexes(&self, places: &[Point]) -> Vec<usize> {
        self.places().enumerate().filter(|(_, p)| places.contains(p)).map(|(n, _)| n).collect()
    }

    /// Indexes of the targets in the blast of the placed explosives.
    pub fn covered(&self, radius: f64) -> BTreeSet<usize> {
        self.places().enumerate().filter(|&(_, p)| self.placed.iter().any(|&e| apart(p, e) <= radius)).map(|(n, _)| n).collect()
    }

    /// How many explosives there are in all, by the number in the game; count: what was thought until now.
    pub fn tally(&mut self, count: usize) -> usize {
        self.unseen = 0;
        match self.left {
            None | Some((0, false)) => count,
            Some((left, false)) => left,
            Some((left, true)) => {
                self.unseen = count.saturating_sub(left + self.placed.len());
                left + self.placed.len() + self.unseen
            }
        }
    }

    /// places: all placed explosives that were seen. latest: those that were placed just now. One that was only walked past lies
    /// somewhere in the chain, not at its end.
    pub fn lie(&mut self, places: &[Point], latest: &[Point]) {
        let order = |from: Option<Point>, some: &[Point]| from.map_or_else(|| some.to_vec(), |from| in_order(from, some));
        let latest = order(self.placed.last().copied().or(self.start), latest);
        let mut kept: Vec<Point> = self.placed.iter().copied().filter(|p| places.contains(p) && !latest.contains(p)).collect();
        self.last = self.last.filter(|last| kept.contains(last));
        if kept.len() + latest.len() < places.len() {
            let others: Vec<Point> = places.iter().copied().filter(|&p| Some(p) != self.last && !latest.contains(&p)).collect();
            kept = order(self.start, &others);
            kept.extend(self.last);
        }
        self.last = latest.last().copied().or(self.last);
        self.placed = [kept, latest].concat();
    }

    /// The chain of the explosives that are left, after those that are placed. keep: the plan until now; one close to it is preferred
    /// when it is about as good, so that one explosive a little aside does not turn everything over.
    pub fn plan(&self, count: usize, reach: f64, radius: f64, values: &Values, max_remnants: Option<usize>, keep: &[Spot]) -> (Chain, f64) {
        let Some(start) = self.placed.last().copied().or(self.start) else { return (vec![], 0.0) };
        let (all, done) = (self.targets(), self.covered(radius));
        let left: Vec<usize> = (0..all.len()).filter(|n| !done.contains(n)).collect();
        let targets: Vec<Target> = left.iter().map(|&n| all[n].clone()).collect();
        let among_left = |places: &[Point]| -> Vec<usize> { self.indexes(places).iter().filter_map(|n| left.iter().position(|l| l == n)).collect() };
        let (must, forbid) = (among_left(&self.must), among_left(&self.forbid));
        let count = count.saturating_sub(self.placed.len() + self.unseen);
        let plan = Plan {
            max_remnants: max_remnants.map(|most| most.saturating_sub(done.iter().filter(|&&n| all[n].kind == REMNANT).count())),
            avoid: &self.avoid,
            must: &must,
            forbid: &forbid,
            ground: self.ground.as_ref(),
            ..Plan::new(&targets, start, count, reach * MARGIN, radius * MARGIN, values)
        };
        let mut found = plan.best();
        if !keep.is_empty() && !targets.is_empty() && count > 0 {
            let near = plan.search(0.0, &keep.iter().map(|c| c.at).collect::<Vec<_>>(), &AtomicBool::new(false));
            if !near.0.is_empty() && near.1 >= KEEP * found.1 {
                found = near;
            }
        }
        found.0.iter_mut().flat_map(|spot| &mut spot.uncovers).for_each(|n| *n = left[*n]);
        found
    }

    /// Whether the chain is known now to go through a wall, or to stand in one. The way from the detonator to the first is not looked at.
    pub fn broken(&self, chain: &[Spot]) -> bool {
        let Some(ground) = self.ground.as_ref().filter(|_| !chain.is_empty()) else { return false };
        let spots: Vec<Point> = chain.iter().map(|spot| spot.at).collect();
        let route: Vec<Point> = self.placed.last().copied().into_iter().chain(spots.iter().copied()).collect();
        ground.crossed(&route[..route.len() - 1], &route[1..]).contains(&true) || ground.on(&spots).contains(&false)
    }

    /// How far apart the game let explosives be placed: from the newest one to the closest of the others. 0 while some were not seen.
    pub fn longest(&self, latest: Point) -> f64 {
        if self.unseen > 0 {
            return 0.0;
        }
        let far = self.placed.iter().filter(|p| **p != latest).chain(&self.start).map(|p| apart(latest, *p)).fold(f64::INFINITY, f64::min);
        if far.is_finite() { far } else { 0.0 }
    }

    /// Whether the rest of the chain still holds after an explosive was placed there instead of at its first place.
    pub fn follows(&self, place: Point, chain: &[Spot], reach: f64, radius: f64) -> bool {
        let targets = self.targets();
        chain.first().is_some_and(|first| apart(place, first.at) <= ASIDE && first.uncovers.iter().all(|&n| apart(place, targets[n].at()) <= radius))
            && chain.get(1).is_none_or(|next| apart(place, next.at) <= reach * MARGIN)
    }
}
