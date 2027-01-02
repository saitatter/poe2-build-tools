// SPDX-License-Identifier: AGPL-3.0-only
//! The part of the test suite about the choices of a remnant, as Windows reads them. Reading the picture is not ported yet.
mod common;
use common::{Fake, Hands, good, know, market, refusing};
use exilekit::{
    remnants::{Line, choices, gaps, gem_of, gem_price, is_tall, join_lines, known_price, line_of, picture_address, ratio},
    trade::asking,
};
use serde_json::json;
use std::collections::BTreeMap;

fn have() -> BTreeMap<String, f64> {
    [
        ("gemcutter's prism", 5.0),
        ("gemcutters-prism", 5.0),
        ("glassblower's bauble", 3.0),
        ("lesser jeweller's orb", 0.05),
        ("greater jeweller's orb", 9.0),
        ("orb of transmutation", 0.3),
        ("uncut spirit gem (level 17)", 12.0),
        ("uncut spirit gem (level 18)", 11.0),
        ("uncut spirit gem (level 19)", 70.0),
        ("uncut spirit gem (level 20)", 900.0),
    ]
    .map(|(name, value)| (name.into(), value))
    .into()
}

fn lines(read: &[(f64, f64, &str)]) -> Vec<Line> {
    read.iter().map(|&(top, right, text)| Line { top, right, text: text.into(), tall: false }).collect()
}

const SEEN: [(f64, f64, &str); 10] = [
    (229.0, 715.0, "2x Gemcutter's Prism"),
    (292.0, 714.0, "x Glassblower's Bauble"),
    (355.0, 716.0, "IX Lesser Jeweller's Orb"),
    (418.0, 715.0, "Uncut Spirit Gem"),
    (440.0, 715.0, ".."),
    (481.0, 714.0, "2x Orbof Transmutatjon"),
    (530.0, 715.0, "3x Something New"),
    (900.0, 715.0, "Far Below"),
    (229.0, 180.0, "2x Gemcutter's Prism"),
    (410.0, 640.0, "Orb of Transmutation"),
];

#[test]
fn words_that_are_alike() {
    for (a, b, same) in
        [("orboftransmutatjon", "orboftransmutation", 0.944444), ("vbrisiumpile", "verisiumpile", 0.916667), ("abcd", "bcde", 0.75), ("private", "privatize", 0.875)]
    {
        assert!((ratio(a, b) - same).abs() < 1e-6); // as difflib of Python says
    }
}

#[test]
fn the_choices_are_found_by_their_right_edge() {
    let rows = choices(&lines(&SEEN), &have(), 1440.0);
    assert_eq!(
        rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
        ["Gemcutter's Prism", "Glassblower's Bauble", "Lesser Jeweller's Orb", "Uncut Spirit Gem (Level 17-19)", "Orb of Transmutation", "Something New"]
    );
    // a stack is priced whole, one with an unread number each
    assert_eq!(
        rows.iter().map(|r| (r.count, r.low)).collect::<Vec<_>>(),
        [(Some(2), Some(10.0)), (None, Some(3.0)), (Some(1), Some(0.05)), (Some(1), Some(11.0)), (Some(2), Some(0.6)), (Some(3), None)]
    );
    assert_eq!(rows[3].high, Some(70.0));
    assert_eq!(known_price("Uncut Spirit Gem (Level 20)", &have()).unwrap().range, Some((900.0, 900.0)));
}

#[test]
fn a_list_without_a_single_price_is_still_a_list() {
    let skills = [
        (218.0, 714.0, "Skill Level 20: Conductive Runes"),
        (596.0, 715.0, "Vbrisium Pile"),
        (661.0, 714.0, "Support: Concussive Runes"),
        (162.0, 371.0, "Runeshape"),
        (1399.0, 579.0, "22"),
    ];
    assert_eq!(choices(&lines(&skills), &have(), 1440.0).iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), [skills[0].2, skills[1].2, skills[2].2]);
    assert!(choices(&lines(&[skills[0], skills[3], skills[4]]), &have(), 1440.0).is_empty());
    let apart = [(749.0, 449.0, "Skill:"), (751.0, 714.0, "Fragments Of The Past"), (812.0, 713.0, "Skill: Eternal March"), (875.0, 715.0, "Skill: Detonate Living")];
    assert_eq!(
        choices(&lines(&apart), &have(), 1440.0).iter().map(|r| (r.name.as_str(), r.top, r.edge)).collect::<Vec<_>>(),
        [("Skill: Fragments Of The Past", 751.0, 715.0), ("Skill: Eternal March", 812.0, 715.0), ("Skill: Detonate Living", 875.0, 715.0)]
    );
    // the name of one orb somewhere is no list, one with a number is
    assert!(
        choices(&lines(&SEEN[9..]), &have(), 1440.0).is_empty() && choices(&lines(&SEEN[..1]), &have(), 1440.0).len() == 1 && choices(&[], &have(), 1440.0).is_empty()
    );
    // also when a skill without a price stands above it
    let mixed = [(166.0, 715.0, "Skill Level 20: Conductive Runes"), (229.0, 715.0, "2x Gemcutter's Prism")];
    assert_eq!(choices(&lines(&mixed), &have(), 1440.0).len(), 2);

    // a full list of 6 Skill Level 20 rows above a single poe.ninja-priced rune at the bottom must keep all 7 rows
    let mut ninja = have();
    ninja.insert("saqawal's rune of memory".into(), 5.3);
    let runeshape = [
        (292.0, 715.0, "Skill Level 20: Rain of Blades"),
        (384.0, 714.0, "Skill Level 20: Wardbound Minions"),
        (476.0, 715.0, "Skill Level 20: Voltaic Barrier"),
        (568.0, 716.0, "Skill Level 20: Hollow Shell"),
        (660.0, 715.0, "Skill Level 20: Explosive Transmutation"),
        (752.0, 714.0, "Skill Level 20: Animus Splinters"),
        (844.0, 715.0, "1x Saqawal's Rune of Memory"),
    ];
    let found = choices(&lines(&runeshape), &ninja, 1440.0);
    assert_eq!(found.len(), 7, "all 6 skills + 1 rune must be detected: {found:?}");
    assert_eq!(found[0].name, "Skill Level 20: Rain of Blades");
    assert_eq!(found[6].low, Some(5.3));
}

