// SPDX-License-Identifier: AGPL-3.0-only
//! The plan and the marks of tests/test_expedition.py. What reads pictures (walls, icons, the counter) is not ported yet.
use poe2::expedition::{self as e, Chain, Ground, Marks, Plan, Point, Target};
use serde_json::Value;
use std::collections::{BTreeSet, HashSet};

const START: Point = (0.0, 0.0);

fn data() -> Value {
    serde_json::from_str(include_str!("data/expedition.json")).unwrap()
}

fn targets(list: &Value) -> Vec<Target> {
    list.as_array().unwrap().iter().map(|t| Target::new(t[0].as_str().unwrap(), t[1].as_f64().unwrap(), t[2].as_f64().unwrap())).collect()
}

fn values() -> e::Values {
    e::parse_values("currency=5").unwrap()
}

/// The usual plan of these tests: 8 explosives, reach 100, radius 35.
fn asked<'a>(targets: &'a [Target], values: &'a e::Values) -> Plan<'a> {
    Plan::new(targets, START, 8, 100.0, 35.0, values)
}

fn uncovered(chain: &Chain) -> BTreeSet<usize> {
    chain.iter().flat_map(|c| c.uncovers.clone()).collect()
}

fn worth(chain: &[(Point, Vec<usize>)], targets: &[Target], values: &e::Values) -> f64 {
    let (mut total, mut remnants) = (0.0, 0);
    for (_, new) in chain {
        remnants += new.iter().filter(|&&i| targets[i].kind == "remnant").count();
        total += new.iter().map(|&i| values[&targets[i].kind]).sum::<f64>() * (1.0 + e::BOOST * remnants as f64);
    }
    total
}

#[test]
fn values_can_be_changed() {
    assert_eq!((values()["currency"], values()["unique"]), (5.0, 2.0));
    assert!(e::parse_values("gold=1").unwrap_err().contains("gold") && e::parse_values("explosive=1").is_err() && e::parse_values("maps=x").is_err());
}

#[test]
fn the_plan() {
    let (targets, values) = (targets(&data()["plan"]), values());
    let (chain, score) = asked(&targets, &values).best();
    assert!(!chain.is_empty() && chain.len() <= 8);
    let places: Vec<Point> = [START].into_iter().chain(chain.iter().map(|c| c.at)).collect();
    assert!(places.windows(2).all(|p| e::apart(p[0], p[1]) <= 100.0));
    assert!(chain.iter().all(|c| c.uncovers.iter().all(|&i| e::apart(c.at, targets[i].at()) <= 35.0)));
    let ids: Vec<usize> = chain.iter().flat_map(|c| c.uncovers.clone()).collect();
    assert_eq!(ids.len(), ids.iter().collect::<HashSet<_>>().len()); // nothing is counted twice
    assert!((worth(&chain.iter().map(|c| (c.at, c.uncovers.clone())).collect::<Vec<_>>(), &targets, &values) - score).abs() < 1e-6);
    let limited = Plan { max_remnants: Some(1), ..asked(&targets, &values) }.best().0;
    assert!(uncovered(&limited).iter().filter(|&&i| targets[i].kind == "remnant").count() <= 1);
    let first = chain[0].at;
    let kept = Plan { avoid: &[(first.0, first.1, 30.0)], ..asked(&targets, &values) }.best().0;
    assert!(!kept.is_empty() && kept.iter().all(|c| e::apart(c.at, first) > 30.0));
    let far = [Target::new("currency", 30.0, 0.0), Target::new("golden chest", -290.0, 0.0)];
    assert!(uncovered(&Plan { count: 3, ..asked(&far, &values) }.best().0).contains(&1)); // it travels past a near chest for a better one
    assert_eq!(asked(&[], &values).best(), (vec![], 0.0));
}

#[test]
fn at_least_as_good_as_the_python_version() {
    let (data, usual) = (data(), e::parse_values("").unwrap());
    let targets = targets(&data["plan"]);
    let good = |found: f64, name: &str| assert!(found > data["scores"][name].as_f64().unwrap() - 1e-3, "{name}: {found}");
    good(asked(&targets, &usual).best().1, "plain");
    good(Plan { max_remnants: Some(1), ..asked(&targets, &usual) }.best().1, "one remnant");
}

