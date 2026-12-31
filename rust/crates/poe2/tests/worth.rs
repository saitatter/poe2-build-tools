// SPDX-License-Identifier: AGPL-3.0-only
//! tests/test_worth.py: what is learned about the worth of modifiers.
mod common;
use common::{Hands, market, refusing};
use poe2::{
    items::Item,
    store,
    trade::{
        Market, history,
        worth::{self, Example, Source},
    },
};
use serde_json::{Map, Value, json};
use std::path::Path;

/// Numbers that look random and are the same every time.
struct Chance(u64);

impl Chance {
    fn part(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D049BB133111EB);
        (mixed ^ (mixed >> 31)) as f64 / u64::MAX as f64
    }

    fn below(&mut self, count: usize) -> usize {
        ((self.part() * count as f64) as usize).min(count - 1)
    }
}

/// (modifiers, price): spirit makes it 16 times as expensive, cast speed and spell damage only together 32 times.
fn ring(chance: &mut Chance) -> (Vec<String>, f64) {
    let mut names = vec![
        ("+# to Spirit", "60"),
        ("+# to maximum Life", "100"),
        ("+# to Dexterity", "30"),
        ("#% increased Cast Speed", "20"),
        ("#% increased Spell Damage", "80"),
        ("+# to Accuracy Rating", "300"),
    ];
    let mods: Vec<String> = (0..3)
        .map(|_| {
            let (name, top) = names.remove(chance.below(names.len()));
            name.replace('#', top)
        })
        .collect();
    let text = mods.join(" ");
    let price = 2.0 * if text.contains("Spirit") { 16.0 } else { 1.0 } * if text.contains("Cast") && text.contains("Spell") { 32.0 } else { 1.0 };
    (mods, price * 2f64.powf(chance.part() - 0.5))
}

fn filled(market: &Market, count: usize) {
    let (mut chance, now) = (Chance(1), market.site.clock.now());
    let rows: Map<String, Value> = (0..count)
        .map(|n| {
            let (mods, price) = ring(&mut chance);
            (format!("Test|{n}"), json!({"id": n.to_string(), "class": "Rings", "shape": history::shape(&mods), "time": now, "price": {"typical": price}}))
        })
        .collect();
    store::put(market.site.data.join("price_history"), &rows, Default::default()).unwrap();
}

fn item(mods: &[&str]) -> Item {
    Item { class: "Rings".into(), rarity: "Rare".into(), mods: mods.iter().map(|m| m.to_string()).collect(), ..Item::default() }
}

fn time_of(data: &Path) -> f64 {
    store::load(data.join("worth_model")).unwrap()["Test"]["time"].as_f64().unwrap()
}

#[test]
fn what_modifiers_are_worth() {
    let (home, clock) = (tempfile::tempdir().unwrap(), Hands::new());
    let mut one = market(home.path(), refusing(), clock.clone());
    assert!(worth::model(&mut one).unwrap().is_none() && worth::report(&mut one, None).unwrap().contains("Not enough prices"));
    filled(&one, 150);
    let made = worth::model(&mut one).unwrap().unwrap();
    assert!(made.useful() && made.test.order > 0.7 && made.test.of_kind < 0.3 && made.pairs, "{:?}", made.test);
    let judge = |mods: &[&str]| worth::judge(Some(&made), &item(mods)).unwrap();
    let (spirit, plain, pair) = (
        judge(&["+60 to Spirit", "+30 to Dexterity"]),
        judge(&["+300 to Accuracy Rating", "+30 to Dexterity"]),
        judge(&["20% increased Cast Speed", "80% increased Spell Damage"]),
    );
    assert!(spirit.typical > 4.0 * plain.typical && spirit.parts[0].0 == ["+# to spirit"]);
    assert!(pair.typical > 4.0 * plain.typical && pair.parts.iter().any(|(names, _)| names.len() == 2));
    assert!(judge(&["+10 to Spirit", "+30 to Dexterity"]).typical < spirit.typical / 3.0); // a low roll is worth less
    assert!(plain.score + 30 < spirit.score && spirit.score <= 100 && worth::words(&spirit).contains("value score"));
    assert!(
        worth::judge(Some(&made), &Item { rarity: "Unique".into(), ..item(&["+60 to Spirit"]) }).is_none()
            && worth::judge(Some(&made), &item(&["Grants Nothing Known"])).is_none()
    );
    assert!(made.weights.iter().all(|(key, &weight)| weight >= 0.0 || !key.contains('\t'))); // no weight is negative
    let text = worth::report(&mut one, Some("ring")).unwrap();
    assert!(text.contains("agreement") && text.contains("to spirit") && text.contains("more for both"));
    // it is not learned again on the same day, but it is when there is more to learn from
    let before = time_of(home.path());
    filled(&one, 200);
    assert_eq!((worth::model(&mut one).unwrap().unwrap().marks, time_of(home.path())), (made.marks.clone(), before));
    clock.turn(2.0 * 86400.0);
    worth::model(&mut one).unwrap();
    assert!(time_of(home.path()) > before);
}

