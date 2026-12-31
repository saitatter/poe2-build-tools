// SPDX-License-Identifier: AGPL-3.0-only
//! The part of tests/test_market.py about prices, and that of tests/test_tools.py about what makes the price of a rare item.
mod common;
use common::{Fake, Hands, good, know, market, refusing, reply, selling};
use poe2::{
    items::{Item, parse},
    store,
    trade::{Error, Market, asking, base_query, by_text, rolls, search_item, unused, worth},
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::atomic::{AtomicBool, Ordering},
};

const TABLET: &str =
    "Item Class: Tablet\nRarity: Magic\nTeeming Breach Tablet of the Form\n--------\nItem Level: 80\n--------\n18% increased Quantity of Items found in Map";

fn tablet() -> Item {
    parse(TABLET)
}

fn of_class(class: &str, item: Item) -> Item {
    Item { class: class.into(), ..item }
}

fn unique(name: &str) -> Item {
    Item { rarity: "Unique".into(), name: name.into(), base: "Base".into(), text: name.into(), class: "Belts".into(), ..Item::default() }
}

fn rates(market: &Market, rates: Value) {
    know(market, "ninja Test", rates, 0.0);
}

fn typical(market: &mut Market, item: &Item) -> Option<f64> {
    market.gear(item).unwrap().and_then(|p| p.typical)
}

#[test]
fn what_poe_ninja_has_needs_no_request() {
    let (home, clock) = (tempfile::tempdir().unwrap(), Hands::new());
    let site = refusing();
    let mut asking = market(home.path(), site.clone(), clock.clone());
    know(&asking, "currency ids", json!({"divine orb": "divine", "this omen": "a", "that omen": "b"}), 0.0);
    rates(&asking, json!({"divine orb": 300.0}));
    assert_eq!((asking.divine().unwrap(), site.count()), (Some(300.0), 0));
    // what it lacks is asked once, also when the site refuses
    rates(&asking, json!({}));
    let mut asking = market(home.path(), site.clone(), clock.clone());
    assert!(asking.divine().is_err() && asking.divine().is_err());
    assert_eq!(site.count(), 1);
    clock.turn(3601.0);
    rates(&asking, json!({}));
    assert!(asking.divine().is_err() && site.count() == 2); // an hour later it is asked again
    // but not when it wants a login, and that is no failure
    know(&asking, "official Test divine orb", json!({"failed": "HTTP 401 from the site: Unauthorized"}), 2.0);
    assert_eq!((asking.value("Divine Orb").unwrap(), site.count()), (None, 2));
    let closed = Fake::new(|_, _| Ok(reply(401, b"Unauthorized")));
    let mut asking = market(home.path(), closed.clone(), clock);
    assert_eq!((asking.value("This Omen").unwrap(), asking.value("That Omen").unwrap(), closed.count()), (None, None, 1)); // nothing else is asked there for a day
}

#[test]
fn the_exchange_of_the_site_is_only_believed_when_offers_agree() {
    let value = |amounts: &'static [f64]| {
        let home = tempfile::tempdir().unwrap();
        let mut one = market(
            home.path(),
            Fake::new(move |_, _| {
                let offers: Vec<Value> = amounts.iter().map(|a| json!({"exchange": {"amount": a}, "item": {"amount": 1}})).collect();
                good(json!({"result": {"a": {"listing": {"offers": offers}}}}))
            }),
            Hands::new(),
        );
        know(&one, "currency ids", json!({"omen": "o"}), 0.0);
        rates(&one, json!({}));
        one.value("Omen").unwrap().map(|v| v.0)
    };
    assert_eq!((value(&[8.0, 9.0, 10.0, 11.0, 12.0]), value(&[1.0, 1.0, 1.0, 11.0, 12.0, 13.0, 14.0]), value(&[10.0, 10.0])), (Some(10.0), None, None));
}

