// SPDX-License-Identifier: AGPL-3.0-only
//! Windows OS integration: foreground window check, mouse/key state, screen capture,
//! clipboard, single-instance IPC, native click-through layered overlay windows, and the
//! single user-permitted `Ctrl+C` on one press of Alt+E (or configured hotkey) in the game.
use image::{RgbImage, RgbaImage};
use std::cell::RefCell;
use std::sync::{Arc, RwLock};

/// Default price check hotkey: Alt+E (VK_MENU = 0x12, 'E' = 0x45).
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

/// The native handle of a window of the app, 0 when it has none.
pub fn native_handle(window: &gpui::Window) -> usize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get() as usize,
        _ => 0,
    }
}

/// Where a window of this size goes: at `at`, else in the middle of the screen that the window `beside` is on, and always whole on a screen.
#[cfg(windows)]
pub fn spot((w, h): (i32, i32), at: Option<(i32, i32)>, beside: usize) -> (i32, i32) {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, MonitorFromWindow};
    let all = unsafe {
        let screen = match at {
            Some((x, y)) => MonitorFromPoint(POINT { x: x + w / 2, y: y + 20 }, MONITOR_DEFAULTTONEAREST),
            None => MonitorFromWindow(beside as *mut core::ffi::c_void, MONITOR_DEFAULTTOPRIMARY),
        };
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..std::mem::zeroed() };
        if GetMonitorInfoW(screen, &mut info) == 0 {
            return at.unwrap_or((100, 100));
        }
        info.rcMonitor
    };
    let (x, y) = at.unwrap_or(((all.left + all.right - w) / 2, (all.top + all.bottom - h) / 2));
    (x.min(all.right - w).max(all.left), y.min(all.bottom - h).max(all.top))
}

#[cfg(not(windows))]
pub fn spot(_: (i32, i32), at: Option<(i32, i32)>, _: usize) -> (i32, i32) {
    at.unwrap_or((100, 100))
}

/// Gives a window another inner size in pixels, puts it at its `spot` and leaves the game in front. Returns where it is now.
/// `gpui::Window::resize` also activates the window, which takes the keyboard from the game.
#[cfg(windows)]
pub fn fit_behind(hwnd: usize, w: i32, h: i32, at: Option<(i32, i32)>, beside: usize) -> Option<(i32, i32)> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos};
    let outer = window_box(hwnd)?;
    let mut inner = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe {
        if GetClientRect(hwnd as *mut core::ffi::c_void, &mut inner) == 0 {
            return None;
        }
        let (w, h) = (w + outer.w - inner.right, h + outer.h - inner.bottom);
        let (x, y) = spot((w, h), at, beside);
        (SetWindowPos(hwnd as *mut core::ffi::c_void, std::ptr::null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE) != 0).then_some((x, y))
    }
}

#[cfg(not(windows))]
pub fn fit_behind(_: usize, _: i32, _: i32, _: Option<(i32, i32)>, _: usize) -> Option<(i32, i32)> {
    None
}

/// Where a window is on the screen.
#[cfg(windows)]
pub fn window_box(hwnd: usize) -> Option<ScreenBox> {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;
    let mut r = windows_sys::Win32::Foundation::RECT { left: 0, top: 0, right: 0, bottom: 0 };
    (unsafe { GetWindowRect(hwnd as *mut core::ffi::c_void, &mut r) } != 0).then(|| ScreenBox::new(r.left, r.top, r.right - r.left, r.bottom - r.top))
}

