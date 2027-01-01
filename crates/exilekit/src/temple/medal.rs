// SPDX-License-Identifier: AGPL-3.0-only
//! The medallions beside the grid, what each does, and where it helps most.
use super::{
    Board, CELLS, ENTRY, Room, Tile, card_name, cell_name,
    plan::{Judge, Plan, Wishes, place_hand},
};
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Medallion {
    /// Raises a room by one tier, once for each room.
    Tier,
    /// Keeps a room when the game next removes tiles.
    Keep,
    /// Adds this room, as a card does.
    Add(Room),
    /// Offers other room cards.
    OtherCards,
    /// Offers another restricted room.
    OtherReward,
    /// One restricted card more after the Architect.
    MoreReward,
    /// One more modifier of a waystone on the temple.
    Modifier,
}

use Medallion::*;
/// The medallion, its short name in saved data, its name in the game and its picture. `Add` stands for every room.
pub const MEDALLIONS: [(Medallion, &str, &str, &str); 7] = [
    (Tier, "tier", "Quipolatl's Medallion", "MedallionLevelUpRoom"),
    (Keep, "keep", "Juatalotli's Medallion", "MedallionPreventDeletionOfRoom"),
    (Add(Room::Path), "add", "Uromoti's Medallion", "MedallionBonusRoom"),
    (OtherCards, "cards", "Puhuarte's Medallion", "MedallionRerollRemainingRewardRoom"),
    (OtherReward, "reward", "Hayoxi's Medallion", "MedallionRerollRewardRoom"),
    (MoreReward, "more", "Estazunti's Medallion", "MedallionExtraRewardRoom"),
    (Modifier, "modifier", "Zantipi's Medallion", "MedallionRandomWaystoneModifier"),
];
/// What a medallion has to add to the score of a temple to be used now: unused it can wait for a better hand.
const SPEND: f32 = 4.0;
/// The same when no place is free for the next one.
const SPEND_FULL: f32 = 1.0;
/// How many can be kept.
pub const PLACES: usize = 6;

impl Medallion {
    fn entry(self) -> &'static (Medallion, &'static str, &'static str, &'static str) {
        let kind = if let Add(_) = self { Add(Room::Path) } else { self };
        MEDALLIONS.iter().find(|m| m.0 == kind).expect("every medallion is listed")
    }

    pub fn icon(self) -> &'static str {
        self.entry().3
    }

    pub fn name(self) -> String {
        match self {
            Add(room) => format!("{} ({})", self.entry().2, room.kind().name),
            _ => self.entry().2.to_owned(),
        }
    }

    pub fn does(self) -> String {
        match self {
            Tier => "raises a room by one tier, once for each room".into(),
            Keep => "keeps a room the next time the temple loses tiles".into(),
            Add(room) => format!("adds {} to the temple", room.kind().name),
            OtherCards => "offers other room cards".into(),
            OtherReward => "offers another restricted room".into(),
            MoreReward => "gives one restricted card more after the Architect".into(),
            Modifier => "adds one more waystone modifier to the temple".into(),
        }
    }

    pub fn to_json(self) -> Value {
        if let Add(room) = self { json!(format!("add {}", room.kind().id)) } else { json!(self.entry().1) }
    }

    pub fn from_json(value: &Value) -> Result<Medallion, String> {
        let text = value.as_str().unwrap_or("").trim().to_lowercase();
        if let Some(room) = text.strip_prefix("add ") {
            return Room::by_id(room).filter(|r| *r != Room::Path).map(Add).ok_or_else(|| format!("unknown room {room:?} on a medallion"));
        }
        MEDALLIONS.iter().find(|m| m.1 == text && m.1 != "add").map(|m| m.0).ok_or_else(|| {
            format!("unknown medallion {text:?}: use {}", MEDALLIONS.iter().map(|m| if m.1 == "add" { "add <room>" } else { m.1 }).collect::<Vec<_>>().join(", "))
        })
    }
}

/// What to do with one medallion.
#[derive(Debug, Clone, PartialEq)]
pub struct Advice {
    /// Its place among the medallions.
    pub medal: usize,
    /// Where it goes now; nothing when it is better kept or needs no cell.
    pub cell: Option<usize>,
    pub now: bool,
    pub words: String,
}

/// The plan for a hand together with the medallions.
#[derive(Debug, Clone)]
pub struct Whole {
    pub plan: Plan,
    pub advice: Vec<Advice>,
}