#[test]
fn the_lists_of_poe_ninja_are_read() {
    let home = tempfile::tempdir().unwrap();
    let ninja = Fake::new(|url, _| match url {
        u if u.contains("UniqueJewels") => Ok(reply(404, b"")),
        u if u.contains("/stash/") => good(json!({"core": {"rates": {"exalted": 100}}, "lines": [
            {"name": "Name", "baseType": "Base", "primaryValue": 0.9, "listingCount": 4}, {"name": "Name", "baseType": "Base", "primaryValue": 0.7, "listingCount": 12}, {"name": "X"}]})),
        _ => good(json!({"core": {"rates": {"exalted": 300}}, "items": [{"id": "alch", "name": "Orb of Alchemy", "detailsId": "orb-of-alchemy"}],
                         "lines": [{"id": "alch", "primaryValue": 0.01}, {"id": "none", "primaryValue": null}]})),
    });
    let mut one = market(home.path(), ninja.clone(), Hands::new());
    let known = one.ninja().unwrap();
    assert_eq!((known["alch"], known["orb of alchemy"], known["orb-of-alchemy"], known["exalted"], known["divine"]), (3.0, 3.0, 3.0, 1.0, 300.0));
    assert!(ninja.sent.lock().unwrap()[0].0.ends_with("?league=Test&type=Currency") && !known.contains_key("none"));
    assert_eq!(one.unique(&unique("Name")).unwrap().unwrap().typical, Some(70.0)); // of several variants the cheapest
    let orb = Item { base: "Orb of Alchemy".into(), stack: 4, ..Item::default() };
    assert_eq!(one.stackable(&orb).unwrap().unwrap().total, 12.0);
    assert_eq!((one.rate("divine").unwrap(), one.rate("exalted").unwrap(), one.rate("nothing").unwrap()), (Some(300.0), Some(1.0), None));
}

#[test]
fn prices_by_name() {
    let home = tempfile::tempdir().unwrap();
    let mut first = market(home.path(), refusing(), Hands::new());
    rates(&first, json!({"divine orb": 300.0, "orb of chance": 2.0}));
    know(&first, "uniques Test", json!({"name|base": [70.0, 12], "cheap|base": [0.9, 10000]}), 0.0);
    let said = search_item::prices(&mut first, "divine orb, name, nothing like it").unwrap();
    let lines: Vec<&str> = said.split('\n').collect();
    assert_eq!(lines[0], "divine orb: 300 ex");
    assert!(lines[1].starts_with("name, base: ~70 ex, unique") && lines[2].contains("search_item"));
}

#[test]
fn a_unique_that_is_cheap_on_poe_ninja_is_asked_on_the_site() {
    let (home, site) = (tempfile::tempdir().unwrap(), selling(50, &[3.0, 4.0, 5.0, 5.0, 5.0]));
    let mut first = market(home.path(), site.clone(), Hands::new());
    know(&first, "uniques Test", json!({"name|base": [70.0, 12], "cheap|base": [0.9, 10000]}), 0.0);
    assert_eq!((typical(&mut first, &unique("Name")), site.count()), (Some(70.0), 0));
    assert_eq!(typical(&mut first, &unique("Cheap")), Some(5.0));
    let query = site.query();
    assert_eq!((&query["name"], &query["type"]), (&json!("Cheap"), &json!("Base")));
}

#[test]
fn few_listings_are_priced_from_the_cheap_end() {
    let few = [5.0, 6.0, 8.0, 10.0, 12.0, 12.8, 15.2, 17.0, 17.0, 17.0];
    assert_eq!((asking(&few, 12), asking(&few, 9000), asking(&[3.0], 1), asking(&[], 0)), (Some(10.0), Some(12.8), Some(3.0), None));
}

