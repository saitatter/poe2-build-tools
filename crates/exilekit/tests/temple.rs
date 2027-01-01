// SPDX-License-Identifier: AGPL-3.0-only
use exilekit::temple::{
    Board, DOOR, ENTRY, KINDS, Room, Stat, Tile, cell_by_name, cell_name,
    medal::{MEDALLIONS, Medallion, plan_all},
    plan::{Goal, Judge, Wishes, dream, place_hand},
};
use serde_json::json;

fn at(name: &str) -> usize {
    cell_by_name(name).unwrap()
}

fn board(value: serde_json::Value) -> Board {
    Board::from_json(&value).unwrap()
}

fn tier(b: &Board, cell: &str, most: u8) -> u8 {
    b.tiers(most)[at(cell)]
}

#[test]
fn the_table_of_rooms_is_in_the_order_of_their_numbers() {
    for (i, kind) in KINDS.iter().enumerate() {
        assert_eq!(kind.room as usize, i, "{}", kind.name);
        assert_eq!(Room::by_id(kind.id), Some(kind.room));
    }
    assert_eq!((cell_name(ENTRY), cell_name(DOOR)), ("E9".into(), "E1".into()));
}

#[test]
fn neighbours_raise_the_tier() {
    let b = board(json!({"E8": "path", "D8": "alchemy", "D7": "thaumaturge", "C8": "thaumaturge"}));
    assert_eq!(tier(&b, "D8", 3), 3, "two Thaumaturges");
    let b = board(json!({"E8": "garrison", "D8": "commander", "F8": "armoury"}));
    assert_eq!((tier(&b, "E8", 3), tier(&b, "D8", 3)), (3, 1), "a Commander needs two Garrisons for tier 2");
    let b = board(json!({"E8": "path", "E7": {"room": "smithy", "tier": 4}}));
    assert_eq!(tier(&b, "E7", 3), 4, "the tier that the game shows is kept");
}

#[test]
fn power_runs_along_paths_only_and_ends() {
    let mut cells = json!({"E8": "path", "E7": "path", "E6": "path", "E5": "path", "D9": "generator", "D7": "smithy", "D5": "golem"});
    let b = board(cells.clone());
    // Generator tier 1 reaches 3 cells, the room included: Bronzeworks lie behind E9, E8 and E7.
    assert_eq!((tier(&b, "D7", 3), tier(&b, "D5", 3)), (1, 1));
    cells["D8"] = json!("sacrificial");
    let b = board(cells);
    assert_eq!(tier(&b, "D9", 3), 2);
    assert_eq!((tier(&b, "D7", 3), tier(&b, "D5", 3)), (2, 1), "tier 2 reaches one cell more");
}

#[test]
fn a_garrison_changes_beside_a_spymaster_or_a_lab() {
    let b = Board::default();
    let b = b.with(at("E8"), Tile::new(Room::Garrison)).with(at("E7"), Tile::new(Room::Spymaster));
    assert_eq!(b[at("E8")].unwrap().room, Room::Legion);
    assert_eq!(tier(&b, "E8", 3), 2);
    let b = Board::default().with(at("E8"), Tile::new(Room::Synthflesh)).with(at("E7"), Tile::new(Room::Garrison));
    assert_eq!(b[at("E7")].unwrap().room, Room::Transcendent);
}

#[test]
fn the_fourth_room_of_a_kind_gives_half() {
    let cells = |n: usize| {
        let mut v = json!({"E8": "path", "E7": "path"});
        for name in ["D9", "F9", "D8", "F8", "D7"].iter().take(n) {
            v[name] = json!("vault");
        }
        board(v).yields(3).of(Stat::Rarity)
    };
    assert_eq!((cells(3), cells(4), cells(5)), (75.0, 87.0, 93.0));
}

#[test]
fn boosts_strengthen_their_own_rooms_only() {
    let b = board(json!({"E8": "path", "D8": "vault", "D9": "thaumaturge", "F8": "smithy"}));
    let y = b.yields(3);
    assert!((y.of(Stat::Rarity) - 27.0).abs() < 0.01, "25 percent more by 8 percent");
    assert_eq!(y.of(Stat::ChestRarity), 15.0);
}

#[test]
fn rooms_without_a_way_give_nothing() {
    let b = board(json!({"A1": "vault"}));
    assert_eq!(b.yields(3).of(Stat::Rarity), 0.0);
}