/// Plans the cards, then what each medallion adds to the finished temple.
pub fn plan_all(board: &Board, hand: &[Tile], medals: &[Medallion], wishes: Wishes, target: Option<&Board>, closed: &[usize]) -> Whole {
    let judge = Judge::new(wishes, target).closed(closed);
    let plan = place_hand(board, hand, &judge);
    let least = if medals.len() >= PLACES { SPEND_FULL } else { SPEND };
    let mut now = plan.board;
    let mut raised: Vec<usize> = vec![];
    let mut kept: Vec<usize> = vec![];
    let mut advice: Vec<Option<Advice>> = vec![None; medals.len()];
    let say = |medal: usize, cell: Option<usize>, used: bool, words: String| Some(Advice { medal, cell, now: used, words });
    // Rooms first: what is raised or kept afterwards may be one of them.
    for (n, medal) in medals.iter().enumerate() {
        let Add(room) = *medal else { continue };
        let with = place_hand(&now, &[Tile::new(room)], &judge);
        let gain = with.score - judge.score(&now);
        advice[n] = match with.moves.first() {
            Some(step) if gain >= least => {
                now = with.board;
                say(n, Some(step.cell), true, format!("add {} on {}", room.kind().name, cell_name(step.cell)))
            }
            Some(_) => say(n, None, false, format!("keep it: {} adds little to this temple now", room.kind().name)),
            None => say(n, None, false, format!("keep it: {} fits nowhere that helps yet", room.kind().name)),
        };
    }
    for (n, _) in medals.iter().enumerate().filter(|(_, m)| **m == Tier) {
        let tiers = now.tiers(wishes.most_tier);
        let later = target.map(|t| t.tiers(wishes.most_tier));
        let steps = now.steps();
        let best = (0..CELLS)
            .filter(|c| !raised.contains(c) && !closed.contains(c) && steps[*c].is_some())
            .filter_map(|cell| {
                let tile = now[cell].filter(|t| t.room != Room::Path && tiers[cell] < (t.room.kind().tiers.len() as u8).min(wishes.most_tier))?;
                let mut more = now;
                more.0[cell] = Some(Tile { tier: tiers[cell] + 1, ..tile });
                let mut gain = judge.score(&more) - judge.score(&now);
                // Rooms still to come would raise this one without the medallion.
                if later.as_ref().is_some_and(|later| target.is_some_and(|t| t[cell].is_some_and(|t| t.room == tile.room)) && later[cell] > tiers[cell]) {
                    gain *= 0.5;
                }
                Some((gain, cell, more))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0));
        advice[n] = match best {
            Some((gain, cell, more)) if gain >= least => {
                let name = now[cell].map_or(String::new(), card_name);
                now = more;
                raised.push(cell);
                say(n, Some(cell), true, format!("raise {name} on {} to tier {}", cell_name(cell), tiers[cell] + 1))
            }
            _ => say(n, None, false, "keep it: no room gains much from a tier now".into()),
        };
    }
    for (n, _) in medals.iter().enumerate().filter(|(_, m)| **m == Keep) {
        // The game takes tiles first that nothing else needs, so only those are in danger.
        let best = now
            .loose()
            .into_iter()
            .filter(|c| *c != ENTRY && !kept.contains(c) && !closed.contains(c))
            .map(|cell| {
                let mut without = now;
                without.0[cell] = None;
                (judge.score(&now) - judge.score(&without), cell)
            })
            .max_by(|a, b| a.0.total_cmp(&b.0));
        advice[n] = match best {
            Some((loss, cell)) if loss >= least * 2.0 => {
                kept.push(cell);
                say(n, Some(cell), true, format!("keep {} on {} with it", now[cell].map_or(String::new(), card_name), cell_name(cell)))
            }
            _ => say(n, None, false, "save it: nothing of worth stands at the end of a way".into()),
        };
    }
    let poor = !hand.is_empty() && (plan.moves.len() * 2 < hand.len() || plan.score - judge.score(board) < SPEND * 2.0);
    for (n, medal) in medals.iter().enumerate() {
        let words = match medal {
            OtherCards if poor => "use it before you place a card: this hand does little for the temple",
            OtherCards if hand.is_empty() => "save it for a hand that does not fit",
            OtherCards => "save it: this hand is worth placing",
            OtherReward => "use it at the console behind the Architect when the restricted room offered there is a poor one",
            MoreReward => "use it after you defeat the Architect, for one restricted room more",
            Modifier => "use it before a run that your character can make harder: more modifiers, more loot",
            _ => continue,
        };
        advice[n] = say(n, None, *medal == OtherCards && poor, words.to_owned());
    }
    Whole { plan, advice: advice.into_iter().flatten().collect() }
}

/// One line for each medallion.
pub fn told(medals: &[Medallion], advice: &[Advice]) -> Vec<String> {
    advice.iter().map(|a| format!("{}: {}", medals[a.medal].name(), a.words)).collect()
}
