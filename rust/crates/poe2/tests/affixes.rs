// SPDX-License-Identifier: AGPL-3.0-only
//! The parts of tests/test_stash_scan.py about the text of a listing, and about the name, tier and range of modifiers.
use poe2::{
    affixes::{self, Above, Part, Sent, Shown, Side, Style, bare_words, look, of_listing, rows},
    items::{Item, parse},
    public_tabs::text_of,
};
use serde_json::{Value, json};
use std::{collections::HashMap, fs, path::Path};

fn part(name: &str, tier: &str, ends: &[(i32, i32)]) -> Value {
    let ends: Vec<Value> = ends.iter().map(|(a, b)| json!({"min": a.to_string(), "max": b.to_string()})).collect();
    json!({"name": name, "tier": tier, "level": 9, "magnitudes": ends})
}

fn known(base: &str, class: &str) -> HashMap<String, String> {
    [(base.to_owned(), class.to_owned())].into()
}

fn gloves() -> String {
    let entry = json!({"listing": {"price": {"type": "~b/o", "amount": 2, "currency": "chaos"}, "stash": {"name": "19", "x": 10, "y": 0}},
        "item": {"name": "Phoenix Fingers", "typeLine": "Grim Gloves", "baseType": "Grim Gloves", "rarity": "Rare", "ilvl": 66, "w": 2, "h": 2,
            "frameType": 2, "properties": [{"name": "[EnergyShield|Energy Shield]", "values": [["88", 1]], "type": 18}],
            "explicitMods": [{"description": "+66 to maximum Life"}], "implicitMods": [{"description": "Immune to [Curse|Curses]"}]}});
    text_of(&entry, &known("Grim Gloves", "Gloves"))
}

fn bow() -> Value {
    json!({"rarity": "Rare", "name": "X", "typeLine": "Long Bow", "baseType": "Long Bow", "ilvl": 80, "properties": [
            {"name": "[Bow]", "values": [], "displayMode": 0}, {"name": "[Physical] Damage", "values": [["84-160", 1]], "displayMode": 0},
            {"name": "Lasts {0} Seconds", "values": [["4", 0]], "displayMode": 3}],
        "requirements": [{"name": "Level", "values": [["78", 0]]}, {"name": "[Dexterity|Dex]", "values": [["114", 1]]}],
        "explicitMods": [{"description": "+30 to Dexterity", "flags": {"fractured": true, "forgemarked": true}, "mods": [part("of F", "S1", &[(28, 30)])]},
            {"description": "+9 to Strength", "flags": {"desecrated": true}, "mods": [part("of G", "S2", &[(5, 9)])]}]})
}

fn written() -> String {
    text_of(&json!({"item": bow()}), &known("Long Bow", "Bows"))
}

fn text(style: Style, words: &str) -> (Style, Shown) {
    (style, Shown::Text(words.into()))
}

fn affixes_of(rows: &[(Style, Shown)]) -> Vec<&Part> {
    rows.iter().filter_map(|(_, shown)| if let Shown::Affix(part) = shown { Some(part) } else { None }).collect()
}

#[test]
fn a_listing_becomes_the_text_of_an_item() {
    let (copied, item) = (gloves(), parse(&gloves()));
    assert_eq!(
        (item.class, item.title, item.mods, item.note),
        ("Gloves".into(), "Phoenix Fingers, Grim Gloves".into(), vec!["+66 to maximum Life".to_owned()], "~b/o 2 chaos".into())
    );
    assert!(copied.contains("Energy Shield: 88"));
    let orb = text_of(
        &json!({"item": {"typeLine": "Regal Orb", "baseType": "Regal Orb", "frameType": 5, "stackSize": 3, "properties": []}, "listing": {"price": null}}),
        &HashMap::new(),
    );
    assert_eq!(orb, "Item Class: Stackable Currency\nRarity: Currency\nRegal Orb\n--------\nStack Size: 3");
}

#[test]
fn ranges_stand_behind_their_numbers() {
    let sent = of_listing(&json!({"explicitMods": [
            {"description": "Adds 5 to 9 [Physical|Physical] Damage", "mods": [part("Honed", "P6", &[(4, 6), (8, 11)])]},
            {"description": "60% increased Armour", "mods": [part("A", "P4", &[(10, 20)]), part("B", "P2", &[(35, 45)])]},
            {"description": "35% reduced Requirements", "mods": [part("of C", "S1", &[(-35, -35)])]},
            {"description": "20% more for 4 seconds", "mods": [part("D", "P1", &[(15, 25)])]}, "plain text"],
        "desecratedMods": [{"description": "+5 to Spirit", "mods": [part("E", "P1", &[(3, 6)])]}]}));
    let shown = |line: &str| bare_words(&sent.lines[line].shown);
    assert_eq!(sent.lines.len(), 5);
    assert_eq!(shown("Adds 5 to 9 Physical Damage"), "Adds 5(4-6) to 9(8-11) Physical Damage");
    assert_eq!(shown("60% increased Armour"), "60(45-65)% increased Armour"); // added up for two modifiers in one line
    assert_eq!((shown("35% reduced Requirements"), shown("20% more for 4 seconds")), ("35% reduced Requirements".into(), "20(15-25)% more for 4 seconds".into()));
    assert_eq!(shown("+5 to Spirit (desecrated)"), "+5(3-6) to Spirit (desecrated)".replace(" (desecrated)", ""));
    assert!(sent.lines["Adds 5 to 9 Physical Damage"].shown.contains("\u{e000}Physical\u{e001}"));
    assert_eq!(sent.lines["60% increased Armour"].parts.iter().map(|p| (p.side, p.tier)).collect::<Vec<_>>(), [(Side::Prefix, 4), (Side::Prefix, 2)]);
}

