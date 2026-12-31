// SPDX-License-Identifier: AGPL-3.0-only
//! The parts of tests/test_tools.py, tests/test_stash_scan.py and tests/test_store.py about the ledger of what was listed and sold.
mod common;
use common::Hands;
use poe2::{
    items::{Item, parse},
    store,
    trade::sales::{Ledger, Rates, Row, USUAL, identity, in_exalted, keep_items, value},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path, sync::Arc};

fn rates() -> BTreeMap<String, f64> {
    [("divine".to_owned(), 300.0), ("chaos".to_owned(), 16.0)].into()
}

fn book(home: &Path, clock: &Arc<Hands>) -> Ledger {
    Ledger::new(home, "Test", Path::new("no pob"), clock.clone()).unwrap()
}

fn text(name: &str, note: &str) -> String {
    format!(
        "Item Class: Rings\nRarity: Rare\n{name}\nRuby Ring\n--------\nItem Level: 80\n--------\n+30 to maximum Life{}",
        if note.is_empty() { String::new() } else { format!("\n--------\nNote: {note}") }
    )
}

fn listed(name: &str, note: &str) -> Item {
    parse(&text(name, note))
}

#[test]
fn price_notes_are_read() {
    let mut rates = rates();
    let mut read = |text: &str| in_exalted(&mut rates, text).unwrap();
    assert_eq!((read("~price 2 chaos"), read("~b/o 1/2 divine"), read("1.5 div"), read("3 ex")), (Some(32.0), Some(150.0), Some(450.0), Some(3.0)));
    assert_eq!((read("nice bow"), read("5 strange orbs"), read("1/0 chaos"), read("")), (None, None, None, None));
}

#[test]
fn what_was_really_earned() {
    let (home, clock, mut rates) = (tempfile::tempdir().unwrap(), Hands::new(), rates());
    let mut ledger = book(home.path(), &clock);
    let item = listed("Horror Mark", "~price 2 chaos");
    assert_eq!(ledger.record(&mut rates, &[(item, Some(40.0)), (listed("Shoes", ""), None)]).unwrap(), 1); // one without a price note is not listed
    assert_eq!(ledger.record(&mut rates, &[(listed("Horror Mark", "~price 30 exalted"), None)]).unwrap(), 1);
    assert_eq!(ledger.open().map(|r| (r.asked, r.guess)).collect::<Vec<_>>(), [(Some(30.0), Some(40.0))]);
    assert!(ledger.report().contains("Horror Mark, Ruby Ring: ~30 ex, similar ones ~40 ex, listed for 0 days"));
    assert_eq!((ledger.close(&mut rates, "horror", "sold", Some("20 ex")).unwrap().got, ledger.share().0), (Some(20.0), USUAL)); // a few sales do not replace the usual share
    let first = ledger.rows[0].clone();
    ledger.rows.extend((0..4).map(|n| Row { ended: Some(f64::from(n)), key: String::new(), ..first.clone() }));
    assert!(ledger.share().0 == 0.5 && ledger.open().count() == 0);
    assert!(ledger.close(&mut rates, "horror", "sold", None).unwrap_err().to_string().contains("no open listings"));
    // an older scan of what was sold since does not list it again
    ledger.record(&mut rates, &[(listed("Horror Mark", "~price 30 exalted"), None)]).unwrap();
    assert_eq!(ledger.open().count(), 0);
}

#[test]
fn what_the_user_says_about_an_item() {
    let (home, clock, mut rates) = (tempfile::tempdir().unwrap(), Hands::new(), rates());
    let (mut ledger, ring) = (book(home.path(), &clock), text("One", ""));
    let said = |result: poe2::trade::Result<Option<Row>>| result.unwrap_err().to_string();
    assert!(said(ledger.mark(&mut rates, &ring, "undo", None, None)).contains("nothing is marked"));
    assert!(said(ledger.mark(&mut rates, &ring, "listed", None, None)).contains("give the price it is listed for"));
    assert!(said(ledger.mark(&mut rates, &ring, "sold", None, None)).contains("give the price it sold for"));
    assert!(said(ledger.mark(&mut rates, &ring, "sold", Some("much"), None)).contains("not a price: much"));
    assert!(ledger.rows.is_empty()); // what could not be marked leaves nothing behind
    ledger.mark(&mut rates, &ring, "listed", Some("2 chaos"), Some(50.0)).unwrap();
    let sold = ledger.mark(&mut rates, &ring, "sold", None, None).unwrap().unwrap(); // for what it was listed
    assert_eq!((sold.got, sold.guess, ledger.rows.len(), book(home.path(), &clock).find(&ring).unwrap().state.as_str()), (Some(32.0), Some(50.0), 1, "sold"));
    ledger.mark(&mut rates, &ring, "undo", None, None).unwrap();
    assert!(book(home.path(), &clock).rows.is_empty());
}

fn old(id: &str) -> Value {
    json!({"id": id, "title": "Old Loop, Ruby Ring", "class": "Rings", "state": "sold", "since": 5, "ended": 9, "got": 3.0, "guess": null, "asked": null, "sale": "kept"})
}

