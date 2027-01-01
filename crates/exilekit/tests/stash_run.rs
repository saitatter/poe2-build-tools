// SPDX-License-Identifier: AGPL-3.0-only
//! Jobs that price stash tabs or import the public ones, as the app, an agent and the command line start them.
mod common;

use common::{Fake, Hands, good, know, market};
use exilekit::{
    stash_jobs, stash_run,
    stash_run::{Job, Work, board_file, details_file, open_file},
    stash_tab, store,
    trade::{Market, Reply, World},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

fn ring(name: &str) -> String {
    format!("Item Class: Rings\nRarity: Rare\n{name} Loop\nRuby Ring\n--------\nItem Level: 80\n--------\n+30 to maximum Life")
}

fn write_tab(path: &Path, names: &[&str]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, names.iter().enumerate().map(|(n, name)| format!("===== x 0,{n} 1x1 =====\n{}\n", ring(name))).collect::<String>()).unwrap();
}

/// A site where every ring sells for 9 exalted. searched: is told how many searches there were.
fn shop(searched: impl Fn(usize) + Send + Sync + 'static) -> Arc<Fake> {
    let count = AtomicUsize::new(0);
    Fake::new(move |url, _| {
        if url.contains("/data/stats") {
            return good(json!({"result": [{"id": "explicit", "entries": [{"id": "explicit.life", "text": "+# to maximum Life"}]}]}));
        }
        if url.contains("/search/") {
            searched(count.fetch_add(1, Ordering::Relaxed) + 1);
            return good(json!({"id": "q", "total": 50, "result": ["0", "1", "2"]}));
        }
        let entry = |id: &str, ask: f64| json!({"id": id, "item": {"ilvl": 80, "rarity": "Rare", "explicitMods": ["+30 to maximum Life"]}, "listing": {"price": {"amount": ask, "currency": "exalted"}}});
        good(if url.contains("/fetch/") { json!({"result": [entry("0", 5.0), entry("1", 9.0), entry("2", 12.0)]}) } else { json!({}) })
    })
}

fn with_rates(market: Market) -> Market {
    know(&market, "ninja Test", json!({"divine": 300.0, "divine orb": 300.0, "chaos": 15.0}), 0.0);
    market
}

fn states(path: &Path) -> Vec<String> {
    store::load(path).unwrap()["items"].as_array().unwrap().iter().map(|item| item["state"].as_str().unwrap().to_owned()).collect()
}

fn all_new() -> Work {
    Work::Price { tabs: vec![], only_new: true }
}

fn run(job: Job, market: impl FnOnce() -> Market) -> Result<String, String> {
    job.run(|| Ok(market()), &|_| None, &|_, _, _| {})
}

#[test]
fn tabs_are_priced_together_and_only_what_is_new() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path();
    write_tab(&open_file(data), &["One"]);
    write_tab(&data.join("tabs/Rings.txt"), &["Two", "Three"]);
    let (site, clock) = (shop(|_| {}), Hands::new());
    stash_jobs::remember(data, json!({"reuse_history": false}).as_object().unwrap()).unwrap();

    let job = Job::start(data, all_new(), "a test", store::now()).unwrap();
    assert_eq!(job.steps, ["Tab 1", "Rings"]);
    assert!(Job::start(data, all_new(), "another", store::now()).err().unwrap().starts_with("a test already: pricing"));
    let words = Mutex::new(vec![]);
    let said = job.run(|| Ok(with_rates(market(data, site.clone(), clock.clone()))), &|_| None, &|_, _, said| words.lock().unwrap().push(said)).unwrap();
    assert_eq!(said, "Tab 1: 1 items priced; Rings: 2 items priced");
    assert!(!words.lock().unwrap().is_empty());
    assert_eq!((states(&details_file(data)), states(&data.join("tabs/Rings"))), (vec!["done".to_owned()], vec!["done".to_owned(); 2]));
    let board = stash_jobs::last_board(&board_file(data));
    assert!(board["running"] == false && board["failed"] == false && board["says"] == said.as_str(), "{board}");

    // each tab has its own value, which together are the wealth
    let (listed, _) = stash_jobs::wealth(&data.join("wealth"), &[]).unwrap();
    assert_eq!(listed.last().unwrap().1, 27.0);

    assert!(Job::start(data, all_new(), "a test", store::now()).err().unwrap().contains("every item has been priced"));
    write_tab(&data.join("tabs/Rings.txt"), &["Two", "Three", "Four"]);
    let before = site.count();
    let job = Job::start(data, all_new(), "a test", store::now()).unwrap();
    assert_eq!(job.steps, ["Rings"]);
    run(job, || with_rates(market(data, site.clone(), clock.clone()))).unwrap();
    assert!(site.count() > before && states(&data.join("tabs/Rings")) == ["done"; 3]);
}

