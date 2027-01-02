// SPDX-License-Identifier: AGPL-3.0-only
//! Windows OS integration: foreground window check, mouse/key state, screen capture,
//! clipboard, and the single user-permitted `Ctrl+C` on one press of Alt+E (or configured hotkey) in the game.
use image::RgbImage;
use std::cell::RefCell;
use std::sync::{Arc, RwLock};

mod instance;
mod keys;
mod layered;
mod place;
mod watch;
#[cfg(windows)]
mod win32;

pub use instance::{InstanceServer, show_open};
pub use keys::{Hotkey, Press};
pub use layered::LayeredWindow;
pub use place::{fit_behind, native_handle, on_screen, spot, window_box};
pub use watch::{sight, watch};
#[cfg(windows)]
pub use win32::Win32Backend;

/// The titles that the window of the game has.
pub const GAME_TITLES: &[&str] = &["Path of Exile 2", "Path of Exile"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenBox {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl ScreenBox {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        ScreenBox { x, y, w, h }
    }

    pub fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
}

/// Abstracted OS backend so tests can run completely offline without touching the real screen,
/// clipboard, mouse, or sending any input.
pub trait Backend: Send + Sync {
    /// `(hwnd, belongs_to_this_process)` of the current foreground window.
    fn front(&self) -> (usize, bool);
    /// Whether any mouse button (left/right/middle) is currently held down.
    fn mouse_pressed(&self) -> bool;
    /// Whether the key with this virtual-key code is down.
    fn key_down(&self, key: u32) -> bool;
    /// Client rectangle of the PoE2 game window in screen coordinates, if it is the foreground window.
    fn game_box(&self) -> Option<ScreenBox>;
    /// Capture a screen rectangle via BitBlt.
    fn capture(&self, rect: ScreenBox) -> Option<RgbImage>;
    /// Send ONE `Ctrl+C` to the foreground game window (only called once per user hotkey press).
    fn send_copy(&self) -> bool;
    /// Current cursor position in screen pixels.
    fn cursor_pos(&self) -> (i32, i32);
    /// Windows clipboard sequence number (increments on every clipboard write).
    fn clipboard_seq(&self) -> u32;
    /// Read Unicode text from clipboard.
    fn clipboard_text(&self) -> Option<String>;
    /// Write Unicode text to clipboard.
    fn set_clipboard_text(&self, text: &str) -> bool;
    /// Read an RGB image from clipboard (e.g. PrintScreen).
    fn clipboard_image(&self) -> Option<RgbImage>;
    /// Mark a window HWND as excluded from screen capture (`WDA_EXCLUDEFROMCAPTURE`).
    fn leave_out(&self, hwnd: usize) -> bool;
    /// Open a URL in the user's default browser.
    fn open_url(&self, url: &str) -> bool;
}

/// Global backend hook (defaults to `Win32Backend` on Windows, `NoopBackend` elsewhere),
/// with thread-local override so parallel unit tests never interfere with each other.
static BACKEND: RwLock<Option<Arc<dyn Backend>>> = RwLock::new(None);
thread_local! {
    static LOCAL_BACKEND: RefCell<Option<Arc<dyn Backend>>> = const { RefCell::new(None) };
}

pub fn backend() -> Arc<dyn Backend> {
    if let Some(local) = LOCAL_BACKEND.with(|cell| cell.borrow().clone()) {
        return local;
    }
    if let Ok(guard) = BACKEND.read()
        && let Some(b) = guard.as_ref()
    {
        return b.clone();
    }
    #[cfg(windows)]
    {
        Arc::new(Win32Backend)
    }
    #[cfg(not(windows))]
    {
        Arc::new(NoopBackend)
    }
}

pub fn set_backend(custom: Option<Arc<dyn Backend>>) {
    LOCAL_BACKEND.with(|cell| {
        *cell.borrow_mut() = custom;
    });
}

pub fn front() -> (usize, bool) {
    backend().front()
}

pub fn pressed() -> bool {
    backend().mouse_pressed()
}

pub fn key_down(key: u32) -> bool {
    backend().key_down(key)
}

pub fn game() -> Option<ScreenBox> {
    backend().game_box()
}

pub fn picture(rect: ScreenBox) -> Option<RgbImage> {
    backend().capture(rect)
}

/// Sends ONE Ctrl+C to the game when invoked by a single user press of the price-check key.
pub fn copy() -> bool {
    backend().send_copy()
}

pub fn cursor_pos() -> (i32, i32) {
    backend().cursor_pos()
}

pub fn clipboard_change() -> u32 {
    backend().clipboard_seq()
}

pub fn clipboard_text() -> Option<String> {
    backend().clipboard_text()
}

pub fn set_clipboard_text(text: &str) -> bool {
    backend().set_clipboard_text(text)
}

pub fn clipboard_image() -> Option<RgbImage> {
    backend().clipboard_image()
}

pub fn leave_out(hwnd: usize) -> bool {
    backend().leave_out(hwnd)
}

pub fn open_url(url: &str) -> bool {
    backend().open_url(url)
}

/// Lets the game and the window go before this thread, for long calculations.
pub fn calm_thread() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
        // SAFETY: the handle of the current thread is always valid and is not closed.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
    }
}

pub struct NoopBackend;

impl Backend for NoopBackend {
    fn front(&self) -> (usize, bool) {
        (0, false)
    }
    fn mouse_pressed(&self) -> bool {
        false
    }
    fn key_down(&self, _: u32) -> bool {
        false
    }
    fn game_box(&self) -> Option<ScreenBox> {
        None
    }
    fn capture(&self, _: ScreenBox) -> Option<RgbImage> {
        None
    }
    fn send_copy(&self) -> bool {
        false
    }
    fn cursor_pos(&self) -> (i32, i32) {
        (0, 0)
    }
    fn clipboard_seq(&self) -> u32 {
        0
    }
    fn clipboard_text(&self) -> Option<String> {
        None
    }
    fn set_clipboard_text(&self, _: &str) -> bool {
        false
    }
    fn clipboard_image(&self) -> Option<RgbImage> {
        None
    }
    fn leave_out(&self, _: usize) -> bool {
        false
    }
    fn open_url(&self, _: &str) -> bool {
        false
    }
}