#[test]
fn a_listing_is_shown_as_in_the_game() {
    let (copied, nowhere) = (written(), Path::new("no pob"));
    let item = parse(&copied);
    assert_eq!((&item.fractured[..], &item.mods[..]), (&["+30 to Dexterity".to_owned()][..], &["+30 to Dexterity".to_owned(), "+9 to Strength".to_owned()][..]));
    assert!(copied.contains("+9 to Strength (desecrated)"));
    let plain = of_listing(&bow());
    let drawn = rows(&copied, Some(&plain), nowhere);
    let values = |name: &str, values: &[(&str, u64)]| (Style::Property, Shown::Values(name.into(), values.iter().map(|(v, n)| (v.to_string(), *n)).collect()));
    for wanted in [
        values("\u{e000}Physical\u{e001} Damage", &[("84-160", 1)]),
        values("Lasts 4 Seconds", &[]),
        values("Requires", &[("Level 78", 0), ("114 \u{e000}Dex\u{e001}", 1)]),
        text(Style::Fractured, "+30(28-30) to Dexterity"),
        text(Style::Desecrated, "+9(5-9) to Strength"),
    ] {
        assert!(drawn.contains(&wanted), "{wanted:?} is not in {drawn:?}");
    }
    let mut more = bow();
    let extra = json!({"frameTypeId": "RunicUnique", "mutated": true, "flavourText": ["One, \r", "two"], "grantedSkills": [{"name": "Grants Skill", "values": [["Level 18 [Warmth]", 25]]}]});
    more.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    let sent = of_listing(&more);
    let told = rows(&copied, Some(&sent), nowhere);
    assert!(told.contains(&text(Style::Skill, "Grants Skill: \u{e000}Level 18 Warmth\u{e001}")));
    assert_eq!(told[told.len() - 2..], [text(Style::Flavour, "One,"), text(Style::Flavour, "two")]);
    // the frame follows the kind of the item, runeforged, and its sign
    let foil = Sent { above: Above { frame: "Relic".into(), ..Above::default() }, ..Sent::default() };
    let frames = [
        look(&item, &told, Some(&sent)),
        look(&item, &drawn, Some(&plain)),
        look(&Item { title: "X, Runeforged Bow".into(), ..item.clone() }, &[], None),
        look(&item, &[], Some(&foil)),
    ];
    assert_eq!(
        frames.map(|f| (f.rarity, f.runic, f.sign)),
        [("Rare", true, "mutated"), ("Rare", false, "desecrated"), ("Rare", true, ""), ("Foil", false, "")].map(|(a, b, c)| (a.into(), b, c.into()))
    );
}

#[test]
fn the_tier_of_a_modifier() {
    let pob = tempfile::tempdir().unwrap();
    fs::create_dir(pob.path().join("Data")).unwrap();
    let line = |n: u32, name: &str, low: u32, high: u32, level: u32| {
        format!(
            "[\"L{n}\"] = {{ type = \"Prefix\", affix = \"{name}\", \"+({low}-{high}) to maximum Life\", statOrder = {{ 1 }}, level = {level}, group = \"Life\", weightKey = {{ \"gloves\", \"default\", }}, weightVal = {{ 1, 0 }}, x\n"
        )
    };
    fs::write(pob.path().join("Data").join("ModItem.lua"), [line(1, "Low", 10, 19, 1), line(2, "Mid", 60, 69, 24), line(3, "Top", 70, 90, 50)].concat()).unwrap();
    // without the site it comes from the value, and says so
    let copied = gloves();
    let guessed = rows(&copied, None, pob.path());
    assert_eq!(affixes_of(&guessed).iter().map(|p| (p.name.as_str(), p.tier, p.of, p.guess)).collect::<Vec<_>>(), [("Mid", 2, Some(3), true)]);
    assert!(guessed.contains(&text(Style::Mod, "+66(60-69) to maximum Life")) && guessed.contains(&text(Style::Implicit, "Immune to Curses")));
    // the detailed text of the game is exact
    let game = "Item Class: Gloves\nRarity: Rare\nX\nGrim Gloves\n--------\nItem Level: 66\n--------\n{ Prefix Modifier \"Top\" (Tier: 1) \u{2014} Life }\n+80(70-90) to maximum Life";
    let told = rows(game, None, pob.path());
    assert_eq!(affixes_of(&told).iter().map(|p| (p.name.as_str(), p.tier, p.of, p.guess)).collect::<Vec<_>>(), [("Top", 1, Some(3), false)]);
    assert_eq!(told.last(), Some(&text(Style::Mod, "+80(70-90) to maximum Life")));
    // and one by one, to learn from
    let kept = json!(affixes::structured(game, None, pob.path()));
    assert_eq!(
        kept,
        json!([{"kind": "explicit", "line": "+80(70-90) to maximum Life", "parts": [{"side": "Prefix", "name": "Top", "tier": 1, "level": null, "of": 3}]}])
    );
}
