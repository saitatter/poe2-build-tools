// SPDX-License-Identifier: AGPL-3.0-only
//! The plan drawn over the Temple Console of the game. It follows what the user places there, and only looks.
use super::{FLOOR, GOLDEN, Reply, TempleState, diamond};
use crate::{
    canvas2d::{Canvas2D, measure_text},
    look::{BUSY, GOOD},
    overlay::{self, LayeredWindow, ScreenBox},
};
use exilekit::temple::{
    Board, CELLS, Room, Tile,
    medal::{self, Advice, Medallion},
    sight::{self, Grid, Seen},
};
use image::{RgbImage, RgbaImage};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    time::{Duration, Instant},
};

/// Between two looks at the game.
const LOOK: Duration = Duration::from_millis(250);
/// The marks end after this time without the console.
const TIRED: Duration = Duration::from_secs(1800);
/// A console at an unusual place is searched on the whole picture, which is much work: only at the start and seldom.
const SEARCH: Duration = Duration::from_secs(120);
const SEARCH_EVERY: Duration = Duration::from_secs(10);

const NEXT: [u8; 4] = [255, 208, 80, 255];
const LATER: [u8; 4] = [120, 230, 140, 255];
const MEDAL: [u8; 4] = [120, 200, 255, 255];

pub enum News {
    Seen(Box<Seen>, ScreenBox),
    /// The console is closed or the game is not in front.
    Gone,
    Tired,
}

#[derive(Default)]
pub struct Over {
    window: Option<LayeredWindow>,
    flag: Option<Arc<AtomicBool>>,
    /// Where the console is, while it is open.
    place: Option<(Grid, ScreenBox)>,
    cards: Vec<(Option<Tile>, (f32, f32))>,
    slots: Vec<(Medallion, (f32, f32))>,
    stale: bool,
}

impl Over {
    pub fn on(&self) -> bool {
        self.flag.is_some()
    }

    pub fn touch(&mut self) {
        self.stale = true;
    }
}

/// A few of the picture's points, to see whether anything changed since it was read.
fn thumb(picture: &RgbImage) -> Vec<[u8; 3]> {
    let step = (picture.height() as usize / 240).max(2);
    (0..picture.height()).step_by(step).flat_map(|y| (0..picture.width()).step_by(step).map(move |x| picture.get_pixel(x, y).0)).collect()
}

/// Whether more differs than the glow of the console and the mouse do.
fn differs(a: &[[u8; 3]], b: &[[u8; 3]]) -> bool {
    let other = a.iter().zip(b).filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 28)).count();
    a.len() != b.len() || other * 4000 > a.len()
}

fn watch(on: &AtomicBool, icons: &sight::Icons, tx: &Sender<Reply>) {
    let begun = Instant::now();
    let (mut last, mut searched, mut shown) = (Instant::now(), None::<Instant>, false);
    let mut grid: Option<Grid> = None;
    let mut read: Option<Vec<[u8; 3]>> = None;
    let mut waiting: Option<Seen> = None;
    while on.load(Ordering::Acquire) {
        std::thread::sleep(LOOK);
        let found = overlay::game().and_then(|place| Some((overlay::picture(place)?, place))).and_then(|(picture, place)| {
            let guess = grid.unwrap_or_else(|| sight::usual(picture.width(), picture.height()));
            let there = sight::there(&picture, icons, guess);
            let search = !there && begun.elapsed() < SEARCH && searched.is_none_or(|t| t.elapsed() > SEARCH_EVERY);
            if search {
                searched = Some(Instant::now());
            }
            (there || search).then_some((picture, place, guess))
        });
        let Some((picture, place, guess)) = found else {
            if std::mem::take(&mut shown) {
                let _ = tx.send(Reply::Live(News::Gone));
            }
            (read, waiting) = (None, None);
            if last.elapsed() > TIRED {
                let _ = tx.send(Reply::Live(News::Tired));
                return;
            }
            continue;
        };
        let small = thumb(&picture);
        if read.as_ref().is_some_and(|before| !differs(before, &small)) {
            last = Instant::now();
            continue;
        }
        let Ok(seen) = sight::read_again(&picture, icons, Some(guess)) else { continue };
        last = Instant::now();
        grid = Some(seen.grid);
        // A card on its way and an effect of the game last shorter than two looks.
        if waiting.as_ref().is_some_and(|w| w.board == seen.board && w.hand == seen.hand && w.medals == seen.medals) {
            (read, waiting, shown) = (Some(small), None, true);
            if on.load(Ordering::Acquire) && tx.send(Reply::Live(News::Seen(Box::new(seen), place))).is_err() {
                return;
            }
        } else {
            waiting = Some(seen);
        }
    }
}

