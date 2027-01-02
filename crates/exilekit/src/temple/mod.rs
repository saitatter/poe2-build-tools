// SPDX-License-Identifier: AGPL-3.0-only
//! Atziri's Temple (the Vaal Temple): its rooms, what they do beside each other, and what a layout gives.
//!
//! Where the rules come from, read on 2027-01-01 for patch 1.0.1:
//! - tiers, effects, upgrades and conversions: the game's files as shown on <https://exiledb.com/tools/temple>;
//! - grid, links, placing and the weaker 4th copy of a room: players' tests, as in
//!   <https://github.com/HonorCodes/a-temple-solver> and the patch notes of 0.4.0c to 0.5.0.
pub mod medal;
pub mod plan;
pub mod sight;

use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const SIDE: usize = 9;
pub const CELLS: usize = SIDE * SIDE;
/// The cell beside the Foyer, where every way begins (E9), and the one beside Atziri's door (E1).
pub const ENTRY: usize = 76;
pub const DOOR: usize = 4;
pub const PATCH: &str = "1.0.1";

/// The sides of a cell as bits: to the row before, the next column, the next row, the column before.
/// The console shows the grid turned, so these are up right, down right, down left and up left.
pub const SIDES: [(u8, &str); 4] = [(1, "up right"), (2, "down right"), (4, "down left"), (8, "up left")];
pub const ALL_SIDES: u8 = 15;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Room {
    Path,
    Garrison,
    Commander,
    Armoury,
    Smithy,
    Generator,
    Spymaster,
    Legion,
    Synthflesh,
    Surgeon,
    Transcendent,
    Alchemy,
    Thaumaturge,
    Golem,
    Corruption,
    Sacrificial,
    Vault,
    Architect,
    Access,
    Currency,
    Gems,
    Augments,
    Tablets,
    Uniques,
    Extraction,
    Water,
    Mountain,
    Grass,
    Forest,
    Swamp,
    Desert,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Stat {
    Packs,
    Magic,
    Rare,
    RareMods,
    Rarity,
    Gold,
    ChestRarity,
    RareChests,
    Experience,
    NormalPower,
    RarePower,
    UniquePower,
    HumanoidPower,
    ConstructPower,
    GolemBoost,
    SpyBoost,
    ThaumaturgeBoost,
}
pub const STATS: usize = 17;

impl Stat {
    pub const ALL: [Stat; STATS] = [
        Stat::Packs,
        Stat::Magic,
        Stat::Rare,
        Stat::RareMods,
        Stat::Rarity,
        Stat::Gold,
        Stat::ChestRarity,
        Stat::RareChests,
        Stat::Experience,
        Stat::NormalPower,
        Stat::RarePower,
        Stat::UniquePower,
        Stat::HumanoidPower,
        Stat::ConstructPower,
        Stat::GolemBoost,
        Stat::SpyBoost,
        Stat::ThaumaturgeBoost,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Stat::Packs => "Monster packs",
            Stat::Magic => "Magic monsters",
            Stat::Rare => "Rare monsters",
            Stat::RareMods => "Rare monster modifiers",
            Stat::Rarity => "Item rarity from monsters",
            Stat::Gold => "Gold",
            Stat::ChestRarity => "Item rarity from chests",
            Stat::RareChests => "Rare chests",
            Stat::Experience => "Experience",
            Stat::NormalPower => "Normal monster effectiveness",
            Stat::RarePower => "Rare monster effectiveness",
            Stat::UniquePower => "Unique monster effectiveness",
            Stat::HumanoidPower => "Humanoid effectiveness",
            Stat::ConstructPower => "Construct effectiveness",
            Stat::GolemBoost => "Golem Works bonus",
            Stat::SpyBoost => "Spymaster bonus",
            Stat::ThaumaturgeBoost => "Thaumaturge bonus",
        }
    }
}

/// What is known of one kind of room. `tiers` starts at tier 1; an empty tier cannot occur.
pub struct Kind {
    pub room: Room,
    pub id: &'static str,
    pub name: &'static str,
    /// The name of its picture in the game's files.
    pub icon: &'static str,
    /// Rooms that it links to without a path between them.
    links: &'static [Room],
    /// Rooms beside it that raise its tier.
    raisers: &'static [Room],
    pub tiers: &'static [&'static [(Stat, f32)]],
}

