// SPDX-License-Identifier: AGPL-3.0-only
//! The Temple page: the grid of Atziri's Temple, the cards in hand, and where they go.
mod over;
mod view;
use crate::{
    canvas2d::Canvas2D,
    look::{BAD, BUSY, GOOD, ProgressBar, to_render_image},
    overlay,
};
use exilekit::{
    expedition::vision::open_rgb,
    store,
    temple::{
        Board, CELLS, DOOR, ENTRY, Room, SIDE, SIDES, Tile, beside, cell_name, effect_text,
        medal::{self, Advice, Medallion, Whole},
        plan::{Goal, Plan, Wishes, target_for},
        sight::{self, Icons, Seen},
        tile_from_json,
    },
};
use gpui::RenderImage;
use image::RgbImage;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};
pub(crate) use view::{SIDE_PANEL, TempleView};

pub const TEMPLE_BUTTONS: &[(&str, &str)] = &[
    (
        "Read from the game",
        "Waits until the game is in front with the Temple Console open, takes pictures of it until the temple is read, then stops. Two minutes at most. Nothing is pressed or clicked in the game.",
    ),
    (
        "Show over the game",
        "Draws the next step of the plan on the Temple Console in the game: one card at a time, then the medallions. It follows what you place. It takes pictures of the game while it is on. Nothing is pressed or clicked in the game.",
    ),
    ("Copied screenshot", "Reads the temple and the cards from the picture you copied last: take it with the Temple Console open."),
    ("Open file", "Reads the temple from a screenshot in a file."),
    ("Plan", "Looks for the best places for the cards in hand, in an order that the game accepts."),
    ("I placed these", "Adds the planned cards to the temple on this page, after you placed them in the game."),
    ("Undo", "Takes back the last change on this page."),
    ("Clear", "Empties the temple and the hand on this page. Undo brings them back."),
    ("Cards in hand", "A click on a card below adds it to your hand."),
    ("Rooms in the temple", "A click on a card below chooses it, and a click on the grid puts it there."),
    ("Tier 4", "Switch on when you have the atlas passive Transcendent Progress: rooms can then reach tier 4."),
    ("Show the layout to grow into", "Shows faintly where the plan is heading, as if every card came when it is wanted. Also over the game."),
];
const PATIENCE: Duration = Duration::from_secs(120);
const SEARCH_EVERY: Duration = Duration::from_secs(3);
/// A cell is this much lower than it is wide.
const FLAT: f32 = 6.0 / 7.0;
const GOLDEN: [u8; 4] = [150, 128, 74, 255];
const FLOOR: [u8; 4] = [44, 36, 25, 255];