/// The moves of a plan that are left when the user placed some of them and nothing else changed.
fn left_of(plan: &exilekit::temple::plan::Plan, before: &Board, now: &Board, hand: &[Tile]) -> Option<exilekit::temple::plan::Plan> {
    let room = |b: &Board, c: usize| b[c].map(|t| t.room);
    let mut plan = plan.clone();
    plan.moves.retain(|m| now[m.cell].is_none());
    let pending: Vec<usize> = plan.moves.iter().map(|m| m.cell).collect();
    // Rooms beside a placed one can change: both the old and the planned room are right.
    let fits = (0..CELLS).all(|c| pending.contains(&c) || room(now, c) == room(&plan.board, c) || (before[c].is_some() && room(now, c) == room(before, c)));
    if !fits {
        return None;
    }
    let mut free: Vec<usize> = (0..hand.len()).collect();
    for step in &mut plan.moves {
        let at = free.iter().position(|i| hand[*i] == step.tile)?;
        step.card = free.remove(at);
    }
    plan.unused = free;
    Some(plan)
}

fn same_cards(a: &[Tile], b: &[Tile]) -> usize {
    let mut left = b.to_vec();
    a.iter().filter(|card| left.iter().position(|c| c == *card).map(|i| left.swap_remove(i)).is_some()).count()
}

impl TempleState {
    pub fn toggle_over(&mut self) {
        if self.over.on() {
            self.end_over();
            self.say("The plan over the game is off.", 0);
            return;
        }
        let on = Arc::new(AtomicBool::new(true));
        self.over = Over { window: Some(LayeredWindow::new("temple")), flag: Some(on.clone()), ..Over::default() };
        self.say("Go to the game and open the Temple Console: the plan is drawn on it and follows what you place.", BUSY);
        let (tx, folder) = (self.tx.clone(), self.icon_folder());
        let _ = std::thread::Builder::new().name("temple-watch".into()).spawn(move || watch(&on, &sight::icons(&folder, &sight::download), &tx));
    }

    pub fn end_over(&mut self) {
        if let Some(flag) = self.over.flag.take() {
            flag.store(false, Ordering::Release);
        }
        self.over = Over::default();
    }

    pub(super) fn live(&mut self, news: News) {
        if !self.over.on() {
            return;
        }
        match news {
            News::Seen(seen, place) => self.follow(*seen, place),
            News::Gone => {
                self.over.place = None;
                if let Some(window) = &self.over.window {
                    window.hide();
                }
            }
            News::Tired => {
                self.end_over();
                self.say("The Temple Console was not open for half an hour: the plan over the game is off.", 0);
            }
        }
    }

    /// Takes what the game shows now. The plan stays while the user follows it, so the numbers do not jump.
    pub(super) fn follow(&mut self, seen: Seen, place: ScreenBox) {
        self.over.place = Some((seen.grid, place));
        self.over.cards = seen.hand.iter().copied().zip(seen.cards.iter().copied()).collect();
        self.over.slots.clone_from(&seen.medals);
        self.over.stale = true;
        let (board, hand) = (self.merged(&seen), seen.hand.iter().flatten().copied().collect::<Vec<_>>());
        let medals: Vec<Medallion> = seen.medals.iter().map(|m| m.0).collect();
        let rooms = |b: &Board| b.0.map(|t| t.map(|t| (t.room, t.tier, if t.room == Room::Path { t.exits } else { 0 })));
        let same_board = rooms(&board) == rooms(&self.board);
        // One card less and nothing new on the grid: it is under the mouse, or something covers it.
        let held = same_board && !hand.is_empty() && hand.len() + 1 == self.hand.len() && same_cards(&hand, &self.hand) == hand.len();
        if same_board && medals == self.medals && (held || (hand.len() == self.hand.len() && same_cards(&hand, &self.hand) == hand.len())) {
            return;
        }
        let kept = self.plan.as_ref().and_then(|plan| left_of(plan, &self.board, &board, &hand));
        let medals_same = medals == self.medals;
        self.remember();
        (self.board, self.hand, self.medals, self.unsure) = (board, hand, medals, seen.unsure);
        match kept {
            Some(plan) if medals_same && !same_board && !self.hand.is_empty() => {
                self.run += 1;
                let left = plan.moves.len();
                self.plan = Some(plan);
                self.stale = true;
                self.save();
                self.say(if left == 0 { "Every planned card is placed.".to_owned() } else { format!("{left} cards of the plan are left.") }, GOOD);
            }
            _ => self.changed(),
        }
    }

