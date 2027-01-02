// SPDX-License-Identifier: AGPL-3.0-only
//! The price check key of the user.

/// Ctrl, Alt and Shift.
const MODIFIERS: [u32; 3] = [0x11, 0x12, 0x10];
/// Seconds in which the price check key has to be let go. The game gets its Ctrl+C only then, because with Shift or Alt still down it
/// would be another key; after a longer hold the mouse is somewhere else, as in a Shift+click that follows.
const LONGEST_PRESS: f64 = 0.6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    Nothing,
    /// The key went down.
    Began,
    /// It was let go in time.
    Done,
}

/// The price check key: the letter has to go down while exactly its modifiers are held. Neither a modifier that is pressed later nor
/// one that stays down starts anything.
#[derive(Debug, Clone, Default)]
pub struct Hotkey {
    /// Modifiers first, as `stash_jobs::hotkey` gives them.
    keys: Vec<u32>,
    was_down: bool,
    began: Option<f64>,
}

impl Hotkey {
    pub fn new(keys: Vec<u32>) -> Self {
        Hotkey { keys, was_down: true, began: None } // what is down already is no press
    }

    pub fn forget(&mut self) {
        self.began = None;
    }

    pub fn look(&mut self, now: f64, down: impl Fn(u32) -> bool) -> Press {
        let Some((&main, held)) = self.keys.split_last() else { return Press::Nothing };
        let before = std::mem::replace(&mut self.was_down, down(main));
        if self.was_down && !before && MODIFIERS.iter().all(|key| down(*key) == held.contains(key)) {
            self.began = Some(now);
            return Press::Began;
        }
        let Some(began) = self.began else { return Press::Nothing };
        if now - began > LONGEST_PRESS {
            self.began = None;
        } else if !self.keys.iter().any(|&key| down(key)) {
            self.began = None;
            return Press::Done;
        }
        Press::Nothing
    }
}

#[test]
fn only_the_price_check_key_itself_starts_a_price_check() {
    const SHIFT: u32 = 0x10;
    const F: u32 = 0x46;
    let run = |steps: &[(f64, &[u32])]| {
        let mut key = Hotkey::new(exilekit::stash_jobs::hotkey("Shift+F").unwrap().1);
        key.look(-1.0, |_| false);
        steps.iter().map(|(now, down)| key.look(*now, |k| down.contains(&k))).filter(|press| *press != Press::Nothing).collect::<Vec<_>>()
    };
    assert_eq!(run(&[(0.0, &[SHIFT]), (0.1, &[SHIFT, F]), (0.2, &[SHIFT]), (0.3, &[])]), [Press::Began, Press::Done]);
    assert_eq!(run(&[(0.0, &[SHIFT]), (0.3, &[])]), [], "a Shift+click");
    assert_eq!(run(&[(0.0, &[F]), (0.1, &[F, SHIFT]), (0.2, &[])]), [], "F was down before");
    assert_eq!(run(&[(0.0, &[SHIFT, 0x11, F]), (0.2, &[])]), [], "Ctrl+Shift+F is another key");
    assert_eq!(run(&[(0.0, &[SHIFT, F]), (0.2, &[SHIFT]), (1.5, &[SHIFT]), (1.6, &[])]), [Press::Began], "Shift stays down for a click");
}
