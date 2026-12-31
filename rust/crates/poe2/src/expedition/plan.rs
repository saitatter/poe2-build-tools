// SPDX-License-Identifier: AGPL-3.0-only
//! The search for the chain of explosives that uncovers the most value.
use super::{BOOST, Chain, Ground, MARGIN, Point, REMNANT, Spot, Target, Values, apart};
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

/// What an important place adds: more than everything else together.
const MUST: f64 = 1000.0;
/// What a wire through a wall costs, in average icons: a wall can be a misreading, so it is not ruled out.
const CROSS: f64 = 2.0;
/// Travel spots per reach; fewer lose good chains.
const COARSE: f64 = 5.0;
/// Chains that are kept for every spot after each explosive. The Python version keeps 10; on 30 made up maps 40 gave a better plan on 10 and a
/// worse one on 1, in about 0.2 s.
const WIDTH: usize = 40;
/// One search depends on where its grid happens to lie, so it is repeated on shifted grids and then around the best chains.
const SHIFTS: [f64; 4] = [0.0, 0.25, 0.5, 0.75];
const TRIES: usize = 3;
const NONE: u32 = u32::MAX;

/// A set of targets. More than 256 are never on one map; those behind are not planned for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
struct Set([u64; 4]);

const MOST: usize = 256;

impl Set {
    fn of(ids: impl Iterator<Item = usize>) -> Self {
        let mut set = Set::default();
        ids.for_each(|n| set.0[n / 64] |= 1 << (n % 64));
        set
    }

    fn with(self, other: Set) -> Set {
        Set(std::array::from_fn(|n| self.0[n] | other.0[n]))
    }

    fn without(self, other: Set) -> Set {
        Set(std::array::from_fn(|n| self.0[n] & !other.0[n]))
    }

    fn both(self, other: Set) -> usize {
        (0..4).map(|n| (self.0[n] & other.0[n]).count_ones() as usize).sum()
    }

    fn is_empty(self) -> bool {
        self == Set::default()
    }

    fn ids(self) -> impl Iterator<Item = usize> {
        self.0.into_iter().enumerate().flat_map(|(n, mut left)| {
            std::iter::from_fn(move || {
                let bit = (left != 0).then(|| left.trailing_zeros() as usize)?;
                left &= left - 1;
                Some(n * 64 + bit)
            })
        })
    }
}

/// A chain while it is searched for: its value, what it uncovers, and its last explosive in the log of the search.
#[derive(Clone, Copy)]
struct Part {
    score: f64,
    taken: Set,
    last: u32,
}

#[derive(Clone, Copy)]
pub struct Plan<'a> {
    pub targets: &'a [Target],
    pub start: Point,
    /// How many explosives there are.
    pub count: usize,
    /// How far each may be from the one before.
    pub reach: f64,
    pub radius: f64,
    pub values: &'a Values,
    pub max_remnants: Option<usize>,
    /// Circles (x, y, radius) in which nothing is placed.
    pub avoid: &'a [(f64, f64, f64)],
    /// Indexes of targets that come before all others, as many as can be reached.
    pub must: &'a [usize],
    /// Indexes of targets that no blast may touch.
    pub forbid: &'a [usize],
    /// Nothing is placed outside of the open ground.
    pub ground: Option<&'a Ground>,
}

impl<'a> Plan<'a> {
    pub fn new(targets: &'a [Target], start: Point, count: usize, reach: f64, radius: f64, values: &'a Values) -> Self {
        Plan { targets, start, count, reach, radius, values, max_remnants: None, avoid: &[], must: &[], forbid: &[], ground: None }
    }

    /// The best chain of several searches, and its value. It is not a proof of the best chain.
    pub fn best(&self) -> (Chain, f64) {
        self.best_with(|_, _, _| true)
    }

    /// step: called with (searches done, all of them, the best so far) after every search; when it returns false the rest is dropped.
    pub fn best_with(&self, mut step: impl FnMut(usize, usize, &(Chain, f64)) -> bool) -> (Chain, f64) {
        let mut best = (vec![], 0.0);
        if self.targets.is_empty() || self.count < 1 {
            return best;
        }
        let (stop, mut done, mut found) = (AtomicBool::new(false), 0, vec![]);
        let mut jobs: Vec<(f64, Vec<Point>)> = SHIFTS.map(|shift| (shift, vec![])).into();
        for _ in 0..2 {
            let mut answers: Vec<Option<(Chain, f64)>> = vec![None; jobs.len()];
            let went_on = thread::scope(|scope| {
                let (tell, told) = mpsc::channel();
                for (n, (shift, around)) in jobs.iter().enumerate() {
                    let (tell, stop) = (tell.clone(), &stop);
                    scope.spawn(move || tell.send((n, self.search(*shift, around, stop))));
                }
                drop(tell);
                for (n, answer) in told {
                    done += 1;
                    if answer.1 > best.1 {
                        best = answer.clone();
                    }
                    answers[n] = Some(answer);
                    if !step(done, SHIFTS.len() + TRIES, &best) {
                        stop.store(true, Ordering::Relaxed);
                        return false;
                    }
                }
                true
            });
            if !went_on {
                return best;
            }
            found.extend(answers.into_iter().flatten());
            found.sort_by(|a, b| b.1.total_cmp(&a.1));
            jobs = found.iter().take(TRIES).filter(|f| !f.0.is_empty()).map(|f| (0.0, f.0.iter().map(|c| c.at).collect())).collect();
        }
        found.swap_remove(0)
    }

