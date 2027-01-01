// SPDX-License-Identifier: AGPL-3.0-only
//! Read the list of a remnant on one thread and find its prices on another: the rows are shown as soon as they are read, each with a
//! spinner until its price is known.
use super::{ChoiceRow, Market, Ordering, Rates, RgbImage, StashEvent, StashState, mpsc, stash_icons};
use crate::overlay::{self, ScreenBox};
use exilekit::{
    config::Settings,
    remnants::{self, Line},
    store, trade,
};
use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    sync::{Arc, atomic::AtomicU64, mpsc::Sender},
};

/// Seconds after the first reading at which the list is read again, for rows that the first picture did not show clearly.
const AGAIN: [f64; 3] = [0.4, 1.0, 1.8];
/// Seconds that the words stay when there is no list.
const NOTE: f64 = 2.5;
/// Seconds after which an unanswered "Reading..." goes away.
const READING: f64 = 15.0;

/// A picture of the list to read.
pub struct Shot {
    pub seq: u64,
    pub picture: RgbImage,
    /// Where the picture begins in the window of the game.
    pub left: i32,
    /// The height of that window.
    pub high: i32,
    /// How far the list was scrolled since the first picture.
    pub drift: i32,
    /// No other picture follows.
    pub last: bool,
}

struct Heard {
    seq: u64,
    lines: Result<Vec<Line>, String>,
    high: f64,
    last: bool,
}

type Found = (Option<f64>, Option<String>);

impl StashState {
    pub(super) fn cancel_choices(&mut self) {
        self.ocr_seq += 1;
        self.ocr_latest.store(self.ocr_seq, Ordering::Release);
        self.follows_list = false;
        self.reads_again = None;
        self.note_until = None;
        self.choices.hide();
    }

    /// Starts the program that reads the screen, which takes a moment the first time.
    pub(crate) fn warm_ocr(&mut self) {
        if self.ocr_tx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel::<Shot>();
        let (heard_tx, heard_rx) = mpsc::channel::<Heard>();
        let (latest, newest) = (self.ocr_latest.clone(), self.ocr_latest.clone());
        let _ = std::thread::Builder::new().name("remnant-ocr".into()).spawn(move || {
            let mut reader = remnants::Reader::start();
            while let Ok(shot) = rx.recv() {
                if latest.load(Ordering::Acquire) != shot.seq {
                    continue;
                }
                let picture = remnants::part_of(&shot.picture);
                let lines = reader.as_mut().map_err(|e| e.clone()).and_then(|reader| reader.lines(&picture)).map(|mut lines| {
                    lines.iter_mut().for_each(|line| (line.top, line.right) = (line.top - f64::from(shot.drift), line.right + f64::from(shot.left)));
                    lines
                });
                let _ = heard_tx.send(Heard { seq: shot.seq, lines, high: f64::from(shot.high), last: shot.last });
            }
        });
        let prices = Prices { settings: self.settings.clone(), icons: self.icons_dir.join("remnants"), latest: newest, tx: self.ev_tx.clone(), open: self.open_market };
        let _ = std::thread::Builder::new().name("remnant-prices".into()).spawn(move || prices.run(&heard_rx));
        self.ocr_tx = Some(tx);
    }

    /// The list was read for the first time: looks again a little later, because one picture can miss a row.
    pub(super) fn read_again_soon(&mut self) {
        self.reads_again = Some((store::now(), 0));
    }

    /// Takes the next picture of the list when it is due and the list does not move.
    pub(super) fn read_again(&mut self, game: ScreenBox, moving: bool) {
        let Some((since, done)) = self.reads_again else { return };
        if moving || store::now() < since + AGAIN[done] {
            return;
        }
        let last = done + 1 == AGAIN.len();
        self.reads_again = (!last).then_some((since, done + 1));
        // Without the frame and the prices beside the list. Another part every time, because a picture that is the same is misread the same.
        let share = |of: f64| (f64::from(game.h) * of).round() as i32;
        let (left, right) = (share([0.0, 0.1, 0.15][done]), share([0.505, 0.5, 0.505][done]));
        let part = ScreenBox::new(game.x + left, game.y, right - left, game.h);
        if let (Some(picture), Some(tx)) = (overlay::picture(part), &self.ocr_tx) {
            let _ = tx.send(Shot { seq: self.ocr_seq, picture, left, high: game.h, drift: self.list_drift, last });
        }
    }

    /// No item was copied after the key, so the press was meant for a list: says what is going on.
    pub(super) fn expect_list(&mut self) {
        if self.follows_list || self.ocr_tx.is_none() {
            return;
        }
        match self.no_list.take() {
            Some(words) => self.say_no_list(&words),
            None => {
                self.choices.show_choices(vec![], Rates::new(), true, 0);
                self.note_until = Some(store::now() + READING);
            }
        }
    }

    pub(super) fn say_no_list(&mut self, words: &str) {
        self.choices.show_nothing(words);
        self.note_until = Some(store::now() + NOTE);
    }