#[test]
fn two_programs_keep_the_prices_of_each_other() {
    let (home, clock) = (tempfile::tempdir().unwrap(), Hands::new());
    let shop = || market(home.path(), selling(50, &[5.0, 6.0]), clock.clone());
    let ring = |n: u32| of_class("Rings", parse(&format!("Item Class: Rings\nRarity: Rare\nA\nB\n--------\nItem Level: 80\n--------\n+{n} to maximum Life")));
    let (mut one, mut other) = (shop(), shop());
    know(&one, "stat ids, first of a name", json!({"# to maximum life": "explicit.life"}), 0.0);
    typical(&mut one, &ring(1));
    typical(&mut other, &ring(2));
    let mut later = shop();
    assert!([1, 2].iter().all(|&n| later.remembers(&Market::gear_key(&ring(n)))));
    later.forget(&Market::gear_key(&ring(1)));
    assert!(!later.remembers(&Market::gear_key(&ring(1))));
    clock.turn(25.0 * 3600.0);
    assert!(!later.remembers(&Market::gear_key(&ring(2))));
}

#[test]
fn what_is_no_gear() {
    let asked = base_query(&tablet()).unwrap();
    assert_eq!((&asked["type"], &asked["filters"]["type_filters"]["filters"]["category"]["option"]), (&json!("Breach Tablet"), &json!("map.tablet")));
    for (class, base, kind) in [
        ("Waystones", "Waystone (Tier 15)", "Waystone (Tier 15)"),
        ("Charms", "Vibrant Antidote Charm of the Sylvan", "Antidote Charm"),
        ("Life Flasks", "Seething Ultimate Life Flask of the Sky", "Ultimate Life Flask"),
    ] {
        assert_eq!(base_query(&Item { base: base.into(), ..of_class(class, tablet()) }).unwrap()["type"], kind);
    }
    assert!(base_query(&of_class("Rings", tablet())).unwrap().get("type").is_none() && base_query(&of_class("Omens", tablet())).is_none());
    let home = tempfile::tempdir().unwrap();
    let site = selling(50, &[3.0, 4.0, 5.0]);
    let mut other = market(home.path(), site.clone(), Hands::new());
    know(&other, "stat ids, first of a name", json!({}), 0.0);
    // without a modifier that can be searched the base alone gives a price
    let found = other.gear(&tablet()).unwrap().unwrap();
    assert!(found.typical == Some(4.0) && found.how.contains("same base") && found.how.contains("1 not searchable"));
    assert_eq!(other.gear(&Item { text: "a ring".into(), ..of_class("Rings", tablet()) }).unwrap(), None);
    // a used tablet is searched among unused ones, and gets the part of their price that it has uses left
    let uses = |n: u32| Item { text: format!("Item Class: Tablet\n--------\n{n} uses remaining (implicit)\n--------\n18% increased"), ..tablet() };
    let found = other.gear(&uses(3)).unwrap().unwrap();
    assert_eq!(site.query()["stats"].as_array().unwrap().last().unwrap()["filters"][0], json!({"id": "pseudo.pseudo_number_of_uses_remaining", "value": {"min": 10}}));
    assert!((found.typical.unwrap() - 1.2).abs() < 1e-9 && found.how.contains("30% of the uses"));
    assert_eq!(typical(&mut other, &uses(10)), Some(4.0));
    assert!(unused(&of_class("Rings", uses(3))).is_none() && unused(&tablet()).is_none());
}

#[test]
fn of_very_many_matches_the_listings_are_not_read_for_a_tab() {
    let (home, site) = (tempfile::tempdir().unwrap(), selling(9000, &[1.0, 1.0]));
    let mut other = market(home.path(), site.clone(), Hands::new());
    know(&other, "stat ids, first of a name", json!({"# to maximum life": "explicit.life"}), 0.0);
    let ring = Item { mods: vec!["+30 to maximum Life".into()], text: "many".into(), ..of_class("Rings", tablet()) };
    other.skim = true;
    let skimmed = other.gear(&ring).unwrap().unwrap();
    assert!(skimmed.typical == Some(1.0) && skimmed.matches == Some(9000) && site.count() == 1);
    assert!(other.gear(&ring).unwrap().unwrap() == skimmed && site.count() == 1);
    other.skim = false; // but they are when the item is asked for by hand
    assert!(other.gear(&ring).unwrap().unwrap().matches == Some(9000) && site.count() == 3);
    // and what was read is kept to learn from
    assert!(!store::entries(home.path().join("learned_listings"), "Test|").unwrap().is_empty());
}