#[test]
fn a_skill_or_support_is_a_gem_that_is_priced_by_name_and_level() {
    let gem = |name: &str, level| Some((name.to_owned(), level));
    assert_eq!(
        ["skill Level 20: Fragments Of The Past", "Support: Concussive Runes", "Verisium Pile"].map(gem_of),
        [gem("Fragments Of The Past", Some(20)), gem("Concussive Runes", None), None]
    );
    let home = tempfile::tempdir().unwrap();
    let asks = [7.0, 8.0, 8.0, 8.0, 9.0];
    let site = Fake::new(move |url, _| {
        if url.contains("/search/") {
            good(json!({"id": "q", "total": 50, "result": ["a"]}))
        } else {
            good(json!({"result": asks.map(|a| json!({"id": "a", "item": {"icon": "a.png"}, "listing": {"price": {"amount": a, "currency": "exalted"}}}))}))
        }
    });
    let mut shop = market(home.path(), site.clone(), Hands::new());
    know(&shop, "gem names", json!(["Fragments of the Past"]), 0.0);
    assert_eq!(gem_price(&mut shop, "Skill Level 20: Fragments Of The Past").unwrap(), (asking(&asks, 50), "a.png".into()));
    let query = site.query();
    assert_eq!((&query["type"], &query["filters"]["misc_filters"]["filters"]["gem_level"]), (&json!("Fragments of the Past"), &json!({"min": 20, "max": 20})));
    assert_eq!(gem_price(&mut shop, "Skill: Nothing Like It").unwrap(), (None, String::new()));
}

#[test]
fn other_choices_have_the_picture_of_the_site() {
    let home = tempfile::tempdir().unwrap();
    let mut one = market(home.path(), refusing(), Hands::new());
    know(&one, "static pictures", json!({"uncutskillgemlevel17": "/u.png", "verisium": "/v.png"}), 0.0);
    let found = ["Uncut Skill Gem (Level 17-19)", "Verisium Pile", "Unique Jewellery"].map(|name| picture_address(&mut one, name).unwrap());
    assert!(found[0].ends_with("/u.png") && found[1].starts_with("https://") && found[1].ends_with("/v.png") && found[2].is_empty());
}

#[test]
fn a_rune_beside_the_name_does_not_hide_a_gem() {
    // as read on the user's pictures of 2027-01-02: the last rune touches the long names
    let read = [
        (282.0, 715.0, "N Skill Level 20: Verisium Manifestations"),
        (332.0, 715.0, "ESkill Level 20: POWered by Verisium"),
        (395.0, 715.0, "i ESkill Level 20: Remnants of Kalguur"),
        (470.0, 714.0, "[I-mo Skill Level 20: Grim Pillars"),
        (597.0, 715.0, "Verisium Pile"),
        (661.0, 715.0, "Support: Scouring Flame"),
    ];
    let mut values = have();
    let gems = |rows: &[exilekit::remnants::Row]| rows.iter().filter_map(|r| gem_of(&r.name)).map(|(name, level)| (name.to_lowercase(), level)).collect::<Vec<_>>();
    let wanted = [
        ("verisium manifestations", Some(20)),
        ("powered by verisium", Some(20)),
        ("remnants of kalguur", Some(20)),
        ("grim pillars", Some(20)),
        ("scouring flame", None),
    ]
    .map(|(name, level)| (name.to_owned(), level));
    assert_eq!(gems(&choices(&lines(&read), &values, 1440.0)), wanted);
    // the list does not say how much is in a pile: the price is that of one, and it alone does not hide the gems around it
    values.insert("verisium".into(), 0.03);
    let rows = choices(&lines(&read), &values, 1440.0);
    assert_eq!(gems(&rows), wanted);
    assert_eq!((rows[4].name.as_str(), rows[4].count, rows[4].low), ("Verisium Pile", None, Some(0.03)));
    assert!(choices(&lines(&read[4..5]), &values, 1440.0).is_empty(), "one name alone is no list");
}