#[test]
fn cards_go_only_where_the_game_takes_them() {
    let b = board(json!({"E8": "path", "D8": "smithy"}));
    let steps = b.steps();
    let no = |cell: &str, tile: Tile| b.refuses(at(cell), tile, &steps).is_some();
    assert!(no("E8", Tile::new(Room::Vault)), "taken");
    assert!(no("A1", Tile::new(Room::Vault)), "no way there");
    assert!(no("C8", Tile::new(Room::Vault)), "a Smithy does not lead to a Vault");
    assert!(!no("C8", Tile::new(Room::Golem)), "but to Golem Works");
    assert!(no("C8", Tile::path(15)), "a path starts at a path");
    assert!(no("E7", Tile::path(3)), "no side towards E8");
    assert!(!no("E7", Tile::path(5)));
    assert!(no("E7", Tile::new(Room::Legion)));
    let lost = board(json!({"E8": {"room": "path", "rebuilt": true}}));
    let steps = lost.steps();
    assert!(lost.refuses(at("E7"), Tile::path(15), &steps).is_some());
    assert!(lost.refuses(at("E7"), Tile::new(Room::Vault), &steps).is_none());
}

#[test]
fn a_side_branch_makes_the_walk_longer() {
    let line = board(json!({"E8": "path", "E7": "vault", "D8": "path"}));
    assert_eq!(line.route(), 2, "an empty path needs no visit");
    let fork = board(json!({"E8": "path", "E7": "vault", "D8": "vault"}));
    assert_eq!(fork.route(), 4);
}

#[test]
fn a_hand_is_placed_in_an_order_that_the_game_takes() {
    let wishes = Wishes::default();
    let hand = [Tile::new(Room::Thaumaturge), Tile::new(Room::Alchemy), Tile::path(5), Tile::new(Room::Thaumaturge), Tile::new(Room::Vault), Tile::new(Room::Access)];
    let start = Board::default();
    let plan = place_hand(&start, &hand, &Judge::new(wishes, None));
    let mut b = start;
    for m in &plan.moves {
        assert_eq!(b.refuses(m.cell, m.tile, &b.steps()), None, "{m:?}");
        b = b.with(m.cell, m.tile);
    }
    assert_eq!(b, plan.board);
    assert_eq!(plan.unused, [5], "the restricted card is left to the player");
    let alchemy = (0..81).find(|c| b[*c].is_some_and(|t| t.room == Room::Alchemy)).unwrap();
    assert_eq!(b.tiers(3)[alchemy], 3, "both Thaumaturges beside the Alchemy Lab");
}

#[test]
fn a_dream_is_legal_reachable_and_better_for_its_own_goal() {
    let of = |goal| Wishes { goal, ..Wishes::default() };
    let (loot, xp) = (dream(&Board::default(), 14, of(Goal::Loot)), dream(&Board::default(), 14, of(Goal::Experience)));
    for b in [&loot, &xp] {
        assert_eq!(b.steps().iter().flatten().count(), b.0.iter().flatten().count());
    }
    assert!(loot.yields(3).of(Stat::Rarity) > xp.yields(3).of(Stat::Rarity));
    assert!(xp.yields(3).of(Stat::Experience) > loot.yields(3).of(Stat::Experience));
    assert!(dream(&Board::default(), 14, of(Goal::Atziri)).reaches_atziri());
}

#[test]
fn a_board_survives_being_saved() {
    let b = board(json!({"E8": "path 5", "D8": {"room": "smithy", "tier": 3}, "E7": {"room": "path", "exits": 6, "rebuilt": true}}));
    assert_eq!(Board::from_json(&b.to_json()).unwrap(), b);
    assert!(Board::from_json(&json!({"J1": "path"})).is_err());
    assert!(Board::from_json(&json!({"A1": "castle"})).unwrap_err().contains("smithy"));
}

#[test]
fn nothing_is_planned_on_a_cell_that_was_not_read() {
    let hand = [Tile::new(Room::Vault)];
    let free = |closed: &[usize]| place_hand(&Board::default(), &hand, &Judge::new(Wishes::default(), None).closed(closed)).moves.first().map(|m| m.cell);
    let first = free(&[]).unwrap();
    let second = free(&[first]).unwrap();
    assert_ne!(first, second);
    assert_eq!(free(&[at("E8"), at("D9"), at("F9")]), None);
}