#[test]
fn a_refusal_is_not_kept_as_a_price() {
    let (home, down) = (tempfile::tempdir().unwrap(), std::sync::Arc::new(AtomicBool::new(true)));
    let is_down = down.clone();
    let mut shop = market(
        home.path(),
        Fake::new(move |url, _| match url {
            _ if is_down.load(Ordering::Relaxed) => Ok(reply(500, b"oops")),
            u if u.contains("/search/") => good(json!({"id": "q", "total": 0, "result": []})),
            _ => panic!("nothing to download"),
        }),
        Hands::new(),
    );
    let item = Item { text: "x".into(), ..tablet() };
    know(&shop, "stat ids, first of a name", json!({}), 0.0);
    assert!(matches!(shop.gear(&item), Err(Error::Site(_))));
    down.store(false, Ordering::Relaxed);
    let none = shop.gear(&item).unwrap().unwrap();
    assert_eq!((none.matches, none.typical), (Some(0), None));
}

#[test]
fn modifiers_become_filters() {
    let home = tempfile::tempdir().unwrap();
    let mut one = market(home.path(), refusing(), Hands::new());
    know(
        &one,
        "stat ids, first of a name",
        json!({"#% increased critical hit chance": "global", "#% increased critical hit chance (local)": "local", "adds # to # fire damage": "fire", "#% increased attribute requirements": "req", "cannot be frozen": "frozen"}),
        0.0,
    );
    let mods =
        ["20% increased Critical Hit Chance", "Adds 10 to 20 Fire Damage", "35% reduced Attribute Requirements", "Cannot be Frozen", "Nothing Known"].map(String::from);
    let (found, unknown) = one.filters("Bows", &mods).unwrap();
    assert_eq!(found, [("local".into(), Some(20.0)), ("fire".into(), Some(15.0)), ("req".into(), Some(-35.0)), ("frozen".into(), None)]);
    assert_eq!((unknown, one.filters("Rings", &mods[..1]).unwrap().0[0].0.as_str()), (vec!["Nothing Known".to_owned()], "global"));
}

#[test]
fn the_site_has_some_modifiers_twice() {
    let crit = "explicit.stat_2375316951";
    let text = "#% increased Critical Hit Chance";
    let names = by_text(&[
        json!({"text": "# to Spirit", "id": "usual"}),
        json!({"text": "# to Spirit", "id": "rare"}),
        json!({"text": text, "id": "global"}),
        json!({"text": text, "id": crit}),
    ]);
    assert_eq!(
        (&names["# to spirit"], &names["#% increased critical hit chance"], &names["#% increased critical hit chance (local)"]),
        (&"usual".to_owned(), &"global".to_owned(), &crit.to_owned())
    );
}

