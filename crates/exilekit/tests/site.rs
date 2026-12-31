// SPDX-License-Identifier: AGPL-3.0-only
//! The part of the test suite about how many requests may be sent, and what answers mean.
mod common;
use common::{Fake, Hands, good, know, market, refusing, reply};
use exilekit::{
    store,
    trade::{Error, Limits, Reply, Site, Web, World},
};
use serde_json::json;
use std::{path::Path, process::Command, sync::Arc};

fn site(folder: &Path, clock: &Arc<Hands>) -> Site {
    Site::new(folder, refusing(), clock.clone()).unwrap()
}

fn headers(state: &str) -> Vec<(String, String)> {
    [("X-Rate-Limit-Ip", "5:10:60,30:300:1800"), ("X-Rate-Limit-Ip-State", state)].map(|(a, b)| (a.into(), b.into())).into()
}

fn limited<T>(result: Result<T, Error>) -> bool {
    matches!(result, Err(Error::Limited { .. }))
}

fn every(now: f64, first: f64, count: usize) -> Vec<f64> {
    (0..count).map(|n| now + first + n as f64).collect()
}

#[test]
fn requests_keep_their_distance() {
    let (home, clock) = (tempfile::tempdir().unwrap(), Hands::new());
    let (mut first, mut second) = (site(home.path(), &clock), site(home.path(), &clock));
    let now = clock_now(&clock);
    assert_eq!(first.wait("search"), 0.0);
    first.pace("search").unwrap();
    second.reload().unwrap();
    second.state.rules.insert("search".into(), vec![(5, 10)]); // what the site announces
    let near = |found: f64, wanted: f64| assert!((found - wanted).abs() < 1e-3, "{found} for {wanted}");
    near(second.wait("search"), 2.0); // the first few follow each other quickly, also from another program
    second.state.history.insert("data".into(), every(now, -200.0, 7));
    near(second.wait("search"), 12.0);
    second.state.history.insert("data".into(), vec![]);
    second.state.blocked = now - 60.0;
    near(second.wait("search"), 12.0); // so it does soon after a refusal
    second.state.blocked = 0.0;
    near(second.wait("fetch"), 0.0); // downloads have their own shorter gap
    // a request that would come too late is not waited for
    first.state.history.insert("data".into(), every(now, -100.0, 7));
    first.save().unwrap();
    first.until = Some(now + 5.0);
    let before = first.state.history["search"].len();
    assert!(limited(first.pace("search")) && first.state.history["search"].len() == before);
}

fn clock_now(clock: &Arc<Hands>) -> f64 {
    exilekit::trade::Clock::now(&**clock)
}

#[test]
fn what_the_site_says_about_its_limits() {
    let (home, clock) = (tempfile::tempdir().unwrap(), Hands::new());
    let (mut first, mut second) = (site(home.path(), &clock), site(home.path(), &clock));
    first.pace("search").unwrap();
    first.note(&headers("1:10:0,29:300:0"), Some("search")).unwrap();
    assert!(site(home.path(), &clock).wait("search") > 200.0); // a nearly full limit used by the browser is waited out
    assert!(limited(first.note(&headers("1:10:0,31:300:600"), Some("search")))); // a penalty in the reply stops us
    assert!(limited(site(home.path(), &clock).pace("fetch"))); // every program sees the refusal
    clock.turn(1.0);
    assert!(limited(second.block::<()>(5.0, "search")));
    assert!(site(home.path(), &clock).state.blocked > clock_now(&clock) + 500.0); // a short refusal does not shorten a long one
    assert_eq!(store::entries(home.path().join("rate_log"), "").unwrap().len(), 2);
}

#[test]
fn all_kinds_together() {
    let (home, clock) = (tempfile::tempdir().unwrap(), Hands::new());
    let (mut calm, now) = (site(home.path(), &clock), clock_now(&clock));
    let kinds = [("search", every(now, -200.0, 7)), ("fetch", every(now, -100.0, 7))];
    calm.state.history = kinds.map(|(kind, times)| (kind.to_owned(), times)).into();
    assert_eq!(calm.wait("data"), 0.0); // 14 requests of all kinds in 5 minutes are fine
    calm.state.history.insert("exchange".into(), vec![now - 50.0]);
    assert!((95.0..101.0).contains(&calm.wait("data"))); // the 15th fills the shared limit
    calm.state.history = [("search".to_owned(), every(now, -200.0, 8))].into();
    assert_eq!(calm.wait("data"), 0.0);
    calm.state.blocked = now - 60.0;
    assert!((90.0..101.0).contains(&calm.wait("data"))); // but not soon after a refusal
}

