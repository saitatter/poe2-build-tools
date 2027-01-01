// SPDX-License-Identifier: AGPL-3.0-only
//! The part of the test suite about reading everything an account lists. Making tabs of it is not ported yet.
mod common;
use common::{Fake, Hands, good, market};
use exilekit::{
    public_tabs::{bases, listings},
    trade::Reply,
};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc};

#[test]
fn one_search_and_one_page_for_a_single_listing() {
    let home = tempfile::tempdir().unwrap();
    let site = Fake::new(|url, _| good(if url.contains("/search/") { json!({"total": 1, "result": ["a"], "id": "q"}) } else { json!({"result": [{"id": "a"}]}) }));
    let mut one = market(home.path(), site.clone(), Hands::new());
    assert_eq!(listings(&mut one, "Me#1", &mut HashMap::new(), &mut |_| {}, &mut |_, _| {}).unwrap(), (vec![json!({"id": "a"})], 1));
    assert_eq!(site.count(), 2);
    // items without a price are asked for too
    assert_eq!(site.query()["filters"]["trade_filters"]["filters"]["sale_type"], json!({"option": "any"}));
}

/// 120 listings, two of each of the levels 1 to 60; a search names 50 at most.
fn big() -> Arc<Fake> {
    let answer = |url: &str, body: Option<&Value>| -> Result<Reply, String> {
        if let Some(ids) = url.split("/fetch/").nth(1) {
            return good(json!({"result": ids.split('?').next().unwrap().split(',').map(|id| json!({"id": id})).collect::<Vec<_>>()}));
        }
        let levels = &body.unwrap()["query"]["filters"]["type_filters"]["filters"]["ilvl"];
        let inside: Vec<String> =
            (0..120u64).filter(|n| (levels["min"].as_u64().unwrap_or(0)..=levels["max"].as_u64().unwrap_or(100)).contains(&(n / 2 + 1))).map(|n| n.to_string()).collect();
        good(json!({"total": inside.len(), "result": inside[..inside.len().min(50)], "id": "q"}))
    };
    Fake::new(answer)
}

fn numbers(entries: &[Value]) -> Vec<u32> {
    entries.iter().map(|e| e["id"].as_str().unwrap().parse().unwrap()).collect()
}

#[test]
fn more_listings_than_one_search_names_are_all_read() {
    let home = tempfile::tempdir().unwrap();
    let mut one = market(home.path(), big(), Hands::new());
    let (found, total) = listings(&mut one, "Me#1", &mut HashMap::new(), &mut |_| {}, &mut |_, _| {}).unwrap();
    let mut ids = numbers(&found);
    ids.sort();
    assert_eq!((total, ids), (120, (0..120).collect()));
}

#[test]
fn listings_not_read_before_come_first() {
    let home = tempfile::tempdir().unwrap();
    let mut one = market(home.path(), big(), Hands::new());
    let mut seen: HashMap<String, (f64, Value)> = (0..100).map(|n| (n.to_string(), (1000.0 + f64::from(n), Value::Null))).collect();
    let mut answers = vec![];
    listings(&mut one, "Me#1", &mut seen, &mut |_| {}, &mut |_, page| answers.push(numbers(page))).unwrap();
    let mut first = [&answers[0][..], &answers[1]].concat();
    first.sort();
    assert_eq!((first, answers[2][0], answers.len(), seen.len()), ((100..120).collect(), 0, 12, 120)); // then the oldest
}

#[test]
fn a_refusal_is_waited_out() {
    let home = tempfile::tempdir().unwrap();
    let refused = std::sync::atomic::AtomicBool::new(false);
    let site = Fake::new(move |url, _| {
        if !refused.swap(true, std::sync::atomic::Ordering::Relaxed) {
            return Ok(Reply { status: 429, headers: vec![("Retry-After".into(), "700".into())], body: vec![] });
        }
        good(if url.contains("/search/") { json!({"total": 1, "result": ["a"], "id": "q"}) } else { json!({"result": [null]}) })
    });
    let (clock, mut waits) = (Hands::new(), vec![]);
    let start = exilekit::trade::Clock::now(&*clock);
    let mut one = market(home.path(), site, clock.clone());
    let (found, _) = listings(
        &mut one,
        "Me#1",
        &mut HashMap::new(),
        &mut |step| {
            if let exilekit::public_tabs::Step::Limit { wait } = step {
                waits.push(wait)
            }
        },
        &mut |_, _| {},
    )
    .unwrap();
    assert!(found.is_empty() && waits == [700.0] && exilekit::trade::Clock::now(&*clock) > start + 700.0); // and one that is gone by now is left out
}

#[test]
fn the_class_of_a_base_comes_from_path_of_building() {
    let pob = tempfile::tempdir().unwrap();
    let folder = pob.path().join("Data").join("Bases");
    std::fs::create_dir_all(&folder).unwrap();
    let text = "itemBases[\"Grim Gloves\"] = {\n\ttype = \"Gloves\",\n}\nitemBases[\"Metadata/1\"] = {\n\tname = \"Big Flask\",\n\ttype = \"Flask\",\n\tsubType = \"Life\",\n}\nitemBases[\"Plank\"] = {\n\ttype = \"Shield\",\n}\n";
    std::fs::write(folder.join("a.lua"), text).unwrap();
    let found = bases(pob.path());
    assert_eq!(["Grim Gloves", "Big Flask", "Plank"].map(|name| found[name].as_str()), ["Gloves", "Life Flasks", "Shields"]);
}
