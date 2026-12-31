// SPDX-License-Identifier: AGPL-3.0-only
//! tests/test_waystone.py
use poe2::waystone::{self, Choice, Known};
use regex::RegexBuilder;
use serde_json::json;

/// Whether the game would light up an item with these lines: every term is found, or not found after a !.
fn lit(words: &str, lines: &str) -> bool {
    let terms = regex::Regex::new(r#""([^"]*)"|(\S+)"#).unwrap();
    terms.captures_iter(words).all(|found| {
        let term = found.get(1).or(found.get(2)).unwrap().as_str();
        let (not, term) = term.strip_prefix('!').map_or((false, term), |rest| (true, rest));
        RegexBuilder::new(term).case_insensitive(true).build().unwrap().is_match(lines) != not
    })
}

fn one(id: &str, roll: u32) -> Vec<(String, u32)> {
    vec![(id.into(), roll)]
}

fn wants(id: &str, roll: u32) -> Choice {
    Choice { want: one(id, roll), ..Choice::default() }
}

const FIRE: &str = "MapMonsterDamageAsFire";

#[test]
fn each_piece_finds_its_own_modifier_only() {
    let known = Known::read();
    assert_eq!(known.mods.len(), 32);
    for own in &known.mods {
        let piece = &known.pieces[&own.id].alone;
        let found: Vec<_> = known.mods.iter().filter(|m| m.lines.iter().any(|l| l.to_lowercase().contains(piece))).map(|m| &m.id).collect();
        assert_eq!(found, [&own.id]);
        assert!(!known.yields.iter().map(String::as_str).chain(waystone::OTHER).any(|line| line.to_lowercase().contains(piece)), "{piece}");
    }
}

#[test]
fn a_least_roll_finds_only_that_modifier_from_that_roll_up() {
    let known = Known::read();
    for own in known.mods.iter().filter(|m| known.pieces[&m.id].behind.is_some()) {
        let words = waystone::search(&wants(&own.id, 15), &known);
        for other in &known.mods {
            for roll in [9, 14, 15, 16, 40, 100] {
                for written in [format!("{roll}%"), format!("{roll}(1-99)%")] {
                    let line = other.lines[0].replacen("#%", &written, 1);
                    assert_eq!(lit(&words, &line), other.id == own.id && roll >= 15, "{words} on {line}");
                }
            }
        }
    }
}

#[test]
fn numbers_are_exact() {
    let pattern = |text: String| RegexBuilder::new(&text).case_insensitive(true).build().unwrap();
    for least in 1..1000 {
        let found = pattern(format!("size.*{}%", waystone::at_least(least)));
        for value in [least - 1, least, least + 1, least + 9, least + 100, 9999, 9, 0] {
            assert_eq!(found.is_match(&format!("Pack Size: +{value}%")), value >= least, "{value} for {least}");
        }
    }
    for low in 0..17 {
        for high in low..17 {
            let exactly = pattern(format!("^{}$", waystone::among(low, high)));
            let found: Vec<u32> = (0..100).filter(|v| exactly.is_match(&v.to_string())).collect();
            assert_eq!(found, (low..=high).collect::<Vec<_>>());
        }
    }
}

#[test]
fn the_words() {
    let known = Known::read();
    let say = |choice: Choice| waystone::search(&choice, &known);
    let all = || waystone::RARITIES.map(String::from).to_vec();
    assert_eq!(say(Choice::default()), "");
    assert_eq!(say(Choice { rarity: all(), tier: Some((1, 16)), ..Choice::default() }), "");
    let both: Vec<_> = known.mods[..2].iter().map(|m| (m.id.clone(), 0)).collect();
    let [a, b] = [0, 1].map(|n| &known.pieces[&known.mods[n].id].alone);
    assert_eq!(say(Choice { want: both.clone(), ..Choice::default() }), format!("\"{a}|{b}\""));
    assert_eq!(say(Choice { want: both.clone(), all: true, ..Choice::default() }), format!("\"{a}\" \"{b}\""));
    assert_eq!(say(Choice { avoid: both, ..Choice::default() }), format!("\"!{a}|{b}\""));
    assert_eq!(
        say(Choice {
            rarity: vec!["magic".into(), "rare".into()],
            revives: Some((2, 6)),
            delirious: true,
            corrupted: Some(true),
            also: " x ".into(),
            ..Choice::default()
        }),
        r#""y: (m|r)" "le: [23456]" corr delir x"#
    );
    let pack = |least, tens| say(Choice { totals: vec![("pack_size".into(), least)], tens, ..Choice::default() });
    assert_eq!((pack(27, true).as_str(), pack(7, true).as_str()), (r#""ck size.*([2-9]\d|\d\d\d)%""#, ""));
}

fn good() -> Choice {
    Choice {
        tier: Some((14, 16)),
        revives: Some((0, 2)),
        rarity: vec!["rare".into()],
        corrupted: Some(true),
        totals: vec![("pack_size".into(), 25)],
        want: one(FIRE, 16),
        avoid: one("MapPlayerEnfeeble", 0),
        ..Choice::default()
    }
}

#[test]
fn a_whole_waystone() {
    let known = Known::read();
    let stone = "Item Class: Waystones\nRarity: Rare\nHorror Road\nWaystone (Tier 15)\nRevives Available: 2\nPack Size: +28%\nMonsters deal 17(15-19)% of Damage as Extra Fire\nCorrupted";
    assert!(lit(&waystone::search(&good(), &known), stone));
    for (what, choice) in [
        ("tier", Choice { tier: Some((1, 14)), ..good() }),
        ("revives", Choice { revives: Some((3, 6)), ..good() }),
        ("rarity", Choice { rarity: vec!["normal".into(), "magic".into()], ..good() }),
        ("corrupted", Choice { corrupted: Some(false), ..good() }),
        ("pack size", Choice { totals: vec![("pack_size".into(), 29)], ..good() }),
        ("roll", Choice { want: one(FIRE, 18), ..good() }),
        ("avoid", Choice { avoid: one(FIRE, 0), ..good() }),
    ] {
        assert!(!lit(&waystone::search(&choice, &known), stone), "{what}");
    }
}

#[test]
fn the_trade_site_is_asked_the_same() {
    let known = Known::read();
    let mut choice = Choice { delirious: true, want: [one("MapPlayerMaximumResists", 8), one("MapPlayerCooldownRecovery", 0)].concat(), ..good() };
    choice.totals.push(("item_quantity".into(), 5));
    let (query, missing) = waystone::trade(&choice, &known);
    assert_eq!(query["filters"]["map_filters"]["filters"], json!({"map_tier": {"min": 14, "max": 16}, "map_revives": {"min": 0, "max": 2}, "map_packsize": {"min": 25}}));
    assert_eq!(query["stats"].as_array().unwrap().iter().map(|g| g["type"].as_str().unwrap()).collect::<Vec<_>>(), ["count", "not", "and"]);
    assert_eq!(query["stats"][0]["filters"][0]["value"], json!({"max": -8}));
    assert_eq!(query["filters"]["misc_filters"]["filters"]["corrupted"]["option"], "true");
    assert!(missing.len() == 2 && missing.iter().any(|m| m == "Item Quantity"));
}