    /// The spots worth trying: a grid and the targets, or a finer grid near the places of a chain.
    fn spots(&self, targets: &[Target], shift: f64, around: &[Point]) -> Vec<Point> {
        let step = (self.radius / if around.is_empty() { 3.0 } else { 6.0 }).max(2.0);
        let (mut low, mut high) = (self.start, self.start);
        for (x, y) in targets.iter().map(Target::at) {
            low = (low.0.min(x), low.1.min(y));
            high = (high.0.max(x), high.1.max(y));
        }
        let line = |low: f64, high: f64| {
            let (low, high) = (low - self.radius / 2.0 - step * shift, high + self.radius / 2.0);
            (0..((high - low) / step).ceil() as usize).map(move |n| low + step * n as f64)
        };
        let grid = line(low.0, high.0).flat_map(|x| line(low.1, high.1).map(move |y| (x, y)));
        let good = |spot: &Point| self.avoid.iter().all(|&(x, y, r)| apart(*spot, (x, y)) > r) && self.ground.is_none_or(|ground| ground.is_open(*spot));
        let mut spots: Vec<Point> = grid.chain(targets.iter().map(Target::at)).filter(good).collect();
        if !around.is_empty() {
            spots.retain(|spot| around.iter().any(|&place| apart(*spot, place) <= self.radius * 0.8));
            spots.extend(around);
        }
        // the full blast, not the one with a margin
        spots.retain(|spot| self.forbid.iter().all(|&n| targets.get(n).is_none_or(|t| apart(*spot, t.at()) > self.radius / MARGIN + 3.0)));
        spots
    }

    /// One search on one grid; with around (places of a chain) on a finer grid near them only.
    ///
    /// Beam search: after each explosive the best few chains ending at every spot are kept, so a chain that first has to travel is not
    /// lost to one that grabs what is near.
    pub(super) fn search(&self, shift: f64, around: &[Point], stop: &AtomicBool) -> (Chain, f64) {
        let targets = &self.targets[..self.targets.len().min(MOST)];
        let value = |t: &Target| self.values.get(&t.kind).copied().unwrap_or(0.0);
        let plain: Vec<f64> = targets.iter().map(value).collect();
        let must: Vec<f64> = (0..targets.len()).map(|n| if self.must.contains(&n) { MUST } else { 0.0 }).collect();
        let remnants = Set::of((0..targets.len()).filter(|&n| targets[n].kind == REMNANT));
        let spots: Vec<(Point, Set)> = self
            .spots(targets, shift, around)
            .into_iter()
            .map(|spot| (spot, Set::of((0..targets.len()).filter(|&n| apart(spot, targets[n].at()) <= self.radius))))
            .collect();
        let spots = useful(&spots, self.reach / COARSE / if around.is_empty() { 1.0 } else { 2.0 });
        let walls = Walls::new(self.ground, &spots, self.start, self.reach, &plain);
        // for every spot those it can be reached from, and what the wire between them costs
        let near: Vec<Vec<(u32, f64)>> = spots
            .iter()
            .map(|&(to, _)| (0..spots.len()).filter(|&n| apart(spots[n].0, to) <= self.reach).map(|n| (n as u32, walls.cost(spots[n].0, to))).collect())
            .collect();
        let from_start: Vec<Option<f64>> =
            spots.iter().map(|&(to, _)| (apart(self.start, to) <= self.reach).then(|| if walls.around_start { 0.0 } else { walls.cost(self.start, to) })).collect();

        let mut log: Vec<(u32, u32)> = vec![]; // (spot, what was placed before it)
        let mut best = (0.0, NONE);
        let mut ends: Vec<Vec<Part>> = vec![];
        for round in 0..self.count {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let mut next = Vec::with_capacity(spots.len());
            for (s, &(_, covers)) in spots.iter().enumerate() {
                let mut parts: Vec<Part> = vec![];
                let mut add = |before: &Part, cost: f64| {
                    let taken = before.taken.with(covers);
                    let boosts = taken.both(remnants);
                    if self.max_remnants.is_some_and(|most| boosts > most) {
                        return;
                    }
                    let (mut worth, mut needed) = (0.0, 0.0);
                    for n in covers.without(before.taken).ids() {
                        worth += plain[n];
                        needed += must[n];
                    }
                    parts.push(Part { score: before.score + worth * (1.0 + BOOST * boosts as f64) + needed - cost, taken, last: before.last });
                };
                if round == 0 {
                    if let Some(cost) = from_start[s] {
                        add(&Part { score: 0.0, taken: Set::default(), last: NONE }, cost);
                    }
                } else {
                    for &(other, cost) in &near[s] {
                        ends[other as usize].iter().for_each(|before| add(before, cost));
                    }
                }
                let mut kept = few(parts);
                for part in &mut kept {
                    log.push((s as u32, part.last));
                    part.last = log.len() as u32 - 1;
                    if part.score > best.0 + 1e-9 {
                        best = (part.score, part.last);
                    }
                }
                next.push(kept);
            }
            if next.iter().all(Vec::is_empty) {
                break;
            }
            ends = next;
        }
        let (mut route, mut at) = (vec![], best.1);
        while at != NONE {
            let (spot, before) = log[at as usize];
            route.push(spots[spot as usize]);
            at = before;
        }
        let mut done = Set::default();
        let chain = route
            .into_iter()
            .rev()
            .map(|(at, covers)| {
                let uncovers = covers.without(done).ids().collect();
                done = done.with(covers);
                Spot { at, uncovers }
            })
            .collect();
        (chain, best.0)
    }
}

