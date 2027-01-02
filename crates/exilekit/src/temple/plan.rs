// SPDX-License-Identifier: AGPL-3.0-only
//! Where to put the cards of a hand, and what a full temple could look like.
use super::{
    ALL_SIDES, Board, CELLS, DOOR, Room, STATS, Stat, Tile, Yield, beside, card_name, cell_name,
    medal::{self, Medallion},
    parallel,
};
use std::{
    collections::{HashSet, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goal {
    Loot,
    Experience,
    Atziri,
}

impl Goal {
    pub const ALL: [(Goal, &'static str, &'static str); 3] = [
        (Goal::Loot, "loot", "Item rarity, more and better rare monsters, and rich chests."),
        (Goal::Experience, "experience", "Experience first, with many monsters to give it."),
        (Goal::Atziri, "atziri", "A short way to the Architect and on to Atziri, with loot beside it."),
    ];

    pub fn by_id(id: &str) -> Option<Goal> {
        Self::ALL.iter().find(|(_, name, _)| *name == id).map(|(goal, ..)| *goal)
    }

    pub fn id(self) -> &'static str {
        Self::ALL.iter().find(|(goal, ..)| *goal == self).map_or("loot", |(_, id, _)| id)
    }

    /// What one percent of each bonus is worth. Judgement, not measured: the game does not publish drop formulas.
    fn weights(self) -> [f32; STATS] {
        let mut w = [0.0; STATS];
        let list: &[(Stat, f32)] = match self {
            Goal::Loot | Goal::Atziri => &[
                (Stat::Rarity, 1.0),
                (Stat::Rare, 1.0),
                (Stat::Packs, 1.2),
                (Stat::RareMods, 0.7),
                (Stat::RarePower, 0.6),
                (Stat::ChestRarity, 0.4),
                (Stat::RareChests, 0.4),
                (Stat::Magic, 0.3),
                (Stat::HumanoidPower, 0.25),
                (Stat::NormalPower, 0.2),
                (Stat::ConstructPower, 0.15),
                (Stat::UniquePower, 0.1),
                (Stat::Gold, 0.04),
                (Stat::Experience, 0.02),
            ],
            Goal::Experience => &[
                (Stat::Experience, 1.6),
                (Stat::Packs, 1.5),
                (Stat::Magic, 0.7),
                (Stat::Rare, 0.8),
                (Stat::RarePower, 0.4),
                (Stat::NormalPower, 0.4),
                (Stat::HumanoidPower, 0.3),
                (Stat::ConstructPower, 0.15),
                (Stat::UniquePower, 0.1),
                (Stat::Rarity, 0.2),
                (Stat::RareMods, 0.1),
            ],
        };
        for (stat, weight) in list {
            w[*stat as usize] = *weight;
        }
        w
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wishes {
    pub goal: Goal,
    /// How much a longer walk counts against a layout: 0 not at all, 1 as usual, 2 twice.
    pub walk: f32,
    /// 3, or 4 with the atlas passive Transcendent Progress.
    pub most_tier: u8,
}

impl Default for Wishes {
    fn default() -> Self {
        Wishes { goal: Goal::Loot, walk: 1.0, most_tier: 3 }
    }
}

const WALK: f32 = 0.9;
const OPEN_SIDE: f32 = 1.6;
const MATCH: f32 = 7.0;
/// What a card is worth unused. The game throws it away, but a card in the wrong place blocks a cell for many runs.
const LEAST: f32 = 0.05;

/// Judges boards by the wishes and, when there is one, by the layout that the temple should grow into.
pub struct Judge<'a> {
    wishes: Wishes,
    weights: [f32; STATS],
    target: Option<&'a Board>,
    closed: &'a [usize],
}

impl<'a> Judge<'a> {
    pub fn new(wishes: Wishes, target: Option<&'a Board>) -> Self {
        Judge { wishes, weights: wishes.goal.weights(), target, closed: &[] }
    }

    /// Cells to leave alone, because what stands there is not known.
    pub fn closed(self, closed: &'a [usize]) -> Self {
        Judge { closed, ..self }
    }

    /// What the bonuses are worth together: rarity counts for more when there are more monsters to drop something.
    pub fn worth(&self, y: &Yield) -> f32 {
        let sum: f32 = y.stats.iter().zip(&self.weights).map(|(v, w)| v * w).sum();
        let monsters = y.of(Stat::Packs) + y.of(Stat::Rare);
        let together = match self.wishes.goal {
            Goal::Experience => y.of(Stat::Experience) * monsters,
            _ => y.of(Stat::Rarity) * monsters + y.of(Stat::RareMods) * y.of(Stat::Rare) + y.of(Stat::ChestRarity) * y.of(Stat::RareChests) * 0.5,
        };
        sum + together / 150.0
    }

    pub fn score(&self, board: &Board) -> f32 {
        let steps = board.steps();
        let y = board.yields_of(self.wishes.most_tier, &steps);
        let mut score = self.worth(&y) - self.wishes.walk * WALK * board.route() as f32;
        // Room to grow: open sides of paths, the first few of which matter most.
        let mut open = HashSet::new();
        let mut to_door = f32::MAX;
        for cell in 0..CELLS {
            let (Some(tile), Some(_)) = (board[cell], steps[cell]) else { continue };
            if tile.room == Room::Path {
                open.extend(beside(cell).filter(|(next, _)| board[*next].is_none()).map(|(next, _)| next));
                let (row, column) = ((cell / 9) as f32, (cell % 9) as f32);
                to_door = to_door.min(row + (column - (DOOR % 9) as f32).abs());
            }
            score += match tile.room {
                Room::Architect => 12.0,
                room if room.special() => 15.0,
                _ => 0.0,
            };
        }
        score += OPEN_SIDE * (open.len() as f32).min(12.0).sqrt() * 2.0;
        if self.wishes.goal == Goal::Atziri {
            score -= 30.0 * if steps[DOOR].is_some() { 0.0 } else { to_door.min(16.0) + 2.0 };
        }
        if let Some(target) = self.target {
            let fits = (0..CELLS).filter(|c| matches!((board[*c], target[*c]), (Some(a), Some(b)) if a.room == b.room)).count();
            score += MATCH * fits as f32;
        }
        score
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Move {
    pub cell: usize,
    /// Its place in the hand.
    pub card: usize,
    pub tile: Tile,
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub moves: Vec<Move>,
    /// Cards that are better not placed, by their place in the hand.
    pub unused: Vec<usize>,
    pub board: Board,
    pub score: f32,
}

fn fingerprint(board: &Board, left: u32) -> u64 {
    let mut hasher = DefaultHasher::new();
    (board, left).hash(&mut hasher);
    hasher.finish()
}

/// The best way found to place the cards of a hand, in an order that the game accepts.
/// Keeps the `WIDTH` most promising boards after each card.
pub fn place_hand(board: &Board, hand: &[Tile], judge: &Judge) -> Plan {
    const WIDTH: usize = 90;
    let hand = &hand[..hand.len().min(12)];
    let all = (1u32 << hand.len()) - 1;
    let mut best = (judge.score(board), *board, vec![], all);
    let mut edge: Vec<(f32, Board, Vec<Move>, u32)> = vec![best.clone()];
    while !edge.is_empty() {
        let mut seen = HashSet::new();
        let mut next: Vec<(f32, Board, Vec<Move>, u32)> = vec![];
        for (_, board, moves, left) in &edge {
            let steps = board.steps();
            let mut tried = HashSet::new();
            for (card, tile) in hand.iter().enumerate().filter(|(i, _)| left & (1 << i) != 0) {
                if tile.room.special() || !tried.insert(*tile) {
                    continue; // The console lights up the cells for restricted cards; only the player sees them.
                }
                for cell in 0..CELLS {
                    if board[cell].is_some()
                        || judge.closed.contains(&cell)
                        || !beside(cell).any(|(n, _)| steps[n].is_some())
                        || board.refuses(cell, *tile, &steps).is_some()
                    {
                        continue;
                    }
                    let (after, rest) = (board.with(cell, *tile), left & !(1 << card));
                    if seen.insert(fingerprint(&after, rest)) {
                        let mut moves = moves.clone();
                        moves.push(Move { cell, card, tile: *tile });
                        next.push((judge.score(&after), after, moves, rest));
                    }
                }
            }
        }
        next.sort_by(|a, b| b.0.total_cmp(&a.0));
        next.truncate(WIDTH);
        if let Some(first) = next.first()
            && first.0 > best.0 + LEAST
        {
            best = first.clone();
        }
        edge = next;
    }
    let (score, board, moves, left) = best;
    Plan { moves, unused: (0..hand.len()).filter(|i| left & (1 << i) != 0).collect(), board, score }
}

/// A layout worth growing into, as if every card came when it is wanted: `rooms` tiles more than the board has.
pub fn dream(board: &Board, tiles: usize, wishes: Wishes) -> Board {
    const WIDTH: usize = 120;
    let judge = Judge::new(wishes, None);
    let cards: Vec<Tile> =
        super::KINDS.iter().filter(|k| k.room.offered()).map(|k| if k.room == Room::Path { Tile::path(ALL_SIDES) } else { Tile::new(k.room) }).collect();
    let mut edge = vec![(judge.score(board), *board)];
    let mut best = edge[0];
    for _ in 0..tiles {
        let grown = parallel(edge.len(), |n| {
            let board = &edge[n].1;
            let steps = board.steps();
            let cells = (0..CELLS).filter(|c| board[*c].is_none() && beside(*c).any(|(n, _)| steps[n].is_some()));
            let tries = cells.flat_map(|cell| cards.iter().map(move |card| (cell, *card)));
            tries.filter(|(cell, card)| board.refuses(*cell, *card, &steps).is_none()).map(|(cell, card)| board.with(cell, card)).collect::<Vec<_>>()
        });
        let mut seen = HashSet::new();
        let grown: Vec<Board> = grown.into_iter().flatten().filter(|board| seen.insert(fingerprint(board, 0))).collect();
        let mut next: Vec<(f32, Board)> = parallel(grown.len(), |n| (judge.score(&grown[n]), grown[n]));
        // The same rooms in other places score the same: keep boards that differ in what they hold.
        next.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut kept: Vec<(f32, Board)> = vec![];
        let mut alike = std::collections::HashMap::<i64, usize>::new();
        for entry in next {
            let same = alike.entry((entry.0 * 100.0) as i64).or_default();
            *same += 1;
            if *same <= 6 {
                kept.push(entry);
            }
            if kept.len() == WIDTH {
                break;
            }
        }
        let Some(first) = kept.first() else { break };
        if first.0 > best.0 {
            best = *first;
        }
        edge = kept;
    }
    best.1
}

/// The layout to grow into, kept as long as the temple still fits it.
pub fn target_for(board: &Board, known: Option<&Board>, wishes: Wishes) -> Board {
    const FULL: usize = 38;
    let built = board.0.iter().flatten().count();
    if let Some(known) = known {
        let apart = (0..CELLS).filter(|c| board[*c].is_some_and(|t| !t.room.special() && known[*c].is_none_or(|k| k.room != t.room))).count();
        if apart <= 3 && known.0.iter().flatten().count() > built + 6 {
            return *known;
        }
    }
    dream(board, FULL.saturating_sub(built).max(10), wishes)
}

/// The plan in words, one line for each card in the order to place them.
pub fn told(plan: &Plan, hand: &[Tile]) -> Vec<String> {
    let mut lines: Vec<String> = plan.moves.iter().enumerate().map(|(n, m)| format!("{}. {} on {}", n + 1, card_name(m.tile), cell_name(m.cell))).collect();
    for card in &plan.unused {
        let tile = hand[*card];
        lines.push(if tile.room.special() {
            format!("{}: put it on a lit cell beside your way, where the console allows it.", card_name(tile))
        } else {
            format!("{}: leave it, no free cell makes the temple better.", card_name(tile))
        });
    }
    lines
}

/// Everything about a hand in words: where the cards go and what the temple gives before and after.
pub fn report(board: &Board, hand: &[Tile], medals: &[Medallion], wishes: Wishes, target: Option<&Board>, closed: &[usize]) -> String {
    let target = target_for(board, target, wishes);
    let medal::Whole { plan, advice } = medal::plan_all(board, hand, medals, wishes, Some(&target), closed);
    let (before, after) = (board.yields(wishes.most_tier), plan.board.yields(wishes.most_tier));
    let mut out = vec![];
    if !hand.is_empty() {
        out.push("PLACE IN THIS ORDER (cells: A to I along the columns, 1 to 9 along the rows, E9 at the Foyer, E1 at Atziri):".to_owned());
        out.extend(told(&plan, hand));
    }
    if !medals.is_empty() {
        out.push("\nMEDALLIONS, after the cards:".into());
        out.extend(medal::told(medals, &advice));
    }
    out.push("\nBONUSES, now and after the cards:".into());
    for stat in Stat::ALL {
        let (a, b) = (before.of(stat), after.of(stat));
        if a.max(b) >= 0.5 {
            out.push(format!("  {}: {a:.0}% -> {b:.0}%", stat.label()));
        }
    }
    out.push(format!(
        "  Walk through every room: {} -> {} steps. Atziri's door {}.",
        board.route(),
        plan.board.route(),
        if plan.board.reaches_atziri() { "can be reached" } else { "is not reached yet" }
    ));
    out.push(format!("\nLAYOUT TO GROW INTO ({}):\n{}", wishes.goal.id(), drawn(&target)));
    out.push(format!(
        "Room values are those of patch {}. How much each bonus counts is a judgement, and the game does not tell which tiles it removes after a run.",
        super::PATCH
    ));
    out.join("\n")
}

fn drawn(board: &Board) -> String {
    let mut out = String::from("     A    B    C    D    E    F    G    H    I");
    for row in 0..super::SIDE {
        out.push_str(&format!("\n  {}", row + 1));
        for column in 0..super::SIDE {
            out.push_str(&board[row * super::SIDE + column].map_or("  .  ".into(), |t| format!(" {:<4}", t.room.kind().id.chars().take(4).collect::<String>())));
        }
    }
    out
}
