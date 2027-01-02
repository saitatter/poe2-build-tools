// SPDX-License-Identifier: AGPL-3.0-only
//! Following the game: looks at it again and again on a thread of its own, until the user ends it.
use super::{Backend, ScreenBox, backend, game, picture, set_backend};
use image::RgbImage;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

/// Calls `look` until `on` is cleared. It returns how long to wait before the next time, or None to end.
pub fn watch(name: &str, on: Arc<AtomicBool>, mut look: impl FnMut() -> Option<Duration> + Send + 'static) {
    let screen: Arc<dyn Backend> = backend();
    let _ = std::thread::Builder::new().name(name.into()).spawn(move || {
        set_backend(Some(screen)); // the one of the page, also in tests
        while on.load(Ordering::Acquire) {
            let Some(pause) = look() else { return };
            std::thread::sleep(pause);
        }
    });
}

/// The window of the game and a picture of it, None while it is not in front.
pub fn sight() -> Option<(ScreenBox, RgbImage)> {
    let place = game()?;
    Some((place, picture(place)?))
}