#[test]
fn a_stop_ends_pricing_between_two_items_of_one_tab() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path();
    write_tab(&open_file(data), &["One", "Two", "Three"]);
    stash_jobs::remember(data, json!({"reuse_history": false}).as_object().unwrap()).unwrap();
    let job = Job::start(data, all_new(), "a test", store::now()).unwrap();
    let stop = job.stop.clone();
    // every ring is another search, because its level is another
    fs::write(open_file(data), (0..3).map(|n| format!("===== x 0,{n} 1x1 =====\n{}\n", ring("A").replace("+30", &format!("+{}", 30 + 20 * n)))).collect::<String>())
        .unwrap();
    let site = shop(move |count| stop.store(count == 2, Ordering::Release));
    let said = run(job, || with_rates(market(data, site, Hands::new()))).unwrap_err();
    assert_eq!(said, "stopped; what was done is kept");
    let states = states(&details_file(data));
    assert!(states.iter().any(|state| state == "done") && states.iter().any(|state| state == "waiting"), "{states:?}");
    assert!(!states.iter().any(|state| state == "failed" || state == "working"), "{states:?}");
}

#[test]
fn a_stop_from_another_program_ends_a_long_wait() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path();
    write_tab(&open_file(data), &["One"]);
    let job = Job::start(data, all_new(), "a test", store::now()).unwrap();
    let refused = Arc::new(AtomicBool::new(false));
    let told = refused.clone();
    let site = Fake::new(move |url, _| {
        if url.contains("/search/") {
            told.store(true, Ordering::Release);
            return Ok(Reply { status: 429, headers: vec![("Retry-After".into(), "700".into())], body: vec![] });
        }
        good(json!({"result": [{"id": "explicit", "entries": [{"id": "explicit.life", "text": "+# to maximum Life"}]}]}))
    });
    let started = Instant::now();
    std::thread::scope(|scope| {
        let runs = scope.spawn(|| run(job, || with_rates(Market::new(data, "Test", Path::new("no pob"), site, Arc::new(World)).unwrap())));
        while !refused.load(Ordering::Acquire) {
            assert!(started.elapsed() < Duration::from_secs(20), "it never searched");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(stash_jobs::ask_to_stop(&board_file(data), store::now()).unwrap());
        assert_eq!(runs.join().unwrap().unwrap_err(), "stopped; what was done is kept");
    });
    assert!(started.elapsed() < Duration::from_secs(30));
    assert_eq!(states(&details_file(data)), ["waiting"]);
}

#[test]
fn a_crash_is_told() {
    let home = tempfile::tempdir().unwrap();
    write_tab(&open_file(home.path()), &["One"]);
    let job = Job::start(home.path(), all_new(), "a test", store::now()).unwrap();
    assert!(job.run(|| panic!("on purpose"), &|_| None, &|_, _, _| {}).unwrap_err().contains("crashed"));
    assert_eq!(stash_jobs::last_board(&board_file(home.path()))["running"], false);
}

#[test]
fn only_a_complete_import_says_what_is_gone() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path();
    let listed = |name: &str, tab: &str, x: u32| -> Value {
        json!({"id": name, "listing": {"stash": {"name": tab, "x": x, "y": 0}, "price": {"type": "~price", "amount": 5, "currency": "exalted"}},
               "item": {"name": format!("{name} Loop"), "typeLine": "Ruby Ring", "baseType": "Ruby Ring", "rarity": "Rare", "ilvl": 80, "frameType": 2, "explicitMods": ["+30 to maximum Life"]}})
    };
    write_tab(&data.join("tabs/public 1.txt"), &["Gone"]);
    let clock = Hands::new();
    let import = |entries: Vec<Value>, keep_away: bool| {
        let ids: Vec<String> = (0..entries.len()).map(|n| n.to_string()).collect();
        let site =
            Fake::new(move |url, _| good(if url.contains("/search/") { json!({"id": "q", "total": ids.len(), "result": ids}) } else { json!({"result": entries}) }));
        let job = Job::start(data, Work::Import { account: "Me#1".into(), keep_away }, "a test", store::now()).unwrap();
        run(job, || with_rates(market(data, site, clock.clone()))).unwrap()
    };
    let base = open_file(data);
    assert_eq!(stash_jobs::last_import(&base), 0.0);

    let said = import(vec![listed("Here", "1", 0), Value::Null], false); // one could not be read
    assert!(said.contains("1 items in 1 public tabs") && !said.contains("no longer there"), "{said}");
    assert!(store::load(stash_tab::left_file(&base)).unwrap()["items"].as_array().is_none_or(Vec::is_empty));
    assert!(stash_jobs::last_import(&base) > 0.0);

    write_tab(&data.join("tabs/public 1.txt"), &["Gone"]);
    let said = import(vec![listed("Here", "1", 0), listed("There", "2", 0)], false);
    assert!(said.contains("2 items in 2 public tabs") && said.contains("Gone Loop"), "{said}");
    assert_eq!(stash_run::new_items(&base, &details_file(data), true).len(), 2);

    // the automatic import leaves a tab away that the user took away
    stash_jobs::remove_tab(&base, "public 2", None).unwrap();
    import(vec![listed("Here", "1", 0), listed("There", "2", 0)], true);
    assert!(!stash_jobs::tabs_map(&base).contains_key("public 2"));
    assert!(Job::start(data, Work::Import { account: String::new(), keep_away: true }, "a test", store::now()).is_err());
}