#[cfg(not(windows))]
pub fn window_box(_: usize) -> Option<ScreenBox> {
    None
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

/// Check if a rectangle `(x, y, w, h)` lies reasonably on a visible desktop monitor.
pub fn on_screen(x: i32, y: i32, w: i32, h: i32) -> bool {
    if w < 100 || h < 100 {
        return false;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN};
        let (vx, vy, vw, vh) = unsafe {
            (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN))
        };
        x + w > vx + 60 && x < vx + vw - 60 && y >= vy - 10 && y < vy + vh - 60
    }
    #[cfg(not(windows))]
    {
        x >= -200 && x < 10000 && y >= -10 && y < 10000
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

#[cfg(windows)]
pub struct Win32Backend;

#[cfg(windows)]
impl Backend for Win32Backend {
    fn front(&self) -> (usize, bool) {
        use windows_sys::Win32::System::Threading::GetCurrentProcessId;
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return (0, false);
            }
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            (hwnd as usize, pid == GetCurrentProcessId())
        }
    }

    fn mouse_pressed(&self) -> bool {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON};
        unsafe {
            (GetAsyncKeyState(i32::from(VK_LBUTTON)) as u16 & 0x8000) != 0
                || (GetAsyncKeyState(i32::from(VK_RBUTTON)) as u16 & 0x8000) != 0
                || (GetAsyncKeyState(i32::from(VK_MBUTTON)) as u16 & 0x8000) != 0
        }
    }

    fn key_down(&self, key: u32) -> bool {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
        unsafe { (GetAsyncKeyState(key as i32) as u16 & 0x8000) != 0 }
    }

    fn game_box(&self) -> Option<ScreenBox> {
        use windows_sys::Win32::Foundation::{POINT, RECT};
        use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, GetForegroundWindow, GetWindowTextW};
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return None;
            }
            let mut buf = [0u16; 256];
            let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if len <= 0 {
                return None;
            }
            let title = String::from_utf16_lossy(&buf[..len as usize]);
            if !GAME_TITLES.iter().any(|&t| title == t) {
                return None;
            }
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            if GetClientRect(hwnd, &mut rc) == 0 {
                return None;
            }
            let mut pt = POINT { x: 0, y: 0 };
            if ClientToScreen(hwnd, &mut pt) == 0 {
                return None;
            }
            let w = rc.right - rc.left;
            let h = rc.bottom - rc.top;
            (w > 0 && h > 0).then_some(ScreenBox::new(pt.x, pt.y, w, h))
        }
    }

    fn capture(&self, rect: ScreenBox) -> Option<RgbImage> {
        use windows_sys::Win32::Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits,
            ReleaseDC, SRCCOPY, SelectObject,
        };
        if rect.w <= 0 || rect.h <= 0 {
            return None;
        }
        unsafe {
            let hdc_screen = GetDC(std::ptr::null_mut());
            if hdc_screen.is_null() {
                return None;
            }
            let hdc_mem = CreateCompatibleDC(hdc_screen);
            let hbm = CreateCompatibleBitmap(hdc_screen, rect.w, rect.h);
            let old = SelectObject(hdc_mem, hbm);
            let ok = BitBlt(hdc_mem, 0, 0, rect.w, rect.h, hdc_screen, rect.x, rect.y, SRCCOPY) != 0;
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = rect.w;
            bmi.bmiHeader.biHeight = -rect.h; // top-down
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            let mut raw = vec![0u8; (rect.w as usize) * (rect.h as usize) * 4];
            let got = ok && GetDIBits(hdc_mem, hbm, 0, rect.h as u32, raw.as_mut_ptr().cast(), &mut bmi, DIB_RGB_COLORS) != 0;
            SelectObject(hdc_mem, old);
            DeleteObject(hbm);
            DeleteDC(hdc_mem);
            ReleaseDC(std::ptr::null_mut(), hdc_screen);
            if !got {
                return None;
            }
            let mut rgb = Vec::with_capacity((rect.w as usize) * (rect.h as usize) * 3);
            for px in raw.as_chunks::<4>().0 {
                rgb.push(px[2]);
                rgb.push(px[1]);
                rgb.push(px[0]);
            }
            RgbImage::from_raw(rect.w as u32, rect.h as u32, rgb)
        }
    }

    fn send_copy(&self) -> bool {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_CONTROL};
        let key = |vk: u16, up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 } },
        };
        let events = [key(VK_CONTROL, false), key(0x43, false), key(0x43, true), key(VK_CONTROL, true)];
        unsafe { SendInput(events.len() as u32, events.as_ptr(), std::mem::size_of::<INPUT>() as i32) == events.len() as u32 }
    }

    fn cursor_pos(&self) -> (i32, i32) {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let mut pt = POINT { x: 0, y: 0 };
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        (pt.x, pt.y)
    }

    fn clipboard_seq(&self) -> u32 {
        use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;
        unsafe { GetClipboardSequenceNumber() }
    }

    fn clipboard_text(&self) -> Option<String> {
        use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
        use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
        const CF_UNICODETEXT: u32 = 13;
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return None;
            }
            let handle = GetClipboardData(CF_UNICODETEXT);
            let out = if !handle.is_null() {
                let ptr = GlobalLock(handle) as *const u16;
                if ptr.is_null() {
                    None
                } else {
                    let mut len = 0usize;
                    while *ptr.add(len) != 0 {
                        len += 1;
                    }
                    let slice = std::slice::from_raw_parts(ptr, len);
                    let s = String::from_utf16_lossy(slice);
                    GlobalUnlock(handle);
                    Some(s)
                }
            } else {
                None
            };
            CloseClipboard();
            out
        }
    }

    fn set_clipboard_text(&self, text: &str) -> bool {
        use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
        use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
        const CF_UNICODETEXT: u32 = 13;
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = wide.len() * 2;
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return false;
            }
            EmptyClipboard();
            let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes);
            let ok = if !hmem.is_null() {
                let ptr = GlobalLock(hmem) as *mut u16;
                if !ptr.is_null() {
                    std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
                    GlobalUnlock(hmem);
                    !SetClipboardData(CF_UNICODETEXT, hmem).is_null()
                } else {
                    false
                }
            } else {
                false
            };
            CloseClipboard();
            ok
        }
    }

    fn clipboard_image(&self) -> Option<RgbImage> {
        use windows_sys::Win32::Graphics::Gdi::BITMAPINFOHEADER;
        use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
        use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
        const CF_DIB: u32 = 8;
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return None;
            }
            let handle = GetClipboardData(CF_DIB);
            let out = if !handle.is_null() {
                let ptr = GlobalLock(handle) as *const u8;
                let res = if !ptr.is_null() {
                    let hdr = *(ptr as *const BITMAPINFOHEADER);
                    let w = hdr.biWidth;
                    let h_abs = hdr.biHeight.unsigned_abs();
                    let top_down = hdr.biHeight < 0;
                    let bpp = hdr.biBitCount;
                    if w > 0 && h_abs > 0 && (bpp == 24 || bpp == 32) {
                        let color_bytes = (hdr.biClrUsed as usize) * 4;
                        let px_ptr = ptr.add(hdr.biSize as usize + color_bytes);
                        let stride = ((w as usize) * (bpp as usize)).div_ceil(32) * 4;
                        let mut rgb = vec![0u8; (w as usize) * (h_abs as usize) * 3];
                        for y in 0..h_abs as usize {
                            let src_y = if top_down { y } else { h_abs as usize - 1 - y };
                            let row = std::slice::from_raw_parts(px_ptr.add(src_y * stride), stride);
                            let step = (bpp / 8) as usize;
                            for x in 0..w as usize {
                                let dst = (y * (w as usize) + x) * 3;
                                rgb[dst] = row[x * step + 2];
                                rgb[dst + 1] = row[x * step + 1];
                                rgb[dst + 2] = row[x * step];
                            }
                        }
                        RgbImage::from_raw(w as u32, h_abs, rgb)
                    } else {
                        None
                    }
                } else {
                    None
                };
                GlobalUnlock(handle);
                res
            } else {
                None
            };
            CloseClipboard();
            out
        }
    }

    fn leave_out(&self, hwnd: usize) -> bool {
        use windows_sys::Win32::UI::WindowsAndMessaging::SetWindowDisplayAffinity;
        const WDA_EXCLUDEFROMCAPTURE: u32 = 0x11;
        hwnd != 0 && unsafe { SetWindowDisplayAffinity(hwnd as _, WDA_EXCLUDEFROMCAPTURE) != 0 }
    }

    fn open_url(&self, url: &str) -> bool {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let op: Vec<u16> = "open\0".encode_utf16().collect();
        let target: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe { ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), target.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) as isize > 32 }
    }
}