const fn plain(room: Room, id: &'static str, name: &'static str, icon: &'static str) -> Kind {
    Kind { room, id, name, icon, links: &[], raisers: &[], tiers: &[&[]] }
}

use Room::*;
pub const KINDS: [Kind; 31] = [
    plain(Path, "path", "Path", ""),
    Kind {
        room: Garrison,
        id: "garrison",
        name: "Garrison",
        icon: "Garrison",
        links: &[Commander, Armoury, Spymaster, Synthflesh],
        raisers: &[Commander, Armoury],
        tiers: &[
            &[(Stat::Packs, 8.0)],
            &[(Stat::Packs, 12.0), (Stat::NormalPower, 10.0)],
            &[(Stat::Packs, 16.0), (Stat::NormalPower, 15.0)],
            &[(Stat::Packs, 20.0), (Stat::NormalPower, 18.0)],
        ],
    },
    Kind {
        room: Commander,
        id: "commander",
        name: "Commander's Chamber",
        icon: "Commander",
        links: &[Garrison, Transcendent],
        raisers: &[Garrison, Transcendent],
        tiers: &[&[(Stat::RarePower, 10.0)], &[(Stat::RarePower, 25.0)], &[(Stat::RarePower, 35.0)], &[(Stat::RarePower, 40.0)]],
    },
    Kind {
        room: Armoury,
        id: "armoury",
        name: "Armoury",
        icon: "Armoury",
        links: &[Garrison, Legion, Smithy, Alchemy],
        raisers: &[Smithy, Alchemy],
        tiers: &[&[(Stat::HumanoidPower, 10.0)], &[(Stat::HumanoidPower, 25.0)], &[(Stat::HumanoidPower, 35.0)], &[(Stat::HumanoidPower, 40.0)]],
    },
    Kind {
        room: Smithy,
        id: "smithy",
        name: "Bronzeworks",
        icon: "Smithy",
        links: &[Armoury, Golem],
        raisers: &[Golem],
        tiers: &[&[(Stat::ChestRarity, 15.0)], &[(Stat::ChestRarity, 30.0)], &[(Stat::ChestRarity, 45.0)], &[(Stat::ChestRarity, 50.0)]],
    },
    Kind {
        room: Generator,
        id: "generator",
        name: "Generator",
        icon: "Generator",
        links: &[Thaumaturge, Sacrificial],
        raisers: &[Thaumaturge, Sacrificial],
        tiers: &[&[(Stat::ConstructPower, 10.0)], &[(Stat::ConstructPower, 25.0)], &[(Stat::ConstructPower, 35.0)], &[(Stat::ConstructPower, 40.0)]],
    },
    Kind {
        room: Spymaster,
        id: "spymaster",
        name: "Spymaster",
        icon: "ViperSpymaster",
        links: &[Garrison, Legion],
        raisers: &[],
        tiers: &[&[(Stat::SpyBoost, 8.0)], &[(Stat::SpyBoost, 15.0)], &[(Stat::SpyBoost, 22.0)], &[(Stat::SpyBoost, 25.0)]],
    },
    Kind {
        room: Legion,
        id: "legion",
        name: "Legion Barracks",
        icon: "ViperLegionBarracks",
        links: &[Armoury, Spymaster, Synthflesh],
        raisers: &[Armoury],
        tiers: &[&[], &[(Stat::Rare, 25.0)], &[(Stat::Rare, 35.0)], &[(Stat::Rare, 40.0)]],
    },
    Kind {
        room: Synthflesh,
        id: "synthflesh",
        name: "Synthflesh Lab",
        icon: "Synthflesh",
        links: &[Garrison, Legion, Transcendent, Surgeon],
        raisers: &[Surgeon],
        tiers: &[&[(Stat::Experience, 10.0)], &[(Stat::Experience, 20.0)], &[(Stat::Experience, 30.0)], &[(Stat::Experience, 35.0)]],
    },
    Kind {
        room: Surgeon,
        id: "surgeon",
        name: "Flesh Surgeon",
        icon: "FleshSurgeon",
        links: &[Synthflesh],
        raisers: &[Synthflesh],
        tiers: &[&[(Stat::UniquePower, 10.0)], &[(Stat::UniquePower, 20.0)], &[(Stat::UniquePower, 30.0)], &[(Stat::UniquePower, 35.0)]],
    },
    Kind {
        room: Transcendent,
        id: "transcendent",
        name: "Transcendent Barracks",
        icon: "TranscendentBarracks",
        links: &[Synthflesh, Commander],
        raisers: &[],
        tiers: &[&[], &[(Stat::Magic, 25.0)], &[(Stat::Magic, 35.0)], &[(Stat::Magic, 40.0)]],
    },
    Kind {
        room: Alchemy,
        id: "alchemy",
        name: "Chamber of Souls",
        icon: "AlchemyLab",
        links: &[Armoury, Thaumaturge],
        raisers: &[Thaumaturge],
        tiers: &[&[(Stat::Rarity, 10.0)], &[(Stat::Rarity, 25.0)], &[(Stat::Rarity, 35.0), (Stat::Gold, 50.0)], &[(Stat::Rarity, 40.0), (Stat::Gold, 60.0)]],
    },
    Kind {
        room: Thaumaturge,
        id: "thaumaturge",
        name: "Thaumaturge",
        icon: "Thaumaturge",
        links: &[Alchemy, Corruption, Sacrificial, Generator],
        raisers: &[Sacrificial],
        tiers: &[&[(Stat::ThaumaturgeBoost, 8.0)], &[(Stat::ThaumaturgeBoost, 15.0)], &[(Stat::ThaumaturgeBoost, 22.0)], &[(Stat::ThaumaturgeBoost, 25.0)]],
    },
    Kind {
        room: Golem,
        id: "golem",
        name: "Golem Works",
        icon: "GolemWorks",
        links: &[Smithy],
        raisers: &[],
        tiers: &[&[(Stat::GolemBoost, 8.0)], &[(Stat::GolemBoost, 15.0)], &[(Stat::GolemBoost, 22.0)], &[(Stat::GolemBoost, 25.0)]],
    },
    Kind {
        room: Corruption,
        id: "corruption",
        name: "Corruption Chamber",
        icon: "Corruption",
        links: &[Thaumaturge, Sacrificial],
        raisers: &[Thaumaturge, Sacrificial],
        tiers: &[&[(Stat::RareMods, 10.0)], &[(Stat::RareMods, 25.0)], &[(Stat::RareMods, 35.0)], &[(Stat::RareMods, 40.0)]],
    },
    Kind {
        room: Sacrificial,
        id: "sacrificial",
        name: "Altar of Sacrifice",
        icon: "SacrificialChamber",
        links: &[Generator, Thaumaturge, Corruption],
        raisers: &[],
        tiers: &[&[(Stat::RareChests, 15.0)], &[(Stat::RareChests, 30.0)], &[(Stat::RareChests, 45.0)], &[(Stat::RareChests, 50.0)]],
    },
    Kind { room: Vault, id: "vault", name: "Treasure Vault", icon: "Vault", links: &[], raisers: &[], tiers: &[&[(Stat::Rarity, 25.0)]] },
    plain(Architect, "architect", "Architect's Chamber", "Architect"),
    plain(Access, "access", "Royal Access Chamber", "AccessChamber"),
    plain(Currency, "currency", "Currency Vault", "RewardCurrency"),
    plain(Gems, "gems", "Lineage Gems Vault", "RewardGem"),
    plain(Augments, "augments", "Augments Vault", "RewardSocketable"),
    plain(Tablets, "tablets", "Tablets Vault", "RewardTablet"),
    plain(Uniques, "uniques", "Uniques Vault", "RewardUnique"),
    plain(Extraction, "extraction", "Extraction Chamber", "RewardExtract"),
    plain(Water, "water", "Terraforming: Water", "BiomeWater"),
    plain(Mountain, "mountain", "Terraforming: Mountain", "BiomeMountain"),
    plain(Grass, "grass", "Terraforming: Grass", "BiomeGrass"),
    plain(Forest, "forest", "Terraforming: Forest", "BiomeForest"),
    plain(Swamp, "swamp", "Terraforming: Swamp", "BiomeSwamp"),
    plain(Desert, "desert", "Terraforming: Desert", "BiomeDesert"),
];