#[test]
fn important_and_forbidden_places() {
    let (targets, values) = (targets(&data()["plan"]), values());
    let chain = asked(&targets, &values).best().0;
    let left_out =
        (0..25).filter(|i| !uncovered(&chain).contains(i)).min_by(|&a, &b| e::apart(START, targets[a].at()).total_cmp(&e::apart(START, targets[b].at()))).unwrap();
    assert!(uncovered(&Plan { must: &[left_out], ..asked(&targets, &values) }.best().0).contains(&left_out));
    let first = *chain.iter().find_map(|c| c.uncovers.first()).unwrap();
    let off = Plan { forbid: &[first], ..asked(&targets, &values) }.best().0;
    assert!(off.iter().all(|c| e::apart(c.at, targets[first].at()) > 35.0 / e::MARGIN));
}

#[test]
fn at_least_as_good_as_every_order_of_the_targets() {
    fn orders(left: &[usize], n: usize) -> Vec<Vec<usize>> {
        if n == 0 {
            return vec![vec![]];
        }
        left.iter()
            .flat_map(|&i| orders(&left.iter().copied().filter(|&o| o != i).collect::<Vec<_>>(), n - 1).into_iter().map(move |rest| [vec![i], rest].concat()))
            .collect()
    }
    let values = values();
    for few in data()["few"].as_array().unwrap() {
        let few = targets(few);
        let mut exact: f64 = 0.0;
        for order in (1..4).flat_map(|n| orders(&[0, 1, 2, 3, 4], n)) {
            let route: Vec<Point> = [START].into_iter().chain(order.iter().map(|&i| few[i].at())).collect();
            if route.windows(2).any(|p| e::apart(p[0], p[1]) > 100.0) {
                continue;
            }
            let mut done = HashSet::new();
            let chain: Vec<_> = route[1..].iter().map(|&spot| (spot, (0..5).filter(|&i| e::apart(spot, few[i].at()) <= 35.0 && done.insert(i)).collect())).collect();
            exact = exact.max(worth(&chain, &few, &values));
        }
        assert!(Plan { count: 3, ..asked(&few, &values) }.best().1 >= exact - 1e-6);
    }
}

#[test]
fn the_search_tells_how_far_it_is_and_can_be_stopped() {
    let (targets, values) = (targets(&data()["plan"]), values());
    let mut told = vec![];
    let whole = asked(&targets, &values).best_with(|done, total, best| {
        told.push((done, total, best.1));
        true
    });
    assert_eq!(told.len(), 7);
    assert!(told.iter().enumerate().all(|(n, t)| (t.0, t.1) == (n + 1, 7)) && told[6].2 == whole.1);
    let mut asked_for = 0;
    let early = asked(&targets, &values).best_with(|_, _, _| {
        asked_for += 1;
        false
    });
    assert!(asked_for == 1 && !early.0.is_empty());
}

/// Open ground of 200 x 200 pixels around the start, with a wall from top to bottom around x = 124, but for a gap at the
/// lower end. It is as wide as the walls that are read from a picture: those have room beside them.
fn walled() -> Ground {
    Ground::from_fn(50, 50, |x, y| !(29..=32).contains(&x) || y > 44)
}

#[test]
fn walls() {
    let ground = walled();
    assert_eq!(ground.on(&[(100.0, 100.0), (122.0, 100.0), (-5.0, 10.0), (99999.0, 10.0)]), [true, false, false, false]);
    assert_eq!(ground.crossed(&[(100.0, 100.0), (20.0, 20.0)], &[(160.0, 100.0), (20.0, 120.0)]), [true, false]);
    assert!(ground.crossed(&[], &[]).is_empty());
    let (targets, values) = ([Target::new("golden chest", 170.0, 60.0), Target::new("maps", 100.0, 190.0)], values());
    let plan = Plan { ground: Some(&ground), ..Plan::new(&targets, (100.0, 60.0), 10, 60.0, 20.0, &values) };
    let chain = plan.best().0;
    assert!(uncovered(&chain).contains(&0)); // around through the gap
    let route: Vec<Point> = [(100.0, 60.0)].into_iter().chain(chain.iter().map(|c| c.at)).collect();
    assert!(ground.on(&route).iter().all(|&open| open) && !ground.crossed(&route[..route.len() - 1], &route[1..]).contains(&true));
}