    pub(super) fn draw_over(&mut self) {
        if !std::mem::take(&mut self.over.stale) {
            return;
        }
        if let (Some(window), Some((grid, place))) = (&self.over.window, self.over.place) {
            window.show(place, self.paint_over(grid, place), true);
        }
    }

    fn paint_over(&self, grid: Grid, place: ScreenBox) -> RgbaImage {
        let mut canvas = Canvas2D::new(place.w.max(1) as u32, place.h.max(1) as u32);
        let half = grid.half;
        let moves = self.plan.as_ref().map_or(&[][..], |p| &p.moves);
        let marked = |cell: usize| moves.iter().any(|m| m.cell == cell) || self.advice.iter().any(|a| a.now && a.cell == Some(cell));
        let dark = Some(([0, 0, 0, 255], (half * 0.05).max(2.0)));
        if self.show_target
            && let Some(target) = &self.target
        {
            for cell in (0..CELLS).filter(|c| self.board[*c].is_none() && !marked(*c)) {
                if let Some(tile) = target[cell] {
                    self.paint_tile(&mut canvas, tile, grid.middle(cell), half, 95);
                }
            }
        }
        let number = |canvas: &mut Canvas2D, text: &str, (x, y): (f32, f32), colour| canvas.draw_text(text, x, y, half * 0.52, colour, dark, true, true);
        let mut cards: Vec<_> = self.over.cards.iter().collect();
        for (n, step) in moves.iter().enumerate() {
            let (colour, (x, y)) = (if n == 0 { NEXT } else { LATER }, grid.middle(step.cell));
            self.paint_tile(&mut canvas, step.tile, (x, y), half, 170);
            canvas.fill_polygon(&diamond((x, y), half * 0.92), None, Some((colour, (half * 0.05).max(2.0))));
            let text = (n + 1).to_string();
            number(&mut canvas, &text, (x - half * 0.42, y - half * 0.26), colour);
            if let Some(at) = cards.iter().position(|c| c.0 == Some(step.tile)) {
                let (x, y) = cards.remove(at).1;
                number(&mut canvas, &text, (x + half * 1.15, y), colour);
            }
        }
        for (a, letter) in self.used_medals() {
            let medal = self.medals[a.medal];
            if let Some(cell) = a.cell {
                let (x, y) = grid.middle(cell);
                if let Medallion::Add(room) = medal {
                    self.paint_tile(&mut canvas, Tile::new(room), (x, y), half, 170);
                }
                canvas.fill_polygon(&diamond((x, y), half * 0.8), None, Some((MEDAL, (half * 0.05).max(2.0))));
                number(&mut canvas, letter, (x + half * 0.42, y - half * 0.26), MEDAL);
            }
            if let Some((_, (x, y))) = self.over.slots.get(a.medal) {
                number(&mut canvas, letter, (x - half * 0.68, y - half * 0.64), MEDAL);
            }
        }
        self.paint_words(&mut canvas, half);
        canvas.into_rgba()
    }

    /// The medallions to use now, each with its letter.
    pub(super) fn used_medals(&self) -> impl Iterator<Item = (&Advice, &'static str)> {
        self.advice.iter().filter(|a| a.now && a.medal < self.medals.len()).zip(["A", "B", "C", "D", "E", "F"])
    }

