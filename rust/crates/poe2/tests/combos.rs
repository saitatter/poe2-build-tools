// SPDX-License-Identifier: AGPL-3.0-only
//! Tests of modifier combinations, unique uses and item pricing (from tests/test_tools.py and tests/test_stash_scan.py).
mod common;

use common::{Hands, good, market, selling};
use poe2::{
    items::parse,
    trade::{
        Clock, category,
        combos::{self, Book, Combo},
        price_item,
        uses::{self, Uses},
    },
};
use serde_json::{Value, json};
use std::collections::HashMap;

const BOW: &str = "Item Class: Bows
Rarity: Rare
Name
Bow
--------
Quality: +10% (augmented)
Physical Damage: 154-264 (augmented)
Attacks per Second: 1.32
--------
Item Level: 80
--------
20% increased Physical Damage (rune)
--------
80% increased Physical Damage
Adds 5 to 15 Physical Damage
10% increased Attack Speed";

const SHOES: &str = "Item Class: Boots
Rarity: Normal
Exceptional Quickslip Shoes
--------
Quality: +25% (augmented)
--------
Sockets: S 
--------
Item Level: 82";

const LOCKED: &str = "Item Class: Bows
Rarity: Rare
Horror Mark
Gemini Bow
--------
Item Level: 81
--------
{ Fractured Prefix Modifier \"Vapourising\" (Tier: 1) }
Adds 8(1-12) to 207(202-234) Lightning Damage
{ Suffix Modifier \"of the Panther\" (Tier: 4) }
+22(21-24) to Dexterity
--------
Note: ~price 2 chaos";

#[test]
fn base_values_and_features() {
    let base = combos::base_values(BOW);
    assert!((base["phys"] - 85.0).abs() < 0.01, "phys={:?}", base.get("phys"));
    assert!((base["speed"] - 1.2).abs() < 1e-6, "speed={:?}", base.get("speed"));

    let have = combos::features(
        &["80% increased Physical Damage".into(), "Adds 5 to 15 Physical Damage".into(), "10% increased Attack Speed".into()],
        &base,
        &["20% increased Physical Damage (rune)".into()],
    );
    assert!((have["pdps"] - 95.0 * 2.0 * 1.2 * 1.32).abs() < 0.01, "pdps={}", have["pdps"]);

    let have = combos::features(
        &["+30% to Fire Resistance".into(), "+10% to all Elemental Resistances".into(), "+20% to Chaos Resistance".into()],
        &HashMap::new(),
        &["+15% to Cold Resistance (implicit)".into()],
    );
    assert_eq!(have["resistance"], 75.0);

    let mut es_base = HashMap::new();
    es_base.insert("es".into(), 30.0);
    es_base.insert("quality".into(), 1.2);
    let have = combos::features(
        &["89% increased Evasion and Energy Shield".into(), "+20 to maximum Energy Shield".into(), "45% increased Energy Shield Recharge Rate".into()],
        &es_base,
        &[],
    );
    assert!((have["es"] - 50.0 * 1.89 * 1.2).abs() < 0.01, "es={}", have["es"]);

    let combo = Combo { kind: "Belts".into(), name: "c".into(), needs: vec![("+# to maximum Life".into(), 100.0), ("resistance".into(), 70.0)] };
    assert!(combos::fits(&combo, &HashMap::from([("# to maximum life".into(), 100.0), ("resistance".into(), 70.0)])));
    assert!(!combos::fits(&combo, &HashMap::from([("# to maximum life".into(), 200.0), ("resistance".into(), 69.0)])));
}

#[test]
fn listed_combinations_and_chances() {
    let folder = tempfile::tempdir().unwrap();
    let clock = Hands::new();
    let shop = market(folder.path(), common::refusing(), clock.clone());
    let mut book = Book::load(&shop.site.data, &shop.league).unwrap();

    let rows: Vec<&Combo> = book.combos.values().flatten().collect();
    assert!(!rows.is_empty());
    let mut unique = std::collections::HashSet::new();
    for c in &rows {
        assert!(category(&c.kind).is_some(), "unknown class {}", c.kind);
        for (k, _) in &c.needs {
            if !combos::is_total(k) && !combos::is_shown(k) {
                let sample = k.replace('#', "5");
                let have = combos::features(std::slice::from_ref(&sample), &HashMap::new(), &[]);
                assert_eq!(have.get(&combos::key_of(&sample)), Some(&5.0), "could not read back {k}");
            }
        }
        let id = Book::id(c);
        assert!(unique.insert(id), "duplicate combo {} in {}", c.name, c.kind);
    }

    let now = clock.now();
    let belts: HashMap<String, Combo> = book.combos["Belts"].iter().map(|c| (c.name.clone(), c.clone())).collect();
    book.set_price(&belts["life and three resistances"], now, Some(300.0), 10, None).unwrap();
    book.set_price(&belts["life and two resistances"], now - 8.0 * 24.0 * 3600.0, Some(30.0), 10, None).unwrap();
    assert_eq!(book.price(&belts["life and three resistances"], now), Some(300.0));
    assert_eq!(book.price(&belts["life and two resistances"], now), None);

    let belt = |cold: u32| {
        format!(
            "Item Class: Belts\nRarity: Rare\nName\nPlate Belt\n--------\nItem Level: 80\n--------\n+120 to maximum Life\n+40% to Fire Resistance\n+{cold}% to Cold Resistance"
        )
    };
    let short = combos::chance(&book, &parse(&belt(30)), None, 30.0, Some(300.0), now).unwrap();
    assert!(short.0.contains("one modifier short") && !short.1);
    assert!(combos::chance(&book, &parse(&belt(5)), None, 30.0, Some(300.0), now).is_none());
    let has = combos::chance(&book, &parse(&belt(60)), None, 30.0, Some(300.0), now).unwrap();
    assert!(has.1);
    assert!(combos::chance(&book, &parse(&(belt(30) + "\n--------\nCorrupted")), None, 30.0, Some(300.0), now).is_none());

    let mut cheap = vec![HashMap::from([("a".into(), 1.0), ("b".into(), 1.0)]); 5];
    cheap.extend(vec![HashMap::from([("c".into(), 1.0)]); 15]);
    let mut dear: Vec<HashMap<String, f64>> = (0..8).map(|n| HashMap::from([("b".into(), n as f64), ("c".into(), 5.0), ("a".into(), 1.0)])).collect();
    dear.extend(vec![HashMap::from([("a".into(), 1.0)]); 12]);
    let learned = combos::pairs(&cheap, &dear, 5);
    assert!(learned.iter().any(|(needs, _)| *needs == vec![("b".into(), 2.0), ("c".into(), 5.0)]));
    assert!(!learned.iter().any(|(needs, _)| {
        let keys: std::collections::HashSet<&str> = needs.iter().map(|(k, _)| k.as_str()).collect();
        keys == std::collections::HashSet::from(["a", "b"])
    }));
}

#[test]
fn blank_and_fractured_queries() {
    let shoes = parse(SHOES);
    let blank = price_item::blank_queries(&shoes).unwrap();
    assert_eq!(blank.len(), 2);
    let exact = &blank[0].1;
    let loose = &blank[1].1;
    assert_eq!(shoes.base, "Quickslip Shoes");
    assert_eq!(exact["type"], "Quickslip Shoes");
    fn kinds(q: &Value) -> &Value {
        &q["filters"]["type_filters"]["filters"]
    }
    assert_eq!(kinds(exact)["rarity"], json!({"option": "normal"}));
    assert_eq!(kinds(exact)["ilvl"], json!({"min": 82}));
    assert_eq!(kinds(exact)["quality"], json!({"min": 25}));
    assert_eq!(kinds(loose)["quality"], json!({"min": 21}));
    assert!(exact["filters"].get("equipment_filters").is_none());

    let two_sockets = parse(&SHOES.replace("S ", "S S "));
    assert!(price_item::blank_queries(&two_sockets).unwrap()[0].1["filters"].get("equipment_filters").is_some());

    let folder = tempfile::tempdir().unwrap();
    let clock = Hands::new();
    let wire = common::Fake::new(|url, _| {
        if url.contains("/data/stats") {
            return good(json!({"result": [
                {"id": "explicit", "entries": [{"id": "explicit.x", "text": "Adds # to # Lightning Damage"}]},
                {"id": "fractured", "entries": [{"id": "fractured.x", "text": "Adds # to # Lightning Damage"}]}
            ]}));
        }
        good(json!({}))
    });
    let mut shop = market(folder.path(), wire, clock);
    let locked = parse(LOCKED);
    let fq = price_item::fractured_queries(&mut shop, &locked).unwrap();
    assert_eq!(fq.len(), 2);
    for (_, q) in &fq {
        assert_eq!(q["stats"][0]["filters"], json!([{"id": "fractured.x", "value": {"min": 96.75}}]));
    }
    let mut corrupted = locked.clone();
    corrupted.corrupted = true;
    assert!(price_item::fractured_queries(&mut shop, &corrupted).unwrap().is_empty());
}

#[test]
fn suggestion_and_as_base() {
    assert_eq!(price_item::suggestion(&[1.0, 10.0, 12.0, 15.0]), Some(12.0));
    assert_eq!(price_item::suggestion(&[10.0, 11.0, 12.0]), Some(11.0));
    assert_eq!(price_item::suggestion(&[]), None);

    let folder = tempfile::tempdir().unwrap();
    let clock = Hands::new();
    let wire = selling(40, &[300.0, 330.0, 350.0, 380.0]);
    let mut shop = market(folder.path(), wire, clock);
    common::know(&shop, "ninja Test", json!({"divine": 300.0, "chaos": 15.0}), 0.0);
    let shoes = parse(SHOES);
    let got = price_item::as_base(&mut shop, &shoes).unwrap().unwrap();
    assert_eq!(got.typical, Some(330.0));
    assert_eq!(got.matches, Some(40));
}

#[test]
fn unique_uses() {
    let recipes =
        uses::read_recipes("\t[\"Adorned Coat\"] = {\n\t\t{ [\"name\"] = \"Runeforged Adorned Coat\" },\n\t\t{ [\"name\"] = \"Runemastered Adorned Coat\" },\n\t},\n");
    assert_eq!(recipes.get("Adorned Coat"), Some(&vec!["Runeforged Adorned Coat".into(), "Runemastered Adorned Coat".into()]));

    let tiers = uses::read_tiers(
        "Show # $type->uniques $tier->t1\n\tBaseType == \"Heavy Belt\" \"Sapphire Ring\"\nHide # $type->uniques $tier->t5\n\tBaseType == \"Iron Ring\"\n",
    );
    assert_eq!(tiers.get("Heavy Belt").map(String::as_str), Some("t1"));
    assert_eq!(tiers.get("Sapphire Ring").map(String::as_str), Some("t1"));
    assert!(!tiers.contains_key("Iron Ring"));

    let folder = tempfile::tempdir().unwrap();
    let clock = Hands::new();
    let mut shop = market(folder.path(), common::refusing(), clock);
    common::know(&shop, "ninja Test", json!({"divine": 300.0, "chaos": 15.0}), 0.0);
    common::know(&shop, "uniques Test", json!({"loreweave|ornate ringmail": [180.0, 20]}), 0.0);

    let mut finder = Uses::with_data(recipes, tiers, HashMap::from([("Runeforged Adorned Coat".into(), 400)]));
    let unid = parse("Item Class: Belts\nRarity: Unique\nHeavy Belt\n--------\nItem Level: 80\n--------\nUnidentified");
    let found = finder.of(&mut shop, &unid, None, false);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].tag, "good base");
    assert!(found[0].warning);

    let ring = parse("Item Class: Rings\nRarity: Unique\nVentor's Gamble\nGold Ring\n--------\nItem Level: 80\n--------\n+10 to Life");
    let found = finder.of(&mut shop, &ring, Some(1.0), false);
    assert!(found.iter().any(|u| u.tag == "Loreweave" && u.value == Some(3.0)));

    let special = parse(
        "Item Class: Boots\nRarity: Unique\nFast Boots\nRawhide Boots\n--------\nQuality: +25%\n--------\nSockets: S S\n--------\nItem Level: 80\n--------\nTwice Corrupted",
    );
    let found = finder.of(&mut shop, &special, Some(5.0), false);
    assert!(found.iter().any(|u| u.tag == "check price"
        && u.warning
        && u.says.contains("twice corrupted")
        && u.says.contains("25% quality")
        && u.says.contains("2 sockets")));
}