/// Native click-through transparent topmost Win32 layered window (`UpdateLayeredWindow`)
/// used by `PriceTags` and `MapMarks` to draw directly over Path of Exile 2 without stealing focus.
pub struct LayeredWindow {
    #[cfg(windows)]
    tx: Option<std::sync::mpsc::Sender<LayeredCmd>>,
    #[cfg(not(windows))]
    _phantom: (),
}

#[cfg(windows)]
enum LayeredCmd {
    Show { rect: ScreenBox, image: RgbaImage, exclude_capture: bool },
    Hide,
    Close,
}

impl LayeredWindow {
    pub fn new(title: &'static str) -> Self {
        #[cfg(windows)]
        {
            let (tx, rx) = std::sync::mpsc::channel::<LayeredCmd>();
            std::thread::Builder::new().name(format!("overlay-{title}")).spawn(move || run_layered_loop(title, rx)).ok();
            LayeredWindow { tx: Some(tx) }
        }
        #[cfg(not(windows))]
        {
            let _ = title;
            LayeredWindow { _phantom: () }
        }
    }

    pub fn show(&self, rect: ScreenBox, image: RgbaImage, exclude_capture: bool) {
        #[cfg(windows)]
        if let Some(tx) = &self.tx {
            let _ = tx.send(LayeredCmd::Show { rect, image, exclude_capture });
        }
        #[cfg(not(windows))]
        {
            let _ = (rect, image, exclude_capture);
        }
    }