    /// A few lines at the top left, where the console is empty.
    fn paint_words(&self, canvas: &mut Canvas2D, half: f32) {
        let mut lines: Vec<(String, [u8; 4])> = vec![];
        let left = self.plan.as_ref().map_or(0, |p| p.moves.len());
        if left > 0 {
            lines.push((format!("Place {left} cards in the order of the numbers"), NEXT));
        } else if self.plan.is_none() && !self.hand.is_empty() {
            lines.push(("Planning...".into(), NEXT));
        }
        for (a, letter) in self.used_medals() {
            lines.push((format!("{letter}: {}", a.words), MEDAL));
        }
        for a in self.advice.iter().filter(|a| !a.now && a.medal < self.medals.len()) {
            lines.push((medal::told(&self.medals, std::slice::from_ref(a)).concat(), [190, 186, 170, 255]));
        }
        if !self.unsure.is_empty() {
            lines.push((format!("{} cells are not clear: keep the mouse off the grid", self.unsure.len()), [255, 150, 120, 255]));
        }
        if lines.is_empty() {
            return;
        }
        let size = (half * 0.27).max(11.0);
        let (wide, high) = (lines.iter().map(|(text, _)| measure_text(text, size, false).0).fold(0.0, f32::max), size * 1.45);
        let (x, y) = (half * 0.3, half * 0.75);
        canvas.fill_rect(x, y, wide + size * 1.4, high * lines.len() as f32 + size * 0.7, [FLOOR[0] / 3, FLOOR[1] / 3, FLOOR[2] / 3, 215]);
        canvas.fill_rect(x, y, (half * 0.04).max(2.0), high * lines.len() as f32 + size * 0.7, GOLDEN);
        for (n, (text, colour)) in lines.iter().enumerate() {
            canvas.draw_text(text, x + size * 0.7, y + size * 0.35 + high * (n as f32 + 0.5), size, *colour, None, false, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn seen(board: Board, hand: &[Tile]) -> Seen {
        let grid = sight::usual(2560, 1440);
        Seen { grid, board, unsure: vec![], hand: hand.iter().copied().map(Some).collect(), cards: vec![(377.0, 500.0); hand.len()], medals: vec![] }
    }

    fn planned(state: &mut TempleState) {
        for _ in 0..600 {
            state.poll();
            if state.plan.is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("no plan");
    }

    #[test]
    fn the_plan_stays_while_it_is_followed() {
        let home = tempfile::tempdir().unwrap();
        let mut state = TempleState::load(home.path());
        let place = ScreenBox::new(0, 0, 2560, 1440);
        let start = Board::from_json(&json!({"E8": "path", "E7": "path"})).unwrap();
        let hand = [Tile::new(Room::Alchemy), Tile::new(Room::Garrison), Tile::path(15)];
        state.follow(seen(start, &hand), place);
        planned(&mut state);
        let plan = state.plan.clone().unwrap();
        assert!(plan.moves.len() >= 2, "{plan:?}");

        // the first card is under the mouse: nothing changes
        let first = plan.moves[0];
        let rest: Vec<Tile> = hand.iter().enumerate().filter(|(i, _)| *i != first.card).map(|(_, t)| *t).collect();
        state.follow(seen(start, &rest), place);
        assert_eq!((state.hand.len(), state.plan.as_ref().unwrap().moves.len()), (3, plan.moves.len()));

        // it is placed where the plan has it: the others keep their cells
        let now = start.with(first.cell, first.tile);
        state.follow(seen(now, &rest), place);
        let cells = |moves: &[exilekit::temple::plan::Move]| moves.iter().map(|m| (m.cell, m.tile)).collect::<Vec<_>>();
        assert_eq!(cells(&state.plan.as_ref().unwrap().moves), cells(&plan.moves[1..]));
        assert!(state.plan.as_ref().unwrap().moves.iter().all(|m| state.hand[m.card] == m.tile));

        // the next one is placed elsewhere: a new plan is made
        let next = plan.moves[1];
        let other = (0..CELLS).find(|c| *c != next.cell && now.refuses(*c, next.tile, &now.steps()).is_none()).unwrap();
        let rest: Vec<Tile> = rest.iter().enumerate().filter(|(i, _)| *i != rest.iter().position(|t| *t == next.tile).unwrap()).map(|(_, t)| *t).collect();
        state.follow(seen(now.with(other, next.tile), &rest), place);
        assert!(state.plan.is_none());
    }

    #[test]
    fn a_placed_card_differs_and_the_mouse_does_not() {
        let empty = vec![[20, 20, 20]; 240 * 426];
        let mut mouse = empty.clone();
        mouse[..20].fill([255; 3]);
        let mut card = empty.clone();
        card[..120].fill([120; 3]);
        assert!(!differs(&empty, &mouse) && differs(&empty, &card) && differs(&empty, &empty[1..]));
    }
}