#[test]
fn the_listings_from_before_are_taken_over_once() {
    let home = tempfile::tempdir().unwrap();
    let mut one = market(home.path(), refusing(), Hands::new());
    let listing = |id: &str| json!({"id": id, "listing": {"price": {"amount": 2, "currency": "exalted"}}, "item": {"rarity": "Rare", "explicitMods": ["+5 to Spirit"]}});
    store::save(home.path().join("upgrades_tower_shield"), &json!({"league": "Test", "listings": {"a": listing("a")}, "time": 0})).unwrap();
    store::save(home.path().join("upgrades_ring"), &json!({"league": "Other", "listings": {"b": listing("b")}})).unwrap();
    worth::model(&mut one).unwrap();
    let kept = store::entries(home.path().join("learned_listings"), "").unwrap();
    assert_eq!((kept.keys().map(String::as_str).collect::<Vec<_>>(), &kept["Test|a"]["class"]), (vec!["Test|a"], &json!("Shields")));
    assert_eq!(kept["Test|a"]["time"], one.site.clock.now()); // when it was listed is not known
    store::remove(home.path().join("learned_listings")).unwrap();
    worth::model(&mut one).unwrap();
    assert!(store::entries(home.path().join("learned_listings"), "").unwrap().is_empty());
}

#[test]
fn noise_teaches_nothing() {
    let mut chance = Chance(5);
    let example = |source, rolls: Vec<String>, price, of: Option<String>| Example {
        class: "Rings".into(),
        source,
        rolls: rolls.into_iter().map(|r| (r, 1.0)).collect(),
        price,
        of,
    };
    let noise: Vec<(Vec<String>, f64)> = (0..150).map(|_| (vec![format!("m{}", chance.below(9)), format!("n{}", chance.below(9))], chance.part() * 8.0)).collect();
    let rows: Vec<Example> = noise.iter().enumerate().map(|(n, (mods, price))| example(Source::Searched, mods.clone(), *price, Some(n.to_string()))).collect();
    assert!(worth::examine(&rows, false).order < worth::SURE); // prices without a reason are not believed
    // the listings found by an item's own search are left out of its test
    let marked = |known: bool| -> f64 {
        let rows: Vec<Example> = noise
            .iter()
            .enumerate()
            .flat_map(|(n, (mods, price))| {
                let mods = [&mods[..], &[format!("only {n}")]].concat();
                let twin = example(Source::Listing, mods.clone(), *price, known.then(|| n.to_string()));
                [example(Source::Searched, mods, *price, Some(n.to_string())), twin.clone(), twin.clone(), twin]
            })
            .collect();
        worth::examine(&rows, false).order
    };
    assert!(marked(true) < worth::SURE && marked(false) > 0.8);
}

#[test]
fn what_is_kept_of_a_listing() {
    let home = tempfile::tempdir().unwrap();
    let mut one = market(home.path(), refusing(), Hands::new());
    common::know(&one, "ninja Test", json!({"divine orb": 300.0}), 0.0);
    let entry = |id: &str, more: Value| {
        let mut item = json!({"rarity": "Rare", "explicitMods": [{"description": "+30% to [Resistances|Fire Resistance]"}, "+20% to Cold Resistance", "+13% to Fire and Chaos Resistances"], "implicitMods": ["+5 to Spirit"]});
        item.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        json!({"id": id, "listing": {"price": {"amount": 2, "currency": "divine"}}, "item": item})
    };
    let mut unpriced = entry("d", json!({}));
    unpriced["listing"] = json!({"price": null});
    worth::note(
        &mut one,
        "Rings",
        &[entry("a", json!({})), entry("b", json!({"rarity": "Unique"})), entry("c", json!({"corrupted": true})), Value::Null, unpriced],
        Some("of me"),
        None,
    )
    .unwrap();
    let rows = store::entries(home.path().join("learned_listings"), "Test|").unwrap();
    assert_eq!((rows.len(), &rows["Test|a"]["price"], &rows["Test|a"]["of"]), (1, &json!(600.0), &json!("of me")));
    let shape: history::Shape = serde_json::from_value(rows["Test|a"]["shape"].clone()).unwrap();
    let mut found = worth::rolls_of(&shape);
    found.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(found, [("+#% to chaos resistance".into(), 13.0), ("resistance".into(), 63.0)]); // elemental resistances count together, chaos apart
    assert_eq!(worth::rolls_of(&[("resistance".into(), 60.0)]), [("resistance".into(), 60.0)]);
}