#[test]
fn two_programs_that_change_different_sales_keep_both() {
    let (home, clock) = (tempfile::tempdir().unwrap(), Hands::new());
    store::put(home.path().join("sales"), json!({"Test|1": old("i"), "Test|2": old("j")}).as_object().unwrap(), Default::default()).unwrap();
    let (mut ledger, mut other) = (book(home.path(), &clock), book(home.path(), &clock));
    (ledger.rows[0].got, other.rows[1].got) = (Some(10.0), Some(20.0));
    other.rows.push(Row { id: "k".into(), key: String::new(), ..other.rows[0].clone() });
    ledger.save().unwrap();
    other.save().unwrap();
    let there = || book(home.path(), &clock).rows.iter().map(|r| (r.id.clone(), r.got.unwrap())).collect::<Vec<_>>();
    assert_eq!(there(), [("i".to_owned(), 10.0), ("j".to_owned(), 20.0), ("k".to_owned(), 3.0)]);
    other.rows.remove(0);
    other.save().unwrap();
    assert_eq!(there(), [("j".to_owned(), 20.0), ("k".to_owned(), 3.0)]); // a sale that is taken back leaves
    let kept = store::entries(home.path().join("sales"), "").unwrap();
    assert!(kept.values().all(|r| r["sale"] == "kept") && kept["Test|2"]["affixes"].is_array()); // what is not known here stays
}

#[test]
fn a_sale_keeps_the_whole_item() {
    let (home, clock, mut rates) = (tempfile::tempdir().unwrap(), Hands::new(), rates());
    let mut ledger = book(home.path(), &clock);
    ledger.mark(&mut rates, &text("One", ""), "sold", Some("2 chaos"), None).unwrap();
    let kept = |ledger: &Ledger| ledger.rows[0].more["affixes"][0].clone();
    assert!(kept(&ledger)["line"].as_str().unwrap().starts_with("+30") && kept(&ledger)["parts"] == json!([]));
    // with the side and tier of its listing, when that is known
    let sent = json!({"explicitMods": [{"description": "+30 to maximum Life", "mods": [{"tier": "P3", "name": "Kept", "level": 30, "magnitudes": []}]}]});
    keep_items(home.path(), "Test", &[(text("One", ""), sent.clone())]).unwrap();
    ledger.rows[0].seen += 1.0;
    ledger.save().unwrap();
    let read = book(home.path(), &clock);
    assert_eq!(
        (&kept(&read)["parts"][0]["side"], &kept(&read)["parts"][0]["tier"], &kept(&read)["parts"][0]["name"], &read.rows[0].more["item"]),
        (&json!("Prefix"), &json!(3), &json!("Kept"), &sent)
    );
}

#[test]
fn estimates_against_sales() {
    let (home, clock) = (tempfile::tempdir().unwrap(), Hands::new());
    let priced = json!({"Test|Twin": {"id": "Twin", "class": "Rings", "shape": [], "time": 1000, "by": "x", "price": {"typical": 8.0}}});
    store::put(home.path().join("price_history"), priced.as_object().unwrap(), Default::default()).unwrap();
    let mut ledger = book(home.path(), &clock);
    assert!(ledger.accuracy().contains("no sale had an estimate"));
    let row = |ended, title: &str| Row { id: "Twin".into(), state: "sold".into(), ended: Some(ended), title: title.into(), ..Row::default() };
    ledger.rows = vec![row(5000.0, "x"), row(10.0, "y")];
    assert_eq!((ledger.remember_estimates().unwrap(), ledger.rows[0].guess, ledger.rows[1].guess), (1, Some(8.0), None)); // not one from after it
    ledger.rows[0].got = Some(4.0);
    assert!(ledger.accuracy().contains("1 with an estimate, half of them within x2.0") && ledger.accuracy().contains("50%"));
}

#[test]
fn the_words_for_the_tool() {
    let (home, clock, mut rates) = (tempfile::tempdir().unwrap(), Hands::new(), rates());
    let mut ledger = book(home.path(), &clock);
    ledger.record(&mut rates, &[(listed("One", "~price 2 chaos"), Some(40.0))]).unwrap();
    let mut say = |action: &str, item: Option<&str>, price: Option<&str>| value(&mut ledger, &mut rates, action, item, price);
    assert!(say("list", None, None).unwrap().starts_with("Open listings (1):\n  One, Ruby Ring: ~32 ex"));
    assert!(say("sold", None, None).unwrap_err().to_string().contains("give the name") && say("eat", None, None).unwrap_err().to_string().contains("action is"));
    let sold = say("sold", Some("one"), Some("1.5 div")).unwrap();
    assert!(
        sold.starts_with("One, Ruby Ring: sold for ~450 ex\n")
            && sold.contains("Sold (1, ~450 ex):")
            && sold.contains("80% of an asking price as income (a guess; 1 of 5 sales known)")
    );
    let rules = say("rules", None, None).unwrap();
    assert!(rules.contains("none yet: a rule needs 3 sales") && rules.contains("sold | One, Ruby Ring | Rings | 40 | 32 | 450 | 0 | +30 to maximum Life"));
    assert_eq!(identity(&listed("One", "~price 2 chaos")), identity(&listed("One", "")));
    let _: &mut dyn Rates = &mut BTreeMap::new();
}