impl Room {
    pub fn kind(self) -> &'static Kind {
        &KINDS[self as usize]
    }

    pub fn by_id(id: &str) -> Option<Room> {
        let id = id.trim().to_lowercase();
        KINDS.iter().find(|k| k.id == id || k.name.to_lowercase() == id).map(|k| k.room)
    }

    /// Rooms of the restricted cards, which the Architect's defeat gives, and the Architect's own.
    pub fn special(self) -> bool {
        self as u8 >= Architect as u8
    }

    /// A card that an ordinary hand can hold.
    pub fn offered(self) -> bool {
        !self.special() && !matches!(self, Legion | Transcendent)
    }

    pub fn lowest(self) -> u8 {
        if matches!(self, Legion | Transcendent) { 2 } else { 1 }
    }

    pub fn links_to(self, other: Room) -> bool {
        self == Path || other == Path || self.special() || other.special() || self.kind().links.contains(&other) || other.kind().links.contains(&self)
    }

    /// Whether a Generator's power raises it.
    pub fn powered(self) -> bool {
        matches!(self, Smithy | Golem | Synthflesh | Transcendent)
    }

    /// The bonus that strengthens what this room gives.
    fn boosted_by(self) -> Option<Stat> {
        match self {
            Garrison | Commander | Armoury | Smithy | Legion => Some(Stat::GolemBoost),
            Generator | Synthflesh | Surgeon | Transcendent | Alchemy => Some(Stat::SpyBoost),
            Corruption | Vault | Sacrificial => Some(Stat::ThaumaturgeBoost),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Tile {
    pub room: Room,
    /// At least this tier: what the game showed, or the tier that its neighbours once gave.
    pub tier: u8,
    /// The open sides of a path.
    pub exits: u8,
    /// A path that the game left where a lost room was needed: nothing but rooms can be added beside it.
    pub rebuilt: bool,
}

impl Tile {
    pub fn new(room: Room) -> Self {
        Tile { room, tier: room.lowest(), exits: ALL_SIDES, rebuilt: false }
    }

    pub fn path(exits: u8) -> Self {
        Tile { exits, ..Tile::new(Path) }
    }

    pub fn to_json(self) -> Value {
        let mut entry = json!({"room": self.room.kind().id});
        if self.room == Path {
            entry["exits"] = json!(self.exits);
        }
        if self.tier > self.room.lowest() {
            entry["tier"] = json!(self.tier);
        }
        if self.rebuilt {
            entry["rebuilt"] = json!(true);
        }
        entry
    }
}

pub fn cell_name(cell: usize) -> String {
    format!("{}{}", (b'A' + (cell % SIDE) as u8) as char, cell / SIDE + 1)
}

pub fn cell_by_name(name: &str) -> Option<usize> {
    let bytes = name.trim().as_bytes();
    let [column, row] = bytes else { return None };
    let (column, row) = (column.to_ascii_uppercase().checked_sub(b'A')? as usize, row.checked_sub(b'1')? as usize);
    (column < SIDE && row < SIDE).then_some(row * SIDE + column)
}

/// The cells beside this one, each with the bit of the side that leads there.
pub fn beside(cell: usize) -> impl Iterator<Item = (usize, u8)> {
    let (row, column) = (cell / SIDE, cell % SIDE);
    [
        (row > 0).then(|| (cell - SIDE, 1)),
        (column + 1 < SIDE).then(|| (cell + 1, 2)),
        (row + 1 < SIDE).then(|| (cell + SIDE, 4)),
        (column > 0).then(|| (cell.wrapping_sub(1), 8)),
    ]
    .into_iter()
    .flatten()
}

pub fn opposite(side: u8) -> u8 {
    if side < 4 { side << 2 } else { side >> 2 }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Board(pub [Option<Tile>; CELLS]);

impl Default for Board {
    fn default() -> Self {
        let mut board = Board([None; CELLS]);
        board.0[ENTRY] = Some(Tile::new(Path));
        board
    }
}

impl std::ops::Index<usize> for Board {
    type Output = Option<Tile>;
    fn index(&self, cell: usize) -> &Option<Tile> {
        &self.0[cell]
    }
}

/// What a layout gives: the bonuses by [`Stat`], and the tier of every room.
#[derive(Debug, Clone)]
pub struct Yield {
    pub stats: [f32; STATS],
    pub tiers: [u8; CELLS],
}

impl Yield {
    pub fn of(&self, stat: Stat) -> f32 {
        self.stats[stat as usize]
    }
}

impl Board {
    /// Whether one can walk from a cell to the one beside it on `side`.
    pub fn linked(&self, cell: usize, next: usize, side: u8) -> bool {
        let (Some(a), Some(b)) = (self.0[cell], self.0[next]) else { return false };
        match (a.room, b.room) {
            (Generator, Path) => b.exits & opposite(side) != 0,
            (Path, Generator) => a.exits & side != 0,
            _ => a.room.links_to(b.room),
        }
    }

    /// The steps from the Foyer to every cell that can be reached.
    pub fn steps(&self) -> [Option<u8>; CELLS] {
        self.walk().0
    }

    /// The steps to every cell, the cell one comes from, and the order in which they were found.
    fn walk(&self) -> ([Option<u8>; CELLS], [u8; CELLS], Vec<u8>) {
        let (mut steps, mut from, mut order) = ([None; CELLS], [0u8; CELLS], Vec::with_capacity(CELLS));
        if self.0[ENTRY].is_none() {
            return (steps, from, order);
        }
        steps[ENTRY] = Some(0);
        order.push(ENTRY as u8);
        let mut at = 0;
        while at < order.len() {
            let cell = order[at] as usize;
            at += 1;
            for (next, side) in beside(cell) {
                if steps[next].is_none() && self.linked(cell, next, side) {
                    steps[next] = steps[cell].map(|n: u8| n + 1);
                    from[next] = cell as u8;
                    order.push(next as u8);
                }
            }
        }
        (steps, from, order)
    }

    /// The length of a walk from the Foyer through every room, without the way back from the last one.
    /// A side branch counts twice, so a layout that can be cleared in one go has the shortest walk.
    pub fn route(&self) -> u32 {
        let (steps, from, order) = self.walk();
        let mut wanted = [false; CELLS];
        let (mut edges, mut deepest) = (0u32, 0u32);
        for &cell in order.iter().rev() {
            let cell = cell as usize;
            if self.0[cell].is_some_and(|t| t.room != Path) {
                wanted[cell] = true;
                deepest = deepest.max(u32::from(steps[cell].unwrap_or(0)));
            }
            if wanted[cell] && cell != ENTRY {
                wanted[from[cell] as usize] = true;
                edges += 1;
            }
        }
        2 * edges - deepest
    }

    fn count_beside(&self, cell: usize, rooms: &[Room]) -> usize {
        beside(cell).filter(|(next, _)| self.0[*next].is_some_and(|t| rooms.contains(&t.room))).count()
    }

    fn has_beside(&self, cell: usize, room: Room) -> bool {
        self.count_beside(cell, &[room]) > 0
    }

    /// How many Generators power each cell. Power reaches 2 cells farther than the Generator's tier along paths, 5 at most, and the
    /// powered room is the last of them.
    pub fn power(&self, tiers: &[u8; CELLS]) -> [u8; CELLS] {
        let mut out = [0; CELLS];
        for start in (0..CELLS).filter(|c| self.0[*c].is_some_and(|t| t.room == Generator)) {
            let reach = (tiers[start] + 2).min(5);
            let mut seen = [false; CELLS];
            seen[start] = true;
            let mut edge = vec![start];
            for step in 0..reach {
                let mut further = vec![];
                for cell in edge {
                    for (next, side) in beside(cell) {
                        if seen[next] || !self.linked(cell, next, side) {
                            continue;
                        }
                        let room = self.0[next].map_or(Path, |t| t.room);
                        if room == Path {
                            seen[next] = true;
                            further.push(next);
                        } else if room.powered() && step > 0 {
                            seen[next] = true;
                            out[next] += 1;
                        }
                    }
                }
                edge = further;
            }
        }
        out
    }

    /// The tier of every room: what its neighbours and the power give, or what it is known to have when that is more.
    pub fn tiers(&self, most: u8) -> [u8; CELLS] {
        let mut out = [0; CELLS];
        let known = |cell: usize, natural: u8| {
            let tile = self.0[cell].unwrap_or(Tile::new(Path));
            natural.min(most).max(tile.tier).max(tile.room.lowest()).min(tile.room.kind().tiers.len() as u8)
        };
        let of = |room: Room| (0..CELLS).filter(move |c| self.0[*c].is_some_and(|t| t.room == room));
        for cell in of(Generator) {
            out[cell] = known(cell, 1 + self.kinds_beside(cell, Generator.kind().raisers));
        }
        for cell in of(Sacrificial) {
            out[cell] = known(cell, 1);
        }
        let power = self.power(&out);
        let best_beside =
            |out: &[u8; CELLS], cell: usize, room: Room| beside(cell).filter(|(n, _)| self.0[*n].is_some_and(|t| t.room == room)).map(|(n, _)| out[n]).max().unwrap_or(1);
        for cell in 0..CELLS {
            let Some(tile) = self.0[cell] else { continue };
            let natural = match tile.room {
                Generator | Sacrificial | Surgeon => continue,
                Commander => self.count_beside(cell, Commander.kind().raisers).clamp(1, 3) as u8,
                Legion => 2 + u8::from(self.has_beside(cell, Armoury)),
                Transcendent => 2 + power[cell].min(1),
                Alchemy => 1 + self.count_beside(cell, &[Thaumaturge]).min(2) as u8,
                Golem => 1 + power[cell].min(2),
                Smithy | Synthflesh => 1 + self.kinds_beside(cell, tile.room.kind().raisers) + power[cell].min(1),
                Thaumaturge => best_beside(&out, cell, Sacrificial),
                room => 1 + self.kinds_beside(cell, room.kind().raisers),
            };
            out[cell] = known(cell, natural);
        }
        for cell in of(Surgeon) {
            out[cell] = known(cell, best_beside(&out, cell, Synthflesh));
        }
        out
    }

    fn kinds_beside(&self, cell: usize, rooms: &[Room]) -> u8 {
        rooms.iter().filter(|r| self.has_beside(cell, **r)).count() as u8
    }

    /// What the rooms that can be reached give together. From the 4th room of a kind on, each gives half of the one before.
    /// The game leaves out the part below a full percent of every room.
    pub fn yields(&self, most: u8) -> Yield {
        self.yields_of(most, &self.steps())
    }

    fn yields_of(&self, most: u8, steps: &[Option<u8>; CELLS]) -> Yield {
        let tiers = self.tiers(most);
        let mut counts = [[0u8; 5]; KINDS.len()];
        for cell in 0..CELLS {
            if let (Some(tile), Some(_)) = (self.0[cell], steps[cell]) {
                counts[tile.room as usize][tiers[cell].min(4) as usize] += 1;
            }
        }
        let mut stats = [0.0f32; STATS];
        // The bonuses that strengthen other rooms come first.
        for boosts in [true, false] {
            for (kind, by_tier) in counts.iter().enumerate() {
                let more = KINDS[kind].room.boosted_by().map_or(1.0, |b| 1.0 + stats[b as usize] / 100.0);
                let mut nth = 0;
                for tier in (1..=4).rev() {
                    let Some(gives) = KINDS[kind].tiers.get(tier - 1) else { continue };
                    for _ in 0..by_tier[tier] {
                        let share = 0.5f32.powi((nth - 2).max(0));
                        nth += 1;
                        for (stat, value) in gives.iter().filter(|(stat, _)| (*stat as usize >= Stat::GolemBoost as usize) == boosts) {
                            stats[*stat as usize] += (value * share * more + 0.001).floor();
                        }
                    }
                }
            }
        }
        Yield { stats, tiers }
    }

    /// Why a card cannot go there, or nothing when it can. `steps` are those of this board.
    pub fn refuses(&self, cell: usize, card: Tile, steps: &[Option<u8>; CELLS]) -> Option<&'static str> {
        if self.0[cell].is_some() {
            return Some("something is there already");
        }
        let room = card.room;
        if matches!(room, Legion | Transcendent | Architect) {
            return Some("the game places this one, not a card");
        }
        if room.special() {
            return None; // Restricted cards go on the cells that the game lights up, also far from the way.
        }
        if room == Sacrificial && self.0.iter().flatten().any(|t| t.room == Sacrificial) {
            return Some("a temple holds one Altar of Sacrifice");
        }
        let near: Vec<(usize, u8, Tile)> = beside(cell).filter_map(|(n, side)| Some((n, side, self.0[n].filter(|_| steps[n].is_some())?))).collect();
        if room == Path || room == Generator {
            let fits =
                |(_, side, t): &(usize, u8, Tile)| t.room == Path && !t.rebuilt && if room == Path { card.exits & side != 0 } else { t.exits & opposite(*side) != 0 };
            let first = cell == ENTRY && room == Path && card.exits & 4 != 0;
            return (!first && !near.iter().any(fits)).then_some("it needs an open side of a path");
        }
        if room == Spymaster && beside(cell).any(|(n, _)| self.0[n].is_some_and(|t| t.room == Garrison) && self.has_beside(n, Commander)) {
            return Some("the Garrison there belongs to a Commander");
        }
        if room == Garrison && self.has_beside(cell, Spymaster) && (self.has_beside(cell, Synthflesh) || self.has_beside(cell, Commander)) {
            return Some("a Garrison beside a Spymaster takes no Commander or Synthflesh Lab");
        }
        if room == Synthflesh && beside(cell).any(|(n, _)| self.0[n].is_some_and(|t| t.room == Garrison && t.tier > 1)) {
            return Some("only a tier 1 Garrison can be changed");
        }
        for (one, other) in [(Thaumaturge, Corruption), (Corruption, Thaumaturge)] {
            let crowded = |(n, _): (usize, u8)| self.0[n].is_some_and(|t| t.room == other) && self.has_beside(n, one);
            if room == one && (self.count_beside(cell, &[other]) > 1 || beside(cell).any(crowded)) {
                return Some("one Thaumaturge and one Corruption Chamber go together");
            }
        }
        if !near.iter().any(|(n, _, t)| t.room.links_to(room) && self.useful(*n, *t, room)) {
            return Some("nothing beside it that it links to");
        }
        // A changed room links to other rooms: nothing may lose its way.
        let after = self.with(cell, card);
        if after.0.iter().zip(&self.0).enumerate().any(|(c, (a, b))| c != cell && a.map(|t| t.room) != b.map(|t| t.room)) || after.0[cell].is_some_and(|t| t.room != room)
        {
            let reached = after.steps();
            if reached[cell].is_none() || (0..CELLS).any(|c| steps[c].is_some() && reached[c].is_none()) {
                return Some("the change would cut rooms off");
            }
        }
        None
    }

    /// The game takes a room beside another only when one of them changes by it.
    fn useful(&self, at: usize, tile: Tile, room: Room) -> bool {
        let changes = |a: Room, b: Room| matches!((a, b), (Garrison, Spymaster | Synthflesh) | (Spymaster, Garrison) | (Synthflesh, Garrison | Legion));
        if tile.room == Path || tile.room.special() || room.kind().raisers.contains(&tile.room) || changes(room, tile.room) {
            return true;
        }
        let most = match tile.room {
            Alchemy => 2,
            Commander => 3,
            _ => 1,
        };
        tile.room.kind().raisers.contains(&room) && self.count_beside(at, &[room]) < most
    }

    /// The board with a card added, and with what the card changes: Garrisons beside a Spymaster or a Synthflesh Lab.
    pub fn with(&self, cell: usize, card: Tile) -> Board {
        let mut out = *self;
        let mut card = card;
        if card.room == Garrison {
            if self.has_beside(cell, Spymaster) {
                card = Tile::new(Legion);
            } else if self.has_beside(cell, Synthflesh) {
                card = Tile::new(Transcendent);
            }
        }
        out.0[cell] = Some(card);
        let changed: &[(Room, Room)] = match card.room {
            Spymaster => &[(Garrison, Legion)],
            Synthflesh => &[(Garrison, Transcendent), (Legion, Transcendent)],
            _ => &[],
        };
        for (next, _) in beside(cell) {
            for (old, new) in changed {
                if let Some(tile) = out.0[next].filter(|t| t.room == *old) {
                    out.0[next] = Some(Tile { room: *new, tier: tile.tier.max(2), ..tile });
                }
            }
        }
        out
    }

    /// Tiles that nothing else needs to be reached. The game takes those first when it removes some after a run.
    pub fn loose(&self) -> Vec<usize> {
        let reached = self.steps().iter().flatten().count();
        (0..CELLS)
            .filter(|c| *c != ENTRY && self.0[*c].is_some_and(|t| t.room != Architect) && self.steps()[*c].is_some())
            .filter(|c| {
                let mut without = *self;
                without.0[*c] = None;
                without.steps().iter().flatten().count() + 1 == reached
            })
            .collect()
    }

    /// Whether a way leads to Atziri's door.
    pub fn reaches_atziri(&self) -> bool {
        self.steps()[DOOR].is_some()
    }

    pub fn to_json(&self) -> Value {
        let cells = self.0.iter().enumerate().filter_map(|(cell, tile)| Some((cell_name(cell), (*tile)?.to_json()))).collect();
        Value::Object(cells)
    }

    pub fn from_json(value: &Value) -> Result<Board, String> {
        let mut board = Board([None; CELLS]);
        for (name, entry) in value.as_object().ok_or("The temple must be an object of cells, as {\"E9\": \"path\"}.")? {
            let cell = cell_by_name(name).ok_or_else(|| format!("{name} is no cell: they go from A1 to I9."))?;
            board.0[cell] = Some(tile_from_json(entry)?);
        }
        if board.0[ENTRY].is_none() {
            board.0[ENTRY] = Some(Tile::new(Path));
        }
        Ok(board)
    }
}

/// A tile or a card: `"smithy"`, `"path 5"`, or an object with room, tier, exits and rebuilt.
pub fn tile_from_json(value: &Value) -> Result<Tile, String> {
    let named = |name: &str| Room::by_id(name).ok_or_else(|| format!("Unknown room {name:?}. Rooms: {}.", KINDS.iter().map(|k| k.id).collect::<Vec<_>>().join(", ")));
    let checked = |exits: u64| {
        (1..=u64::from(ALL_SIDES))
            .contains(&exits)
            .then_some(exits as u8)
            .ok_or_else(|| "The exits of a path are a sum of 1 (up right), 2 (down right), 4 (down left) and 8 (up left).".to_owned())
    };
    if let Some(text) = value.as_str() {
        return match text.trim().split_once(' ') {
            Some((room, exits)) if room.eq_ignore_ascii_case("path") => Ok(Tile::path(checked(exits.trim().parse().unwrap_or(0))?)),
            _ => Ok(Tile::new(named(text)?)),
        };
    }
    let mut tile = Tile::new(named(value["room"].as_str().unwrap_or(""))?);
    if let Some(exits) = value["exits"].as_u64() {
        tile.exits = checked(exits)?;
    }
    if let Some(tier) = value["tier"].as_u64() {
        tile.tier = (tier.min(4) as u8).clamp(tile.room.lowest(), tile.room.kind().tiers.len() as u8);
    }
    tile.rebuilt = value["rebuilt"].as_bool().unwrap_or(false);
    Ok(tile)
}

pub fn exits_text(exits: u8) -> String {
    SIDES.iter().filter(|(bit, _)| exits & bit != 0).map(|(_, name)| *name).collect::<Vec<_>>().join(", ")
}

pub fn card_name(card: Tile) -> String {
    if card.room == Path { format!("Path ({})", exits_text(card.exits)) } else { card.room.kind().name.to_owned() }
}

/// What a room does at a tier, in words.
pub fn effect_text(room: Room, tier: u8) -> String {
    let gives = room.kind().tiers.get(usize::from(tier).wrapping_sub(1)).copied().unwrap_or(&[]);
    gives.iter().map(|(stat, value)| format!("{} +{value}%", stat.label())).collect::<Vec<_>>().join(", ")
}

/// The bonuses above zero by their names, for people and programs to read.
pub fn told(yields: &Yield) -> BTreeMap<&'static str, f64> {
    Stat::ALL.iter().filter(|s| yields.of(**s) >= 0.5).map(|s| (s.label(), f64::from((yields.of(*s) * 10.0).round() / 10.0))).collect()
}

/// Does `count` pieces of work on most of the processors and gives the results in order.
fn parallel<T: Send>(count: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get().saturating_sub(1).clamp(1, 8));
    let part = count.div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let work = &work;
        let tasks: Vec<_> = (0..count).step_by(part).map(|from| scope.spawn(move || (from..(from + part).min(count)).map(work).collect::<Vec<T>>())).collect();
        tasks.into_iter().flat_map(|t| t.join().expect("work on the temple")).collect()
    })
}