#[test]
fn marks_made_by_hand() {
    let mut marks = Marks::new([("remnant", 10.0, 10.0), ("currency", 100.0, 10.0), ("unique", 110.0, 20.0)].map(|t| Target::new(t.0, t.1, t.2)).to_vec(), Some(START));
    marks.important(12.0, 11.0, 0.0);
    assert!(marks.must == [(10.0, 10.0)] && marks.added.is_empty()); // a click near an icon means the icon
    marks.keep_off(10.0, 10.0, 0.0);
    assert!(marks.must.is_empty() && marks.forbid == [(10.0, 10.0)]);
    marks.important(105.0, 15.0, 30.0);
    assert_eq!((marks.must.clone(), marks.indexes(&marks.must)), (vec![(100.0, 10.0), (110.0, 20.0)], vec![1, 2]));
    marks.important(200.0, 200.0, 0.0);
    assert!(*marks.targets().last().unwrap() == Target::new("marked place", 200.0, 200.0) && marks.must.contains(&(200.0, 200.0)));
    let mut again = Marks::new(marks.found.clone(), None);
    again.restore(&marks.state());
    assert_eq!(again.state(), marks.state());
    marks.undo();
    assert!(marks.must.len() == 2 && marks.added.is_empty());
    marks.keep_off(50.0, 50.0, 20.0);
    marks.keep_off(52.0, 50.0, 0.0);
    assert!(marks.avoid.is_empty()); // a click in a red circle removes it
}

#[test]
fn explosives_that_lie_already() {
    let values = values();
    let mut marks = Marks::new(targets(&data()["plan"]), Some(START));
    let whole = marks.plan(8, 100.0, 35.0, &values, None, &[]).0;
    marks.placed = vec![whole[0].at];
    let rest = marks.plan(8, 100.0, 35.0, &values, None, &whole[1..]).0;
    assert!(rest.len() <= 7 && e::apart(marks.placed[0], rest[0].at) <= 100.0);
    let covered = marks.covered(35.0);
    assert!(covered.is_disjoint(&uncovered(&rest)) && whole[0].uncovers.iter().all(|i| covered.contains(i)));
    let aside = (whole[0].at.0 + 5.0, whole[0].at.1);
    assert!(marks.follows(aside, &whole, 200.0, 60.0) && !marks.follows((aside.0 + 40.0, aside.1), &whole, 200.0, 60.0));
    let mut missed = whole.clone();
    missed[0].uncovers = vec![(0..25).find(|i| !marks.covered(120.0).contains(i)).unwrap()];
    assert!(!marks.follows(aside, &missed, 200.0, 60.0));
    // how many there are, by the number in the game
    marks.left = Some((14, true));
    assert!(marks.tally(18) == 18 && marks.unseen == 3 && marks.plan(18, 100.0, 35.0, &values, None, &[]).0.len() <= 14);
    assert!(marks.tally(10) == 15 && marks.unseen == 0);
    marks.left = Some((15, false));
    assert!(marks.tally(18) == 15 && marks.unseen == 0);
    marks.left = None;
    marks.placed.clear();
    marks.lie(&[(60.0, 0.0)], &[(60.0, 0.0)]);
    marks.lie(&[(60.0, 0.0), (90.0, 0.0)], &[(90.0, 0.0)]);
    marks.lie(&[(60.0, 0.0), (90.0, 0.0), (30.0, 0.0)], &[]);
    assert!(marks.placed == [(30.0, 0.0), (60.0, 0.0), (90.0, 0.0)] && marks.last == Some((90.0, 0.0))); // one that was only walked past is not the last
    marks.placed = whole.iter().map(|c| c.at).collect();
    assert!(marks.plan(whole.len(), 100.0, 35.0, &values, None, &[]).0.is_empty());
    assert_eq!(e::in_order(START, &[(90.0, 0.0), (30.0, 0.0), (60.0, 0.0)]), [(30.0, 0.0), (60.0, 0.0), (90.0, 0.0)]);
}
