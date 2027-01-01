// SPDX-License-Identifier: AGPL-3.0-only
//! How the text of an item is read, which every other test takes for granted.
use exilekit::items::{bare, is_item, parse, read_items};
use std::fs;

#[test]
fn equal_items_side_by_side_are_two_when_their_size_is_known() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("scan.txt");
    let count = |size: &str| {
        fs::write(&path, [10, 11].map(|row| format!("===== tab {row},4{size} =====\nRarity: Normal\nRuby Charm\n")).concat()).unwrap();
        read_items(&path).unwrap().len()
    };
    assert_eq!([count(""), count(" 1x1")], [1, 2]);
}

#[test]
fn stacks_marked_items_and_other_text() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("scan.txt");
    assert!(read_items(&path).unwrap().is_empty()); // a file that is not there
    let orb = "Item Class: Stackable Currency\nRarity: Currency\nChaos Orb\n--------\nStack Size: 3/20";
    fs::write(&path, format!("\u{feff}===== a 0,0 =====\r\n{orb}\r\n===== a 0,1 =====\n{orb}\n===== a 0,1 =====\n{orb}\n===== gone 5,5 =====\n{orb}\n===== a 9,9 =====\nnothing\n=====\nRarity: Rare\nX\n")).unwrap();
    let found = read_items(&path).unwrap();
    assert_eq!((found.len(), found[0].as_str(), found[2].as_str()), (3, orb, "Rarity: Rare\nX")); // each cell of a stackable is its own stack
}

#[test]
fn an_exceptional_base() {
    let shoes =
        parse("Item Class: Boots\nRarity: Normal\nExceptional Quickslip Shoes\n--------\nQuality: +25% (augmented)\n--------\nSockets: S \n--------\nItem Level: 82");
    assert_eq!((shoes.base.as_str(), shoes.title.as_str()), ("Quickslip Shoes", "Exceptional Quickslip Shoes"));
    assert_eq!((shoes.ilvl, shoes.quality, shoes.sockets, shoes.stack), (82, 25, 1, 1));
}

#[test]
fn a_fractured_modifier_and_the_price_note() {
    let text = "Item Class: Bows\nRarity: Rare\nHorror Mark\nGemini Bow\n--------\nItem Level: 81\n--------\n{ Fractured Prefix Modifier \"Vapourising\" (Tier: 1) }\n\
                Adds 8(1-12) to 207(202-234) Lightning Damage\n{ Suffix Modifier \"of the Panther\" (Tier: 4) }\n+22(21-24) to Dexterity\n--------\nNote: ~price 2 chaos";
    let locked = parse(text);
    assert_eq!(locked.fractured, ["Adds 8 to 207 Lightning Damage"]);
    assert_eq!(locked.mods, ["Adds 8 to 207 Lightning Damage", "+22 to Dexterity"]);
    assert_eq!(
        (locked.note.as_str(), locked.name.as_str(), locked.base.as_str(), locked.title.as_str()),
        ("~price 2 chaos", "Horror Mark", "Gemini Bow", "Horror Mark, Gemini Bow")
    );
    assert!(!bare(text).contains("Note:") && bare(text).ends_with("Dexterity"));
}

#[test]
fn what_is_no_explicit_modifier() {
    let item = parse(
        "Item Class: Body Armours\r\nRarity: Rare\r\nX\r\nY\r\n--------\r\nEvasion Rating: 1,204\r\n--------\r\nRequires: Level 60\r\n--------\r\nItem Level: 80\r\n--------\r\n+5 to Spirit (rune)\r\n\
                      +10% to Fire Resistance (implicit)\r\n--------\r\n+30 to Dexterity (fractured)\r\n+9 to Strength (desecrated)\r\nWords \u{2014} Unscalable Value\r\n--------\r\nTwice Corrupted",
    );
    assert_eq!(item.mods, ["+30 to Dexterity", "+9 to Strength", "Words"]);
    assert_eq!(item.fractured, ["+30 to Dexterity"]);
    assert!(item.corrupted && item.twice && item.evasion && !item.unidentified);
    assert!(parse("Item Class: Jewels\nRarity: Unique\nRuby\n--------\nUnidentified (Tier 3)").unidentified);
    assert!(is_item("Rarity: Rare") && !is_item("hello") && parse("").name == "?");
}

#[test]
fn a_missing_class_is_no_part_of_the_name() {
    let item = parse("Item Class: \nRarity: Magic\nTough Waystone (Tier 15) of Flames\n--------\nItem Level: 81");
    assert_eq!((item.class.as_str(), item.rarity.as_str(), item.title.as_str()), ("", "Magic", "Tough Waystone (Tier 15) of Flames"));
    let sent = serde_json::json!({"item": {"baseType": "Waystone (Tier 15)", "typeLine": "Tough Waystone (Tier 15) of Flames", "rarity": "Magic", "ilvl": 81}});
    assert_eq!(parse(&exilekit::public_tabs::text_of(&sent, &Default::default())).class, "Waystones");
}