enum Reply {
    Icons(Icons),
    Read(Box<Result<Seen, String>>),
    /// The number of the run, its plan and the layout to grow into.
    Planned(Box<(u64, Whole, Board)>),
    Live(over::News),
    /// How far the reading of the game is, and how much of the whole that is.
    Look(String, f32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Into {
    Hand,
    Temple,
}

pub struct TempleState {
    data: PathBuf,
    pub board: Board,
    pub hand: Vec<Tile>,
    pub medals: Vec<Medallion>,
    pub advice: Vec<Advice>,
    pub over: over::Over,
    /// Words over the game while it is read, and when they go.
    notice: Option<(overlay::LayeredWindow, Option<Instant>)>,
    pub wishes: Wishes,
    pub target: Option<Board>,
    pub plan: Option<Plan>,
    pub show_target: bool,
    pub into: Into,
    pub chosen: Option<Tile>,
    pub hover: Option<usize>,
    /// Cells that the last picture did not show clearly.
    pub unsure: Vec<usize>,
    pub bar: ProgressBar,
    pub watching: Option<Arc<AtomicBool>>,
    past: Vec<(Board, Vec<Tile>)>,
    icons: Icons,
    asked_icons: bool,
    pub(crate) small: BTreeMap<(Room, u8), Arc<RenderImage>>,
    medal_small: std::cell::RefCell<BTreeMap<String, Arc<RenderImage>>>,
    pub(crate) drawn: Option<Arc<RenderImage>>,
    size: (u32, u32),
    stale: bool,
    run: u64,
    tx: Sender<Reply>,
    rx: Receiver<Reply>,
}

impl TempleState {
    pub fn load(data: &Path) -> Self {
        let saved = store::load(data.join("temple")).unwrap_or_default();
        let (tx, rx) = mpsc::channel();
        TempleState {
            data: data.to_owned(),
            board: Board::from_json(&saved["board"]).unwrap_or_default(),
            hand: saved["hand"].as_array().into_iter().flatten().filter_map(|c| tile_from_json(c).ok()).collect(),
            medals: saved["medals"].as_array().into_iter().flatten().filter_map(|m| Medallion::from_json(m).ok()).collect(),
            advice: vec![],
            over: over::Over::default(),
            notice: None,
            wishes: Wishes {
                goal: saved["goal"].as_str().and_then(Goal::by_id).unwrap_or(Goal::Loot),
                walk: saved["walk"].as_f64().unwrap_or(1.0) as f32,
                most_tier: if saved["tier4"] == true { 4 } else { 3 },
            },
            target: Board::from_json(&saved["target"]).ok(),
            plan: None,
            show_target: saved["show_target"] == true,
            into: Into::Hand,
            chosen: None,
            hover: None,
            unsure: vec![],
            bar: ProgressBar::default(),
            watching: None,
            past: vec![],
            icons: Icons::new(),
            asked_icons: false,
            small: BTreeMap::new(),
            medal_small: Default::default(),
            drawn: None,
            size: (0, 0),
            stale: true,
            run: 0,
            tx,
            rx,
        }
    }

    fn save(&self) {
        let value = json!({
            "board": self.board.to_json(), "hand": self.hand.iter().map(|t| t.to_json()).collect::<Vec<Value>>(), "goal": self.wishes.goal.id(),
            "medals": self.medals.iter().map(|m| m.to_json()).collect::<Vec<Value>>(),
            "walk": self.wishes.walk, "tier4": self.wishes.most_tier == 4, "target": self.target.map(|t| t.to_json()), "show_target": self.show_target,
        });
        let _ = store::save(self.data.join("temple"), &value);
    }

    /// Fetches the game's pictures of the rooms when the page is opened for the first time.
    pub fn visit(&mut self) {
        if !self.asked_icons {
            self.asked_icons = true;
            let (tx, folder) = (self.tx.clone(), self.icon_folder());
            std::thread::spawn(move || tx.send(Reply::Icons(sight::icons(&folder, &sight::download))));
        }
        if self.plan.is_none() && !(self.hand.is_empty() && self.medals.is_empty()) {
            self.start_plan();
        }
    }

    fn icon_folder(&self) -> PathBuf {
        self.data.join("icons").join("temple")
    }

    pub fn say(&mut self, words: impl std::convert::Into<String>, color: u32) {
        self.bar.show(words, 0.0, 0.0);
        self.bar.set_color(color);
    }

    /// The same for work that goes on, with how much of it is done.
    fn say_busy(&mut self, words: impl std::convert::Into<String>, share: f32) {
        self.bar.show(words, f64::from(share), 1.0);
        self.bar.set_color(BUSY);
    }

    fn remember(&mut self) {
        self.past.push((self.board, self.hand.clone()));
        if self.past.len() > 60 {
            self.past.remove(0);
        }
    }

    /// After every change of the temple, the hand or the wishes.
    fn changed(&mut self) {
        self.run += 1;
        self.plan = None;
        self.advice.clear();
        self.stale = true;
        self.over.touch();
        self.save();
        if !(self.hand.is_empty() && self.medals.is_empty()) {
            self.start_plan();
        }
    }

    pub fn undo(&mut self) {
        if let Some((board, hand)) = self.past.pop() {
            (self.board, self.hand) = (board, hand);
            self.unsure.clear();
            self.changed();
        }
    }

    pub fn clear(&mut self) {
        self.remember();
        (self.board, self.target) = (Board::default(), None);
        self.hand.clear();
        self.medals.clear();
        self.unsure.clear();
        self.changed();
    }

    pub fn drop_medal(&mut self, at: usize) {
        if at < self.medals.len() {
            self.medals.remove(at);
            self.changed();
        }
    }

    pub fn wish(&mut self, change: impl FnOnce(&mut Wishes)) {
        let before = self.wishes;
        change(&mut self.wishes);
        if self.wishes != before {
            self.target = None;
            self.changed();
            if self.show_target && self.hand.is_empty() {
                self.start_plan();
            }
        }
    }

    pub fn toggle_target(&mut self) {
        self.show_target = !self.show_target;
        self.over.touch();
        self.stale = true;
        self.save();
        if self.show_target && self.target.is_none() {
            self.start_plan();
        }
    }

    /// A click on a card of the list: into the hand, or chosen for the grid.
    pub fn pick(&mut self, tile: Tile) {
        match self.into {
            Into::Hand => {
                self.remember();
                self.hand.push(tile);
                self.changed();
            }
            Into::Temple => self.chosen = if self.chosen == Some(tile) { None } else { Some(tile) },
        }
    }

    pub fn drop_card(&mut self, at: usize) {
        if at < self.hand.len() {
            self.remember();
            self.hand.remove(at);
            self.changed();
        }
    }

    /// A click on the grid puts the chosen tile there. On a room that is there already it raises the tier, from the highest to the lowest.
    pub fn click_cell(&mut self, cell: usize) {
        let now = self.board[cell];
        let next = match (self.chosen, now) {
            (Some(tile), now) if now.is_none_or(|t| t.room != tile.room || (t.room == Room::Path && t.exits != tile.exits)) => tile,
            (_, Some(tile)) if tile.room.kind().tiers.len() > 1 => {
                let shown = self.board.tiers(self.wishes.most_tier)[cell];
                let natural = {
                    let mut plain = self.board;
                    plain.0[cell] = Some(Tile { tier: tile.room.lowest(), ..tile });
                    plain.tiers(self.wishes.most_tier)[cell]
                };
                Tile { tier: if shown >= 4 { natural } else { shown + 1 }, ..tile }
            }
            _ => return,
        };
        self.remember();
        self.board.0[cell] = Some(next);
        self.unsure.retain(|c| *c != cell);
        self.changed();
    }

    pub fn empty_cell(&mut self, cell: usize) {
        let unsure = self.unsure.contains(&cell);
        if cell == ENTRY || (self.board[cell].is_none() && !unsure) {
            return;
        }
        self.remember();
        self.board.0[cell] = None;
        self.unsure.retain(|c| *c != cell);
        self.changed();
    }

    pub fn start_plan(&mut self) {
        self.run += 1;
        let closed = self.unsure.clone();
        let (run, board, hand, medals, wishes, known, tx) = (self.run, self.board, self.hand.clone(), self.medals.clone(), self.wishes, self.target, self.tx.clone());
        self.say_busy("Trying the cards on every free cell...", 0.85);
        std::thread::spawn(move || {
            let target = target_for(&board, known.as_ref(), wishes);
            let whole = medal::plan_all(&board, &hand, &medals, wishes, Some(&target), &closed);
            tx.send(Reply::Planned(Box::new((run, whole, target))))
        });
    }

    pub fn placed(&mut self) {
        if let Some(plan) = self.plan.take() {
            self.remember();
            self.board = plan.board;
            self.hand.clear();
            self.changed();
            self.say("Added to the temple. After the run, read it again: the game removes some tiles.", GOOD);
        }
    }

    pub fn paste(&mut self) {
        match overlay::clipboard_image() {
            Some(picture) => self.take_picture(picture),
            None => self.say("No picture is copied: press PrintScreen in the game with the Temple Console open.", BAD),
        }
    }

    pub fn open_file(&mut self, path: &Path) {
        match open_rgb(path) {
            Ok(picture) => self.take_picture(picture),
            Err(error) => self.say(format!("That picture cannot be opened: {error}"), BAD),
        }
    }

    pub fn take_picture(&mut self, picture: RgbImage) {
        self.say_busy("Reading the temple...", 0.5);
        let (tx, folder) = (self.tx.clone(), self.icon_folder());
        std::thread::spawn(move || tx.send(Reply::Read(Box::new(sight::read(&picture, &sight::icons(&folder, &sight::download))))));
    }

    /// Takes pictures of the game while it is in front, until one shows the temple. Only looks, and stops by itself.
    pub fn watch(&mut self) {
        if let Some(stop) = self.watching.take() {
            stop.store(true, Ordering::Relaxed);
            self.notice = None;
            self.say("Stopped looking.", 0);
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.watching = Some(stop.clone());
        self.say_busy("1 of 4: go to the game and open the Temple Console. Keep the mouse off the grid and the cards.", 0.05);
        let (tx, folder) = (self.tx.clone(), self.icon_folder());
        std::thread::spawn(move || {
            let icons = sight::icons(&folder, &sight::download);
            let begun = Instant::now();
            let mut best: Option<Seen> = None;
            let mut looks = 0;
            let mut searched: Option<Instant> = None;
            let mut told = String::new();
            let mut tell = |words: String, share: f32| {
                if words != told {
                    told.clone_from(&words);
                    let _ = tx.send(Reply::Look(words, share));
                }
            };
            while begun.elapsed() < PATIENCE && !stop.load(Ordering::Relaxed) {
                let left = PATIENCE.saturating_sub(begun.elapsed()).as_secs().div_ceil(10) * 10;
                let picture = overlay::game().and_then(overlay::picture);
                if picture.is_none() {
                    tell(format!("1 of 4: waiting for the game to be in front, {left} seconds more"), 0.05);
                }
                // At its usual place the console is found at once. Elsewhere the whole picture is searched, which is much work: seldom.
                let seen = picture.and_then(|picture| {
                    if !sight::there(&picture, &icons, sight::usual(picture.width(), picture.height())) {
                        if best.is_none() {
                            tell(format!("2 of 4: waiting for the Temple Console to be open, {left} seconds more"), 0.25);
                        }
                        if searched.is_some_and(|t| t.elapsed() < SEARCH_EVERY) {
                            return None;
                        }
                        searched = Some(Instant::now());
                    }
                    sight::read(&picture, &icons).ok()
                });
                if let Some(seen) = seen {
                    looks += 1;
                    tell(format!("3 of 4: reading the temple, look {looks} of 3"), 0.4 + 0.1 * looks as f32);
                    let gaps = |s: &Seen| s.unsure.len() + s.hand.iter().filter(|c| c.is_none()).count() + usize::from(s.hand.is_empty()) * 3;
                    if best.as_ref().is_none_or(|b| gaps(&seen) < gaps(b)) {
                        best = Some(seen);
                    }
                    if looks >= 3 || best.as_ref().is_some_and(|b| gaps(b) == 0) {
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(250));
            }
            if !stop.load(Ordering::Relaxed) {
                let seen = best.ok_or_else(|| "The Temple Console was not seen for two minutes. Press the button again when it is open.".into());
                let _ = tx.send(Reply::Read(Box::new(seen)));
            }
        });
    }

    /// The grid of a picture, with what this page knows where the picture does not tell.
    fn merged(&self, seen: &Seen) -> Board {
        let mut board = seen.board;
        for cell in 0..CELLS {
            match (board[cell], self.board[cell]) {
                (None, old) if seen.unsure.contains(&cell) => board.0[cell] = old,
                // A picture does not tell a rebuilt path from another.
                (Some(new), Some(old)) if new.room == Room::Path && old.room == Room::Path && old.rebuilt => board.0[cell] = Some(Tile { rebuilt: true, ..new }),
                _ => {}
            }
        }
        board
    }

    fn take(&mut self, seen: Seen) {
        self.remember();
        self.board = self.merged(&seen);
        self.unsure = seen.unsure;
        self.medals = seen.medals.iter().map(|m| m.0).collect();
        let unread = seen.hand.iter().filter(|c| c.is_none()).count();
        let none = seen.hand.is_empty();
        self.hand = seen.hand.into_iter().flatten().collect();
        self.changed();
        let mut words = format!("Read {} tiles, {} cards and {} medallions.", self.board.0.iter().flatten().count(), self.hand.len(), self.medals.len());
        if !self.unsure.is_empty() {
            words.push_str(&format!(" Not clear: {}. Right click or set them yourself.", self.unsure.iter().map(|c| cell_name(*c)).collect::<Vec<_>>().join(", ")));
        }
        if none {
            words.push_str(" No cards were seen: add them under Cards in hand.");
        } else if unread > 0 {
            words.push_str(&format!(" {unread} more could not be told: add them under Cards in hand."));
        } else {
            words.push_str(" Check them against the game before you place anything.");
        }
        self.say(words, if self.unsure.is_empty() && !none && unread == 0 { GOOD } else { BAD });
    }

    pub fn poll(&mut self) -> bool {
        let mut any = false;
        while let Ok(reply) = self.rx.try_recv() {
            any = true;
            match reply {
                Reply::Icons(icons) => {
                    if icons.len() < sight::icon_names().count() {
                        self.say("Some pictures of the rooms could not be fetched. Reading the game needs them: check the internet and open the page again.", BAD);
                        self.asked_icons = false;
                    }
                    self.icons = icons;
                    self.small.clear();
                    self.medal_small.borrow_mut().clear();
                    self.over.touch();
                    self.stale = true;
                }
                Reply::Read(seen) => {
                    let watched = self.watching.take().is_some();
                    match *seen {
                        Ok(seen) => self.take(seen),
                        Err(error) => self.say(error, BAD),
                    }
                    if watched {
                        let words = self.bar.words.clone();
                        self.notice(&words, true);
                    }
                }
                Reply::Planned(found) if found.0 == self.run => {
                    let (_, Whole { plan, advice }, target) = *found;
                    self.advice = advice;
                    self.over.touch();
                    self.target = Some(target);
                    if self.bar.color == BUSY {
                        let words = if self.hand.is_empty() { "Add the cards of your hand to get a plan." } else { "Place the cards in the order of the numbers." };
                        self.say(words, if self.hand.is_empty() { 0 } else { GOOD });
                    }
                    self.over.total = plan.moves.len();
                    self.plan = (!self.hand.is_empty()).then_some(plan);
                    self.stale = true;
                    self.save();
                }
                Reply::Planned(_) => {}
                Reply::Live(news) => self.live(news),
                Reply::Look(words, share) => {
                    if self.watching.is_some() {
                        self.notice(&words, false);
                        self.say_busy(words, share);
                    }
                }
            }
        }
        if self.notice.as_ref().is_some_and(|n| n.1.is_some_and(|end| Instant::now() > end)) {
            self.notice = None;
        }
        self.draw_over();
        any
    }

    // ---- drawing ----

    fn half(&self) -> f32 {
        (self.size.0 as f32 / 18.6).min(self.size.1 as f32 / (18.8 * FLAT))
    }

    fn middle(&self, row: f32, column: f32) -> (f32, f32) {
        let half = self.half();
        (self.size.0 as f32 / 2.0 + (column - row) * half, self.size.1 as f32 / 2.0 + (column + row - 8.0) * half * FLAT)
    }

    /// The cell at a place of the drawing.
    pub fn cell_at(&self, x: f32, y: f32) -> Option<usize> {
        let half = self.half();
        let (u, v) = ((x - self.size.0 as f32 / 2.0) / half, (y - self.size.1 as f32 / 2.0) / (half * FLAT) + 8.0);
        let (column, row) = (((u + v) / 2.0).round(), ((v - u) / 2.0).round());
        let on = |n: f32| (0.0..SIDE as f32).contains(&n);
        (on(row) && on(column)).then_some(row as usize * SIDE + column as usize)
    }

    /// Draws the grid again when something changed or the window has another size.
    pub fn redraw(&mut self, size: (u32, u32)) {
        if !self.stale && self.size == size && self.drawn.is_some() {
            return;
        }
        (self.size, self.stale) = (size, false);
        self.drawn = Some(to_render_image(self.paint()));
        if self.small.is_empty() {
            let rooms = exilekit::temple::KINDS.iter().filter(|k| k.room != Room::Path).map(|k| (k.room, 0));
            let paths = (1..=15u8).map(|exits| (Room::Path, exits));
            self.small = rooms.chain(paths).map(|(room, exits)| ((room, exits), to_render_image(self.paint_card(room, exits)))).collect();
        }
    }

    fn paint_card(&self, room: Room, exits: u8) -> image::RgbaImage {
        let mut canvas = Canvas2D::new(44, 44);
        if room == Room::Path {
            paint_path(&mut canvas, (22.0, 22.0), 24.0, exits, 255);
        } else if let Some(icon) = self.icons.get(room.kind().icon) {
            canvas.draw_image(icon, 0, 0, 44, 44);
        }
        canvas.into_rgba()
    }

    fn paint_medal(&self, medal: Medallion) -> image::RgbaImage {
        let mut canvas = Canvas2D::new(44, 44);
        if let Some(icon) = self.icons.get(medal.icon()) {
            canvas.draw_image(icon, 0, 0, 44, 44);
        }
        if let Medallion::Add(room) = medal
            && let Some(icon) = self.icons.get(room.kind().icon)
        {
            canvas.draw_image(icon, 11, 6, 22, 22);
        }
        canvas.into_rgba()
    }

    /// The pictures of the medallions, drawn when they are first shown.
    pub(crate) fn medal_picture(&self, medal: Medallion) -> Option<Arc<RenderImage>> {
        self.icons
            .contains_key(medal.icon())
            .then(|| self.medal_small.borrow_mut().entry(medal.to_json().to_string()).or_insert_with(|| to_render_image(self.paint_medal(medal))).clone())
    }

    fn paint(&self) -> image::RgbaImage {
        let mut canvas = Canvas2D::new(self.size.0, self.size.1);
        let half = self.half();
        let shown = self.plan.as_ref().map_or(self.board, |p| p.board);
        let (steps, tiers) = (shown.steps(), shown.tiers(self.wishes.most_tier));
        let place = |cell: usize| self.middle((cell / SIDE) as f32, (cell % SIDE) as f32);
        for cell in 0..CELLS {
            canvas.fill_polygon(&diamond(place(cell), half * 0.93), Some([20, 22, 24, 255]), Some(([42, 48, 50, 255], 1.0)));
        }
        let foyer = self.middle(9.0, 4.0);
        canvas.stroke_ellipse(foyer.0, foyer.1, half * 0.62, half * 0.62 * FLAT, 2.0, GOLDEN);
        canvas.draw_text("Foyer", foyer.0, foyer.1, half * 0.34, [200, 190, 160, 255], None, true, true);
        let atziri = self.middle(-1.0, 4.0);
        canvas.fill_polygon(&diamond(atziri, half * 0.88), Some(FLOOR), Some((GOLDEN, 2.0)));
        self.paint_icon(&mut canvas, "Atziri", atziri, half, 255);
        if self.show_target
            && let Some(target) = &self.target
        {
            for cell in (0..CELLS).filter(|c| shown[*c].is_none()) {
                if let Some(tile) = target[cell] {
                    self.paint_tile(&mut canvas, tile, place(cell), half, 70);
                }
            }
        }
        for cell in 0..CELLS {
            if let Some(tile) = shown[cell] {
                self.paint_tile(&mut canvas, tile, place(cell), half, if steps[cell].is_some() { 255 } else { 120 });
            }
        }
        // Ways between rooms that no path opens.
        for cell in 0..CELLS {
            for (next, side) in beside(cell).filter(|(next, _)| *next > cell) {
                if shown.linked(cell, next, side) {
                    let (a, b) = (place(cell), place(next));
                    // The other diagonal, so that the way has straight ends.
                    let across = ((b.0 - a.0) / 2.0, (a.1 - b.1) / 2.0);
                    for (wide, colour) in [(0.24, GOLDEN), (0.16, FLOOR)] {
                        let at = |t: f32, side: f32| (a.0 + (b.0 - a.0) * t + across.0 * side, a.1 + (b.1 - a.1) * t + across.1 * side);
                        canvas.fill_polygon(&[at(0.38, -wide), at(0.62, -wide), at(0.62, wide), at(0.38, wide)], Some(colour), None);
                    }
                }
            }
        }
        for cell in 0..CELLS {
            let (x, y) = place(cell);
            if shown[cell].is_some_and(|t| t.room.kind().tiers.len() > 1) && tiers[cell] > 1 {
                let numeral = ["", "I", "II", "III", "IV"][usize::from(tiers[cell].min(4))];
                canvas.draw_text(numeral, x + half * 0.38, y + half * 0.34, half * 0.36, [198, 214, 150, 255], Some(([0, 0, 0, 255], 2.0)), true, true);
            }
            if self.unsure.contains(&cell) {
                canvas.fill_polygon(&diamond((x, y), half * 0.9), None, Some(([255, 120, 90, 255], 2.5)));
                canvas.draw_text("?", x, y, half * 0.7, [255, 150, 120, 255], Some(([0, 0, 0, 255], 2.0)), true, true);
            }
        }
        for (n, step) in self.plan.iter().flat_map(|p| &p.moves).enumerate() {
            let (x, y) = place(step.cell);
            canvas.fill_polygon(&diamond((x, y), half * 0.92), None, Some(([120, 230, 140, 255], 2.5)));
            canvas.draw_text(&(n + 1).to_string(), x - half * 0.42, y - half * 0.26, half * 0.5, [140, 255, 160, 255], Some(([0, 0, 0, 255], 3.0)), true, true);
        }
        for (advice, letter) in self.used_medals() {
            let Some(cell) = advice.cell else { continue };
            let (x, y) = place(cell);
            if let Medallion::Add(room) = self.medals[advice.medal] {
                self.paint_tile(&mut canvas, Tile::new(room), (x, y), half, 150);
            }
            canvas.fill_polygon(&diamond((x, y), half * 0.8), None, Some(([120, 200, 255, 255], 2.5)));
            canvas.draw_text(letter, x + half * 0.42, y - half * 0.26, half * 0.5, [120, 200, 255, 255], Some(([0, 0, 0, 255], 3.0)), true, true);
        }
        canvas.into_rgba()
    }

    fn paint_icon(&self, canvas: &mut Canvas2D, name: &str, (x, y): (f32, f32), half: f32, alpha: u8) {
        if let Some(icon) = self.icons.get(name) {
            let size = (half * 0.98).round();
            let mut icon = icon.clone();
            if alpha < 255 {
                icon.pixels_mut().for_each(|p| p.0[3] = (u32::from(p.0[3]) * u32::from(alpha) / 255) as u8);
            }
            canvas.draw_image(&icon, (x - size / 2.0) as i32, (y - size / 2.0) as i32, size as u32, size as u32);
        }
    }

    fn paint_tile(&self, canvas: &mut Canvas2D, tile: Tile, middle: (f32, f32), half: f32, alpha: u8) {
        if tile.room == Room::Path {
            return paint_path(canvas, middle, half, tile.exits, alpha);
        }
        let with = |c: [u8; 4]| [c[0], c[1], c[2], alpha];
        canvas.fill_polygon(&diamond(middle, half * 0.88), Some(with(FLOOR)), Some((with(GOLDEN), 2.0)));
        let name = tile.room.kind().icon;
        if self.icons.contains_key(name) {
            self.paint_icon(canvas, name, middle, half, alpha);
        } else {
            canvas.draw_text(&tile.room.kind().name.chars().take(6).collect::<String>(), middle.0, middle.1, half * 0.3, with([230, 220, 190, 255]), None, true, true);
        }
    }

    /// What the page says about the cell under the mouse.
    pub fn about(&self, cell: usize) -> String {
        let shown = self.plan.as_ref().map_or(&self.board, |p| &p.board);
        let Some(tile) = shown[cell] else {
            return format!("{}: free{}", cell_name(cell), if cell == DOOR { ", beside Atziri's door" } else { "" });
        };
        let tier = shown.tiers(self.wishes.most_tier)[cell];
        let mut words = format!("{}: {}", cell_name(cell), exilekit::temple::card_name(tile));
        if tile.room.kind().tiers.len() > 1 {
            words.push_str(&format!(", tier {tier}"));
        }
        let gives = effect_text(tile.room, tier);
        if !gives.is_empty() {
            words.push_str(&format!(": {gives}"));
        }
        if shown.steps()[cell].is_none() {
            words.push_str(". No way leads here, so it gives nothing yet.");
        }
        words
    }
}

fn diamond((x, y): (f32, f32), half: f32) -> [(f32, f32); 4] {
    [(x, y - half * FLAT), (x + half, y), (x, y + half * FLAT), (x - half, y)]
}

fn paint_path(canvas: &mut Canvas2D, (x, y): (f32, f32), half: f32, exits: u8, alpha: u8) {
    for (wide, far, colour) in [(0.3, 0.52, GOLDEN), (0.235, 0.53, FLOOR)] {
        let colour = [colour[0], colour[1], colour[2], alpha];
        canvas.fill_polygon(&diamond((x, y), half * (wide * 2.0)), Some(colour), None);
        for ((_, _), (sx, sy)) in SIDES.iter().zip([(1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)]).filter(|((bit, _), _)| exits & bit != 0) {
            // A band from the middle to the edge of the cell, as wide across as the square in the middle.
            let at = |along: f32, across: f32| (x + (sx * along + sx * across) * half, y + (sy * along - sy * across) * half * FLAT);
            canvas.fill_polygon(&[at(0.0, -wide), at(far, -wide), at(far, wide), at(0.0, wide)], Some(colour), None);
        }
    }
}
