// SPDX-License-Identifier: AGPL-3.0-only
//! Reading the Temple Console from the game once: looks until it is open, and up to three times for a clear picture.
use super::Reply;
use crate::overlay;
use exilekit::temple::sight::{self, Seen};
use image::RgbImage;
use std::{
    sync::mpsc::Sender,
    time::{Duration, Instant},
};

/// How long the page waits for the console.
const PATIENCE: Duration = Duration::from_secs(120);
/// Between two looks at the game.
const LOOK: Duration = Duration::from_millis(250);
/// Between two searches of the whole picture, which are much work. At its usual place the console is found at once.
const SEARCH_EVERY: Duration = Duration::from_secs(3);
const LOOKS: usize = 3;

pub(super) struct Reading {
    icons: sight::Icons,
    tx: Sender<Reply>,
    begun: Instant,
    best: Option<Seen>,
    looks: usize,
    searched: Option<Instant>,
    told: String,
}

/// How much of a temple was not read.
fn gaps(seen: &Seen) -> usize {
    seen.unsure.len() + seen.hand.iter().filter(|card| card.is_none()).count() + usize::from(seen.hand.is_empty()) * 3
}

impl Reading {
    pub(super) fn new(icons: sight::Icons, tx: Sender<Reply>) -> Self {
        Reading { icons, tx, begun: Instant::now(), best: None, looks: 0, searched: None, told: String::new() }
    }

    /// One look at the game. None when the temple was read or the time is over.
    pub(super) fn look(&mut self) -> Option<Duration> {
        if self.begun.elapsed() >= PATIENCE {
            return None;
        }
        let left = PATIENCE.saturating_sub(self.begun.elapsed()).as_secs().div_ceil(10) * 10;
        let Some((_, picture)) = overlay::sight() else {
            self.tell(format!("1 of 4: waiting for the game to be in front, {left} seconds more"), 0.05);
            return Some(LOOK);
        };
        if let Some(seen) = self.read(&picture, left) {
            self.looks += 1;
            self.tell(format!("3 of 4: reading the temple, look {} of {LOOKS}", self.looks), 0.4 + 0.1 * self.looks as f32);
            if self.best.as_ref().is_none_or(|best| gaps(&seen) < gaps(best)) {
                self.best = Some(seen);
            }
            if self.looks >= LOOKS || self.best.as_ref().is_some_and(|best| gaps(best) == 0) {
                return None;
            }
        }
        Some(LOOK)
    }

    pub(super) fn end(self) -> Result<Seen, String> {
        self.best.ok_or_else(|| "The Temple Console was not seen for two minutes. Press the button again when it is open.".into())
    }

    fn read(&mut self, picture: &RgbImage, left: u64) -> Option<Seen> {
        if !sight::there(picture, &self.icons, sight::usual(picture.width(), picture.height())) {
            if self.best.is_none() {
                self.tell(format!("2 of 4: waiting for the Temple Console to be open, {left} seconds more"), 0.25);
            }
            if self.searched.is_some_and(|t| t.elapsed() < SEARCH_EVERY) {
                return None;
            }
            self.searched = Some(Instant::now());
        }
        sight::read(picture, &self.icons).ok()
    }

    /// Says something new on the page.
    fn tell(&mut self, words: String, share: f32) {
        if words != self.told {
            let _ = self.tx.send(Reply::Look(words.clone(), share));
            self.told = words;
        }
    }
}
