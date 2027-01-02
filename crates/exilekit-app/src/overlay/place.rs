// SPDX-License-Identifier: AGPL-3.0-only
//! Where the windows of the app are and go.
use super::ScreenBox;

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