    pub(super) fn end_note(&mut self) {
        if self.note_until.is_some_and(|until| store::now() > until) {
            self.note_until = None;
            self.choices.hide();
        }
    }
}

struct Prices {
    settings: Settings,
    icons: PathBuf,
    latest: Arc<AtomicU64>,
    tx: Sender<StashEvent>,
    open: fn(&Settings) -> trade::Result<Market>,
}

impl Prices {
    fn run(&self, heard: &mpsc::Receiver<Heard>) {
        let (mut seq, mut lines, mut done) = (0, vec![], HashMap::new());
        let mut next = None;
        while let Some(now) = next.take().or_else(|| heard.recv().ok()) {
            if self.latest.load(Ordering::Acquire) != now.seq {
                continue;
            }
            if seq != now.seq {
                (seq, lines, done) = (now.seq, vec![], HashMap::new());
            }
            match now.lines {
                Ok(more) => remnants::join_lines(&mut lines, more, now.high),
                Err(err) if lines.is_empty() => {
                    self.send(seq, vec![], Rates::new(), Some(err));
                    continue;
                }
                Err(_) => {}
            }
            // A newer reading of the list ends the search: what was found is kept in `done`.
            let later = std::cell::RefCell::new(None);
            let active = || {
                let mut later = later.borrow_mut();
                if later.is_none() {
                    *later = heard.try_recv().ok();
                }
                later.is_none() && self.latest.load(Ordering::Acquire) == seq
            };
            if let Err(err) = self.price(seq, &lines, now.high, now.last, &mut done, &active) {
                self.send(seq, vec![], Rates::new(), Some(err));
            }
            next = later.into_inner();
        }
    }

    fn send(&self, seq: u64, rows: Vec<ChoiceRow>, rates: Rates, err: Option<String>) {
        let _ = self.tx.send(StashEvent::ChoicesRead { seq, rows, rates, err });
    }

    fn price(&self, seq: u64, lines: &[Line], high: f64, last: bool, done: &mut HashMap<String, Found>, active: &dyn Fn() -> bool) -> Result<(), String> {
        let mut market = (self.open)(&self.settings).map_err(|e| e.to_string())?;
        let kept = market.ninja_kept().map_err(|e| e.to_string())?;
        let (mut values, new) = kept.unwrap_or_default();
        if !new {
            // The names are enough to show the rows. The download can take seconds.
            self.send(seq, with_gaps(rows_of(lines, &values, high, true, done), high, last), Rates::new(), None);
            values = (*market.ninja().map_err(|e| e.to_string())?).clone();
        }
        let rates: Rates = ["divine", "chaos"].into_iter().filter_map(|orb| Some((orb.to_owned(), *values.get(orb)?))).collect();
        let mut rows = rows_of(lines, &values, high, false, done);
        self.send(seq, with_gaps(rows.clone(), high, last), rates.clone(), None);
        enrich(
            &mut rows,
            active,
            |row| {
                if row.icon.is_some() && !row.gathering {
                    return Ok(());
                }
                let addr = if row.gathering {
                    let (price, addr) = remnants::gem_price(&mut market, &row.name)?;
                    row.low = price.map(|p| p * f64::from(row.count.unwrap_or(1).max(1)));
                    row.high = row.low;
                    addr
                } else {
                    remnants::picture_address(&mut market, &row.name)?
                };
                row.icon = stash_icons::item_picture(&addr, &self.icons, &stash_icons::download).map(|path| path.to_string_lossy().into_owned());
                done.insert(row.name.clone(), (row.low, row.icon.clone()));
                Ok(())
            },
            |rows| self.send(seq, with_gaps(rows.to_vec(), high, last), rates.clone(), None),
        );
        Ok(())
    }
}

/// The rows of the list. While the prices are downloaded every row waits; later only the gems do, which are searched one by one.
fn rows_of(lines: &[Line], values: &BTreeMap<String, f64>, high: f64, loading: bool, done: &HashMap<String, Found>) -> Vec<ChoiceRow> {
    let row = |r: remnants::Row| {
        let is_gem = r.low.is_none() && remnants::gem_of(&r.name).is_some();
        let known = done.get(&r.name);
        let found = known.filter(|_| is_gem).and_then(|(price, _)| *price);
        ChoiceRow {
            low: if loading { None } else { r.low.or(found) },
            high: if loading { None } else { r.high.or(found) },
            count: r.count,
            top: r.top.round() as i32,
            edge: r.edge.round() as i32,
            icon: known.and_then(|(_, icon)| icon.clone()),
            gathering: loading || (is_gem && known.is_none()),
            name: r.name,
        }
    };
    remnants::choices(lines, values, high).into_iter().map(row).collect()
}