#[test]
fn requests_in_the_same_tick_are_all_counted() {
    let (home, clock) = (tempfile::tempdir().unwrap(), Hands::new());
    let mut tick = site(home.path(), &clock);
    tick.limits = Limits { search: 0.0, quick_search: 0.0, total: 1000, ..Limits::default() };
    tick.state.rules.insert("search".into(), vec![(1000, 10)]);
    (0..3).for_each(|_| tick.pace("search").unwrap());
    tick.reload().unwrap();
    assert_eq!(tick.state.history["search"].len(), 3);
}

#[test]
fn an_account_has_limits_of_its_own() {
    let (home, clock) = (tempfile::tempdir().unwrap(), Hands::new());
    let both = |status| {
        let pairs = [
            ("X-Rate-Limit-Rules", "Account,Ip"),
            ("X-Rate-Limit-Account", "3:5:60"),
            ("x-rate-limit-account-state", "2:5:0"),
            ("X-Rate-Limit-Ip", "5:10:60"),
            ("X-Rate-Limit-Ip-State", "1:10:0"),
            ("Retry-After", "700"),
        ];
        Reply { status, headers: pairs.map(|(a, b)| (a.into(), b.into())).into(), body: br#"{"ok": 1}"#.into() }
    };
    let mut logged = site(home.path(), &clock);
    logged.login = Some(Fake::new(move |url, _| Ok(both(if url.ends_with("fetch") { 429 } else { 200 }))));
    assert_eq!(logged.get("https://x/search", Some(&json!({"a": 1})), Some("search")).unwrap(), json!({"ok": 1}));
    assert_eq!(logged.state.rules["search"], [(3, 5), (5, 10)]);
    assert_eq!(logged.state.others["search"]["5"].1, 1.0);
    assert!(limited(logged.get("https://x/fetch", None, Some("fetch"))) && logged.state.blocked > clock_now(&clock) + 600.0);
}

#[test]
fn answers_that_are_none() {
    let said = |answer: fn() -> Result<Reply, String>| {
        let home = tempfile::tempdir().unwrap();
        Site::new(home.path(), Fake::new(move |_, _| answer()), Hands::new()).unwrap().get("https://example.com/x", None, None)
    };
    assert!(said(|| Ok(reply(200, b"<html>back soon</html>"))).unwrap_err().to_string().contains("maintenance"));
    assert!(said(|| Err("it broke off".into())).unwrap_err().to_string().contains("cannot reach example.com"));
    assert!(said(|| Ok(reply(400, b"no"))).unwrap_err().to_string().contains("HTTP 400 from https://example.com/x: no"));
    assert_eq!(said(|| good(json!({"a": 1}))).unwrap(), json!({"a": 1}));
}

#[test]
fn slow_data_is_downloaded_once() {
    let (home, clock) = (tempfile::tempdir().unwrap(), Hands::new());
    let mut loads = 0;
    for _ in 0..2 {
        let mut one = market(home.path(), refusing(), clock.clone());
        one.cached("x", 1.0, 0.0, |_| {
            loads += 1;
            Ok(json!({"a": 1}))
        })
        .unwrap();
    }
    assert_eq!(loads, 1);
    // an old value is better than none, for a while
    let mut late = market(home.path(), refusing(), clock.clone());
    know(&late, "x", json!(1), 5.0);
    let fails = |_: &mut _| Err(Error::Site("down".into()));
    assert_eq!(late.cached("x", 1.0, 72.0, fails).unwrap(), json!(1));
    assert!(late.site.aged.as_ref().unwrap().contains("5 h old"));
    know(&late, "x", json!(1), 100.0);
    assert!(late.cached("x", 1.0, 72.0, fails).is_err());
}

/// Not a test of its own: what the three programs of the next one run.
#[test]
fn helper_that_books() {
    let Ok(folder) = std::env::var("SITE_BUSY") else { return };
    let mut worker = Site::new(Path::new(&folder), Arc::new(Web::new()), Arc::new(World)).unwrap();
    worker.limits = Limits { search: 0.0, quick_search: 0.0, total: 100000, ..Limits::default() };
    worker.state.rules.insert("search".into(), vec![(100000, 60)]);
    (0..100).for_each(|_| worker.pace("search").unwrap());
}

#[test]
fn three_programs_at_once_lose_nothing() {
    let home = tempfile::tempdir().unwrap();
    let start = |_| Command::new(std::env::current_exe().unwrap()).args(["helper_that_books", "--exact"]).env("SITE_BUSY", home.path()).spawn().unwrap();
    for mut one in [1, 2, 3].map(start) {
        assert!(one.wait().unwrap().success());
    }
    assert_eq!(store::load(home.path().join("rate_state")).unwrap()["history"]["search"].as_array().unwrap().len(), 300);
}