/// What wires through walls cost.
struct Walls<'a> {
    ground: Option<&'a Ground>,
    price: f64,
    far: f64,
    /// Every way from the start is closed: a misreading around the detonator.
    around_start: bool,
}

impl<'a> Walls<'a> {
    fn new(ground: Option<&'a Ground>, spots: &[(Point, Set)], start: Point, reach: f64, values: &[f64]) -> Self {
        let good: Vec<f64> = values.iter().copied().filter(|&v| v > 0.0).collect();
        let ground = ground.filter(|_| !good.is_empty());
        let mut walls = Walls { ground, price: CROSS * good.iter().sum::<f64>() / good.len().max(1) as f64, far: reach, around_start: false };
        walls.around_start = ground.is_some() && spots.iter().filter(|s| apart(start, s.0) <= reach).all(|s| walls.cost(start, s.0) > 0.0);
        walls
    }

    fn cost(&self, a: Point, b: Point) -> f64 {
        if self.ground.is_some_and(|ground| ground.crosses(a, b, self.far)) { self.price } else { 0.0 }
    }
}

/// The best few; of chains that end here with the same targets only the best stays.
fn few(mut parts: Vec<Part>) -> Vec<Part> {
    let better = |a: &Part, b: &Part| b.score.total_cmp(&a.score);
    if parts.len() > WIDTH * 3 {
        parts.select_nth_unstable_by(WIDTH * 3 - 1, better);
        parts.truncate(WIDTH * 3);
    }
    parts.sort_by(better);
    let mut kept: Vec<Part> = Vec::with_capacity(WIDTH);
    for part in parts {
        if kept.len() < WIDTH && kept.iter().all(|k| k.taken != part.taken) {
            kept.push(part);
        }
    }
    kept
}

/// The outermost of the spots that uncover the same, and a coarse grid to travel over.
fn useful(spots: &[(Point, Set)], coarse: f64) -> Vec<(Point, Set)> {
    let mut groups: BTreeMap<(Set, i64, i64), Vec<usize>> = BTreeMap::new();
    for (n, &((x, y), covers)) in spots.iter().enumerate() {
        let cell = |v: f64| if covers.is_empty() { (v / coarse).floor() as i64 } else { 0 };
        groups.entry((covers, cell(x), cell(y))).or_default().push(n);
    }
    let sides: [fn(Point) -> f64; 8] = [|p| p.0, |p| -p.0, |p| p.1, |p| -p.1, |p| p.0 + p.1, |p| -p.0 - p.1, |p| p.0 - p.1, |p| p.1 - p.0];
    let mut keep = vec![];
    for ((covers, ..), ids) in &groups {
        if covers.is_empty() {
            keep.push(ids[ids.len() / 2]);
        } else {
            keep.extend(sides.iter().filter_map(|side| ids.iter().copied().min_by(|&a, &b| side(spots[a].0).total_cmp(&side(spots[b].0)))));
        }
    }
    keep.sort_unstable();
    keep.dedup();
    keep.into_iter().map(|n| spots[n]).collect()
}