/// The same with a row where one was not read: it waits for the next picture, and after the last one says so.
fn with_gaps(mut rows: Vec<ChoiceRow>, high: f64, last: bool) -> Vec<ChoiceRow> {
    let tops: Vec<f64> = rows.iter().map(|r| f64::from(r.top)).collect();
    let Some(edge) = rows.first().map(|r| r.edge) else { return rows };
    for top in remnants::gaps(&tops, high) {
        rows.push(ChoiceRow { name: String::new(), count: None, low: None, high: None, top: top.round() as i32, edge, icon: None, gathering: !last });
    }
    rows.sort_by_key(|r| r.top);
    rows
}

// Publish gem prices immediately. Batch icon-only updates until the next price or the end.
fn enrich(rows: &mut [ChoiceRow], active: impl Fn() -> bool, mut lookup: impl FnMut(&mut ChoiceRow) -> trade::Result<()>, mut publish: impl FnMut(&[ChoiceRow])) {
    let mut dirty = false;
    for i in 0..rows.len() {
        if !active() {
            return;
        }
        let row = &mut rows[i];
        if let Err(trade::Error::Limited { .. }) = lookup(row) {
            for pending in &mut rows[i..] {
                pending.gathering = false;
            }
            dirty = true;
            break;
        }
        if row.gathering {
            row.gathering = false;
            if !active() {
                return;
            }
            publish(rows);
            dirty = false;
        } else {
            dirty |= row.icon.is_some();
        }
    }
    if dirty && active() {
        publish(rows);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn gem() -> ChoiceRow {
        ChoiceRow { name: "Gem".into(), count: None, low: None, high: None, top: 0, edge: 0, icon: None, gathering: true }
    }

    #[test]
    fn rate_limit_stops_lookups_and_clears_pending_prices() {
        let mut calls = 0;
        let mut updates = 0;
        enrich(
            &mut [gem(), gem(), gem()],
            || true,
            |row| {
                calls += 1;
                if calls == 1 {
                    row.low = Some(5.);
                    Ok(())
                } else {
                    Err(trade::Error::Limited { said: "wait".into(), wait: 60. })
                }
            },
            |rows| {
                updates += 1;
                assert_eq!(rows[0].low, Some(5.));
                assert_eq!(rows.iter().filter(|r| r.gathering).count(), if updates == 1 { 2 } else { 0 });
            },
        );
        assert_eq!((calls, updates), (2, 2));
    }

    #[test]
    fn cancellation_during_lookup_discards_results() {
        let active = Cell::new(true);
        let mut calls = 0;
        enrich(
            &mut [gem(), gem()],
            || active.get(),
            |_| {
                calls += 1;
                active.set(false);
                Ok(())
            },
            |_| panic!("late result"),
        );
        assert_eq!(calls, 1);
    }

    #[test]
    fn late_prices_cannot_reopen_a_closed_list() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = StashState::open(exilekit::config::Settings::of(dir.path()).unwrap());
        let seq = state.ocr_seq;
        state.follows_list = true;
        state.choices.visible = true;
        state.toggle_price_check();
        state.ev_tx.send(StashEvent::ChoicesRead { seq, rows: vec![gem()], rates: Rates::new(), err: None }).unwrap();
        state.tick();
        assert!(!state.choices.visible && !state.follows_list);
        assert_ne!(seq, state.ocr_latest.load(Ordering::Acquire));
    }

    fn read(rows: &[(f64, &str)]) -> Vec<Line> {
        rows.iter().map(|&(top, text)| Line { top, right: 714.0, text: text.into() }).collect()
    }

    #[test]
    fn rows_wait_for_their_price_and_missed_ones_are_marked() {
        let values = BTreeMap::from([("swift alloy".to_owned(), 5.8), ("cyclonic alloy".into(), 6.8), ("runic alloy".into(), 14.2)]);
        let mut lines = read(&[(222.0, "lx Swift Alloy"), (348.0, "2x Runic Alloy"), (411.0, "Skill: Spark")]);
        let waiting = with_gaps(rows_of(&lines, &values, 1440.0, true, &HashMap::new()), 1440.0, false);
        assert_eq!(waiting.iter().map(|r| (r.top, r.gathering, r.low)).collect::<Vec<_>>(), [222, 285, 348, 411].map(|top| (top, true, None)));

        let done = HashMap::from([("Skill: Spark".to_owned(), (Some(3.0), None))]);
        let rows = with_gaps(rows_of(&lines, &values, 1440.0, false, &done), 1440.0, true);
        assert_eq!(rows.iter().map(|r| r.low).collect::<Vec<_>>(), [Some(5.8), None, Some(28.4), Some(3.0)]);
        assert!(rows.iter().all(|r| !r.gathering) && rows[1].name.is_empty());

        // the next picture shows the missing one
        remnants::join_lines(&mut lines, read(&[(221.0, "lx Swift Alloy"), (285.0, "lx Cyclonic Alloy")]), 1440.0);
        let rows = with_gaps(rows_of(&lines, &values, 1440.0, false, &done), 1440.0, true);
        assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Swift Alloy", "Cyclonic Alloy", "Runic Alloy", "Skill: Spark"]);
    }
}