#[test]
fn what_makes_the_price_of_a_rare_item() {
    let best: HashMap<String, f64> = [
        "Adds (12-19) to (22-32) Physical Damage to Attacks",
        "Adds (1-4) to (60-71) Lightning damage to Attacks",
        "+(110-124) to maximum Mana",
        "+2 to Level of all Melee Skills",
        "+(41-45)% to Lightning Resistance",
        "+(38-43)% of Armour also applies to Elemental Damage",
    ]
    .iter()
    .map(|text| (rolls::template(text), rolls::highest(text).unwrap()))
    .collect();
    let mods = [
        "Adds 10 to 16 Physical Damage to Attacks",
        "Adds 2 to 42 Lightning damage to Attacks",
        "+25 to maximum Mana",
        "+2 to Level of all Melee Skills",
        "+8% to Lightning Resistance",
        "+30% of Armour also applies to Elemental Damage",
    ]
    .map(String::from)
    .to_vec();
    let gloves = Item { class: "Gloves".into(), mods, ..Item::default() };
    assert_eq!((best["adds # to # physical damage to attacks"], best["# to maximum mana"]), (25.5, 124.0));
    assert_eq!(rolls::weak(&gloves, &best), ["+25 to maximum Mana", "+8% to Lightning Resistance"]);
    assert!(rolls::weak(&gloves, &HashMap::new()).is_empty()); // without data every modifier counts
    let home = tempfile::tempdir().unwrap();
    let mut ids = market(home.path(), refusing(), Hands::new());
    know(&ids, "stat ids, first of a name", best.keys().map(|k| (k.clone(), json!(k))).collect::<serde_json::Map<_, _>>().into(), 0.0);
    let (steps, _) = rolls::similar(&mut ids, &gloves, 0.8, &best).unwrap();
    let melee = json!({"id": "# to level of all melee skills", "value": {"min": 2.0}});
    let filters = |step: usize, group: usize| steps[step].stats[group]["filters"].as_array().unwrap();
    assert!(steps.len() == 4 && (1..4).all(|n| filters(n, 0).contains(&melee))); // a similar item always has the skill levels
    assert!(filters(1, 0).len() == 4 && !filters(1, 0).iter().any(|f| f["id"].as_str().unwrap().contains("mana"))); // weak rolls are dropped before good ones
    assert_eq!([2, 3].map(|n| steps[n].stats[1]["value"]["min"].as_u64()), [Some(2), Some(1)]);
    assert!(steps[2].how.starts_with("all but one of the modifiers that matter (always with: +2 to Level of all Melee Skills), rolls at 80%"));
    let on = |tags: &[&str]| rolls::rolls_on(tags, &["gloves", "str_armour", "default"], &[0.0, 1.0, 0.0]);
    assert!(!on(&["gloves", "armour"]) && on(&["boots", "armour"]));
}

#[test]
fn the_best_rolls_come_from_the_file_of_path_of_building() {
    let pob = tempfile::tempdir().unwrap();
    std::fs::create_dir(pob.path().join("Data")).unwrap();
    std::fs::write(pob.path().join("Data").join("ModItem.lua"), r#"
	["A"] = { type = "Prefix", affix = "X", "+(10-20) to maximum Life", statOrder = { 1 }, level = 1, group = "L", weightKey = { "ring", "default", }, weightVal = { 1, 0 }, },
	["B"] = { type = "Prefix", affix = "Y", "+(30-40) to maximum Life", statOrder = { 1 }, level = 1, group = "L", weightKey = { "ring", "default", }, weightVal = { 1, 0 }, },
	["C"] = { type = "Suffix", affix = "Z", "+(30-40) to Spirit", statOrder = { 1 }, level = 1, group = "S", weightKey = { "amulet", "default", }, weightVal = { 1, 0 }, },
"#).unwrap();
    let known = rolls::best_rolls("Rings", pob.path());
    assert_eq!((known.len(), known["# to maximum life"]), (1, 40.0));
    assert!(rolls::best_rolls("Rings", std::path::Path::new("no pob")).is_empty() && rolls::best_rolls("Omens", pob.path()).is_empty());
}

#[test]
fn the_listings_near_a_price_are_kept_whole() {
    let home = tempfile::tempdir().unwrap();
    let one = market(home.path(), refusing(), Hands::new());
    let listed: Vec<(Value, f64)> =
        [1.0, 9.0, 11.0, 90.0].iter().enumerate().map(|(n, &worth)| (json!({"id": n.to_string(), "item": {"n": n}, "listing": {}}), worth)).collect();
    worth::keep_whole(&one, "Rings", &listed, 10.0);
    let kept = store::entries(home.path().join("market_items"), "Test|").unwrap();
    assert_eq!(kept.values().map(|r| r["worth"].as_f64().unwrap()).collect::<Vec<_>>(), [9.0, 11.0]);
}