#[test]
fn another_picture_fills_in_what_the_first_one_missed() {
    let line = |top: f64, right: f64, text: &str| Line { top, right, text: text.into(), tall: false };
    let mut seen = vec![line(222.0, 660.0, "lx Swift"), line(348.0, 714.0, "lx Orb of Alchemy")];
    join_lines(&mut seen, vec![line(223.0, 714.0, "lx Swift Alloy"), line(285.0, 714.0, "lx Cyclonic Alloy"), line(348.0, 713.0, "lx 0rb of Alch")], 1440.0);
    let values = BTreeMap::from(["swift alloy", "cyclonic alloy", "orb of alchemy"].map(|name| (name.to_owned(), 1.0)));
    assert_eq!(choices(&seen, &values, 1440.0).iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Swift Alloy", "Cyclonic Alloy", "Orb of Alchemy"]);

    // rows 2 and 6 of a list of 7
    let round = |tops: &[f64]| gaps(&tops.iter().map(|top| (*top, false)).collect::<Vec<_>>(), 1440.0).iter().map(|t| t.round()).collect::<Vec<_>>();
    assert_eq!(round(&[222.0, 348.0, 411.0, 474.0, 600.0]), [285.0, 537.0]);
    assert!(round(&[222.0, 285.0, 348.0]).is_empty() && round(&[222.0]).is_empty() && round(&[222.0, 285.0, 500.0]).is_empty());
    assert_eq!(round(&[222.0, 348.0]), [285.0], "the middle one of three");
    assert!(round(&[292.0, 476.0]).is_empty(), "rows of two lines are 92 apart");
    // five choices with the name below the runes, then three with both on one line
    let mixed = [279.0, 387.0, 495.0, 603.0, 711.0, 769.0, 832.0, 895.0];
    assert!(round(&mixed).is_empty(), "{:?}", round(&mixed));
    assert_eq!(round(&[279.0, 387.0, 495.0, 603.0, 711.0, 769.0, 895.0]), [832.0]);
}

#[test]
fn a_mark_after_the_name_does_not_move_its_edge() {
    let word = |right: f64, text: &str| (537.0, right, text.to_owned());
    let line = line_of(&[word(540.0, "lx"), word(640.0, "Adaptive"), word(714.0, "Alloy"), word(737.0, "'")]).unwrap();
    assert_eq!((line.right, line.text.as_str()), (714.0, "lx Adaptive Alloy"));
    assert_eq!(line_of(&[word(540.0, "-")]), None);
}

#[test]
fn a_wrong_first_reading_does_not_hide_the_right_one() {
    // as read on pictures of the user's list: the frame as "l'" with the row, and a name cut off at its edge
    for wrong in [(285.0, 761.0, "lx Glassblower's Bauble l'"), (291.0, 720.0, "ily Glassb"), (285.0, 714.0, "lx Glassblower's Ba")] {
        let mut read = lines(&[(229.0, 715.0, "2x Gemcutter's Prism"), wrong, (355.0, 715.0, "lx Orb of Transmutation")]);
        join_lines(&mut read, lines(&[(229.0, 714.0, "2x Gemcutter's Prism"), (285.0, 714.0, "lx Glassblower's Bauble")]), 1440.0);
        let rows = choices(&read, &have(), 1440.0);
        assert_eq!(rows.iter().map(|r| r.low).collect::<Vec<_>>(), [Some(10.0), Some(3.0), Some(0.3)], "{wrong:?}: {rows:?}");
    }
}

#[test]
fn a_name_below_its_runes_is_one_row() {
    // two rows of two lines, then single ones; the third name was read a little high
    let rows = |tall: bool| [(268.0, tall), (376.0, tall), (430.0, false), (497.0, false), (560.0, false)];
    assert!(gaps(&rows(true), 1440.0).is_empty());
    assert!(gaps(&rows(false), 1440.0).is_empty(), "also when the runes were not seen");
    // one is missing before a row of two lines
    assert_eq!(gaps(&[(222.0, false), (285.0, false), (456.0, true)], 1440.0), [348.0]);

    let mut picture = image::RgbImage::from_pixel(790, 1440, image::Rgb([190, 180, 160]));
    for y in (425..466).step_by(4) {
        (78..121).for_each(|x| (0..2).for_each(|d| picture.put_pixel(x, y + d, image::Rgb([40, 30, 20]))));
    }
    assert!(is_tall(&picture, 268.0, 1440.0) && !is_tall(&picture, 434.0, 1440.0));
}