    pub fn hide(&self) {
        #[cfg(windows)]
        if let Some(tx) = &self.tx {
            let _ = tx.send(LayeredCmd::Hide);
        }
    }
}

impl Drop for LayeredWindow {
    fn drop(&mut self) {
        #[cfg(windows)]
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(LayeredCmd::Close);
        }
    }
}

#[cfg(windows)]
fn run_layered_loop(title: &str, rx: std::sync::mpsc::Receiver<LayeredCmd>) {
    use windows_sys::Win32::Foundation::{COLORREF, POINT, SIZE};
    use windows_sys::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
        GetDC, ReleaseDC, SelectObject,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, HWND_TOPMOST, MSG, PM_REMOVE, PeekMessageW, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowDisplayAffinity, SetWindowPos, ShowWindow, TranslateMessage, ULW_ALPHA, UpdateLayeredWindow, WNDCLASSW,
        WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };

    let class_name: Vec<u16> = format!("ExileKitOverlay_{title}\0").encode_utf16().collect();
    let title_w: Vec<u16> = format!("{title}\0").encode_utf16().collect();
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(DefWindowProcW),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: std::ptr::null_mut(),
        hIcon: std::ptr::null_mut(),
        hCursor: std::ptr::null_mut(),
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: class_name.as_ptr(),
    };
    unsafe {
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            title_w.as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        let mut msg: MSG = std::mem::zeroed();
        loop {
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            match rx.recv_timeout(std::time::Duration::from_millis(20)) {
                Ok(LayeredCmd::Close) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                Ok(LayeredCmd::Hide) => {
                    ShowWindow(hwnd, SW_HIDE);
                }
                Ok(LayeredCmd::Show { rect, image, exclude_capture }) => {
                    if exclude_capture {
                        SetWindowDisplayAffinity(hwnd, 0x11);
                    }
                    let (w, h) = (image.width() as i32, image.height() as i32);
                    if w <= 0 || h <= 0 {
                        ShowWindow(hwnd, SW_HIDE);
                        continue;
                    }
                    let hdc_screen = GetDC(std::ptr::null_mut());
                    let hdc_mem = CreateCompatibleDC(hdc_screen);
                    let mut bmi: BITMAPINFO = std::mem::zeroed();
                    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                    bmi.bmiHeader.biWidth = w;
                    bmi.bmiHeader.biHeight = -h;
                    bmi.bmiHeader.biPlanes = 1;
                    bmi.bmiHeader.biBitCount = 32;
                    bmi.bmiHeader.biCompression = BI_RGB;
                    let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
                    let hbm = CreateDIBSection(hdc_screen, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
                    if !hbm.is_null() && !bits.is_null() {
                        let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (w as usize) * (h as usize) * 4);
                        for (src_px, dst_px) in image.pixels().zip(dst.as_chunks_mut::<4>().0) {
                            let [r, g, b, a] = src_px.0;
                            let af = u16::from(a);
                            dst_px[0] = ((u16::from(b) * af) / 255) as u8;
                            dst_px[1] = ((u16::from(g) * af) / 255) as u8;
                            dst_px[2] = ((u16::from(r) * af) / 255) as u8;
                            dst_px[3] = a;
                        }
                        let old = SelectObject(hdc_mem, hbm);
                        let pt_dst = POINT { x: rect.x, y: rect.y };
                        let sz = SIZE { cx: w, cy: h };
                        let pt_src = POINT { x: 0, y: 0 };
                        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
                        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                        SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                        UpdateLayeredWindow(hwnd, hdc_screen, &pt_dst, &sz, hdc_mem, &pt_src, COLORREF::default(), &blend, ULW_ALPHA);
                        SelectObject(hdc_mem, old);
                        DeleteObject(hbm);
                    }
                    DeleteDC(hdc_mem);
                    ReleaseDC(std::ptr::null_mut(), hdc_screen);
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
        DestroyWindow(hwnd);
    }
}

/// Single-instance local IPC using TCP loopback port stored in a lockfile (works reliably across
/// Windows & tests without needing admin rights or named-pipe blocking issues).
pub struct InstanceServer {
    stop: Arc<std::sync::atomic::AtomicBool>,
    addr_file: std::path::PathBuf,
}

impl InstanceServer {
    pub fn listen(name: &str, on_message: impl Fn(String) + Send + 'static) -> Option<Self> {
        use std::io::Read;
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").ok()?;
        let port = listener.local_addr().ok()?.port();
        listener.set_nonblocking(true).ok()?;
        let addr_file = instance_path(name);
        std::fs::write(&addr_file, port.to_string()).ok()?;
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop_c = stop.clone();
        std::thread::Builder::new()
            .name("instance-ipc".into())
            .spawn(move || {
                while !stop_c.load(std::sync::atomic::Ordering::Acquire) {
                    if let Ok((mut stream, _)) = listener.accept() {
                        let mut buf = String::new();
                        let _ = stream.read_to_string(&mut buf);
                        let msg = buf.trim().to_owned();
                        if !msg.is_empty() {
                            on_message(msg);
                        }
                    } else {
                        std::thread::sleep(std::time::Duration::from_millis(30));
                    }
                }
            })
            .ok()?;
        Some(InstanceServer { stop, addr_file })
    }
}

impl Drop for InstanceServer {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Release);
        let _ = std::fs::remove_file(&self.addr_file);
    }
}

fn instance_path(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("{name}.port"))
}

/// Ask an already-open window to switch to `page` (and optional `tab`), returning true if delivered.
pub fn show_open(page: &str, tab: Option<&str>, name: &str) -> bool {
    use std::io::Write;
    use std::net::{SocketAddr, TcpStream};
    let Ok(text) = std::fs::read_to_string(instance_path(name)) else {
        return false;
    };
    let Ok(port) = text.trim().parse::<u16>() else {
        return false;
    };
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(400)) else {
        return false;
    };
    let payload = serde_json::json!({"page": page, "tab": tab}).to_string();
    stream.write_all(payload.as_bytes()).is_ok()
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
