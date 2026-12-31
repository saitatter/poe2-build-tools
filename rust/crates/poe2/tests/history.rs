// SPDX-License-Identifier: AGPL-3.0-only
//! The parts of tests/test_stash_scan.py about prices learned before, and about what the sales say.
use poe2::{
    items::{Item, parse},
    store,
    trade::{
        Price,
        history::{self, History, Seen},
        rules::{self, What},
        sales::{self, Row},
    },
};
use serde_json::json;

fn band(name: &str, life: u32, extra: &str) -> Item {
    parse(&format!("Item Class: Rings\nRarity: Rare\n{name}\nRuby Ring\n--------\nItem Level: 80\n--------\n+{life} to maximum Life{extra}"))
}

fn price(value: f64) -> Price {
    Price { typical: Some(value), low: Some(value), matches: Some(20), how: "x".into(), ..Price::default() }
}

#[test]
fn prices_learned_before_save_searches() {
    let home = tempfile::tempdir().unwrap();
    let at = |now: f64| History::new(home.path(), "test", now).unwrap();
    let mut learned = at(1000.0);
    (0..6).for_each(|n| learned.record(&band(&format!("Cheap {n}"), 20 + n, ""), Some(&price(1.0))));
    learned.save().unwrap();
    let mut learned = at(2000.0);
    let weak: Vec<Item> = (0..40).map(|n| band(&format!("Weak {n}"), 10, "")).collect();
    let got: Vec<Option<Price>> = weak.iter().map(|item| learned.estimate(item)).collect();
    // an item like the cheap ones needs no search, but some are searched as a control
    let searched = got.iter().filter(|g| g.is_none()).count();
    assert!(0 < searched && searched < 20, "{searched}");
    assert!(got.iter().flatten().all(|g| g.history.as_deref() == Some("cheap") && g.typical == Some(1.0)));
    assert!((0..10).all(|n| learned.estimate(&band(&format!("High {n}"), 90, "")).is_none()));
    assert!((0..10).all(|n| learned.estimate(&band(&format!("New {n}"), 10, "\n+40 to Spirit")).is_none()));
    assert_eq!(learned.estimate(&band("Twin", 25, "")).unwrap().typical, Some(1.0));
    assert_eq!((learned.like(&band("x", 1, "")), learned.like(&band("x", 1, "\n+4 to Spirit\n+3 to Mana"))), (Some(1.0), None));
    learned.record(&band("Surprise", 12, ""), Some(&price(80.0)));
    learned.record(&band("Surprise two", 13, ""), Some(&price(90.0)));
    learned.save().unwrap();
    let after = at(3000.0);
    assert!(!weak.iter().any(|item| after.estimate(item).is_some_and(|p| p.history.as_deref() == Some("cheap")))); // expensive finds end the prediction
    store::put(
        home.path().join("sales"),
        json!({"test|1": {"state": "sold", "class": "Rings", "mods": ["+50 to maximum Life"], "got": 45.0, "ended": 900}}).as_object().unwrap(),
        Default::default(),
    )
    .unwrap();
    assert_eq!(at(1000.0).estimate(&band("Sold twin", 55, "")).unwrap().typical, Some(45.0)); // what you sold comes first
}

#[test]
fn prices_of_few_listings_from_before_the_cheap_quarter_are_not_used_again() {
    let sound = |row| history::sound(&serde_json::from_value::<Seen>(row).unwrap());
    assert_eq!(
        [json!({"price": {"matches": 12}}), json!({"price": {"matches": 12}, "by": "x"}), json!({"price": {"matches": 200}}), json!({"price": {"matches": null}})]
            .map(sound),
        [false, true, true, true]
    );
}

fn sold(class: &str, ratio: f64, mods: &[&str]) -> Row {
    Row {
        state: "sold".into(),
        class: class.into(),
        rarity: "Rare".into(),
        mods: mods.iter().map(|m| m.to_string()).collect(),
        guess: Some(40.0),
        got: Some(40.0 * ratio),
        ..Row::default()
    }
}

fn when(kind: &str, value: &str) -> (String, String) {
    (kind.into(), value.into())
}

#[test]
fn what_the_sales_say() {
    let rings = [0.5, 0.5, 0.6].map(|r| sold("Rings", r, &[]));
    let belts: Vec<Row> = (0..4).map(|_| sold("Belts", 1.0, &[])).collect();
    let found = rules::price_rules(&[&rings[..], &belts].concat());
    assert_eq!(found[0].when, [when("class", "Rings")]);
    assert!(matches!(found[0].what, What::Price { factor, sales: 3 } if (factor - 0.5).abs() < 0.005));
    assert_eq!(rules::say(&found[0]), "Rings: sold for 50% of the estimate (3 sales)");
    assert!(!rules::matching(&found, &sold("Rings", 1.0, &[])).is_empty() && rules::matching(&found, &sold("Belts", 1.0, &[])).is_empty());
    assert!(rules::price_rules(&[&rings[..2], &belts].concat()).is_empty()); // two sales make no rule
    let spirit = [30, 40, 50].map(|n| sold("Amulets", 2.0, &[&format!("+{n} to Spirit")]));
    let life: Vec<Row> = (0..3).map(|_| sold("Amulets", 1.0, &["+1 to maximum Life"])).collect();
    assert!(rules::price_rules(&[&spirit[..], &life].concat())[0].when.contains(&when("mod", "+# to spirit")));
    let unsold: Vec<Row> = (0..6).map(|n| if n < 3 { Row { state: "withdrawn".into(), ..sold("Boots", 1.0, &[]) } } else { sold("Rings", 1.0, &[]) }).collect();
    assert!(rules::infer(&unsold, 1.0).iter().any(|r| matches!(r.what, What::Unsold { unsold: 3, .. })));
}

#[test]
fn the_same_item_has_the_same_name_here_and_in_python() {
    let item = band("Dire Loop", 30, "\n+3 to \u{c9}lan");
    assert_eq!(sales::identity(&item), "4bc5b814c10a70d2db64731b32514f2d9e760d11");
}