/// A temple of the user on 2027-01-01 while it was open, and after the run without the rooms that the game took. What it gives is
/// compared with the list "Temple Mods" of the game.
#[test]
fn two_real_temples_give_what_the_game_says() {
    let open = json!({"D1": "transcendent", "E1": "synthflesh", "F1": "transcendent", "C2": "transcendent", "D2": "synthflesh", "E2": {"room": "transcendent", "tier": 3}, "H2": "architect", "C3": "path 7", "D3": "armoury", "E3": {"room": "garrison", "tier": 2}, "C4": "thaumaturge", "D4": {"room": "thaumaturge", "tier": 2}, "E4": {"room": "surgeon", "tier": 3}, "B5": "golem", "C5": "path 15", "D5": "path 15", "E5": {"room": "synthflesh", "tier": 3}, "F5": {"room": "transcendent", "tier": 3}, "G5": {"room": "smithy", "tier": 2}, "A6": "synthflesh", "B6": "path 11", "C6": "path 15", "D6": "path 15", "E6": "path 15", "F6": "path 11", "G6": "path 13", "C7": "armoury", "D7": "generator", "E7": "path 15", "F7": "path 10", "G7": "generator", "D8": "generator", "E8": "path 15", "E9": "path 15"});
    let mut after = open.clone();
    ["A6", "C7", "D4", "D5", "E3"].iter().for_each(|cell| drop(after.as_object_mut().unwrap().remove(*cell)));
    let says = |cells: serde_json::Value, wanted: &[(Stat, f32)]| {
        let b = board(cells);
        for stat in Stat::ALL.into_iter().filter(|s| !matches!(s, Stat::GolemBoost | Stat::SpyBoost | Stat::ThaumaturgeBoost)) {
            let game = wanted.iter().find(|(s, _)| *s == stat).map_or(0.0, |(_, v)| *v);
            assert_eq!(b.yields(3).of(stat), game, "{}", stat.label());
        }
        let tiers = b.tiers(3);
        assert!((0..81).all(|c| b[c].is_none_or(|t| t.tier == tiers[c])), "no room is thought higher than the game shows it");
    };
    let both = [(Stat::Magic, 113.0), (Stat::UniquePower, 30.0), (Stat::ConstructPower, 30.0), (Stat::ChestRarity, 32.0)];
    says(open, &[&both[..], &[(Stat::Experience, 55.0), (Stat::Packs, 12.0), (Stat::HumanoidPower, 20.0), (Stat::NormalPower, 10.0)]].concat());
    says(after, &[&both[..], &[(Stat::Experience, 50.0), (Stat::HumanoidPower, 10.0)]].concat());
}

#[test]
fn medallions_go_where_they_help_most_and_wait_otherwise() {
    let b = board(json!({"E8": "path", "E7": "path", "D8": "alchemy", "F8": "synthflesh", "D7": "vault", "F7": {"room": "commander", "tier": 3}}));
    let advise = |medals: &[Medallion]| plan_all(&b, &[], medals, Wishes::default(), None, &[]).advice;
    // rarity is worth the most, a room at its last tier is left alone, and the second one takes another room
    let raised = advise(&[Medallion::Tier, Medallion::Tier]);
    assert_eq!((raised[0].cell, raised[0].now), (Some(at("D8")), true), "{raised:?}");
    assert_ne!(raised[1].cell, Some(at("D8")));
    assert_ne!(raised[1].cell, Some(at("F7")));
    // kept is what the temple would miss most
    assert_eq!(advise(&[Medallion::Keep])[0].cell, Some(at("D7")));
    // a room that fits goes on a free cell, one without any use waits
    let added = advise(&[Medallion::Add(Room::Vault)]);
    assert!(added[0].now && b[added[0].cell.unwrap()].is_none(), "{added:?}");
    let empty = plan_all(&Board::default(), &[], &[Medallion::Tier, Medallion::Keep, Medallion::MoreReward], Wishes::default(), None, &[]).advice;
    assert!(empty.len() == 3 && empty.iter().all(|a| !a.now && a.cell.is_none()), "{empty:?}");
}

#[test]
fn medallions_keep_their_names() {
    for (medal, ..) in MEDALLIONS {
        let medal = if let Medallion::Add(_) = medal { Medallion::Add(Room::Golem) } else { medal };
        assert_eq!(Medallion::from_json(&medal.to_json()), Ok(medal));
    }
    assert!(Medallion::from_json(&json!("add nothing")).is_err() && Medallion::from_json(&json!("add")).is_err());
}
