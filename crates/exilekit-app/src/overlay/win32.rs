// SPDX-License-Identifier: AGPL-3.0-only
//! The real screen, mouse, keys and clipboard.
use super::{Backend, GAME_TITLES, ScreenBox};
use image::RgbImage;

pub struct Win32Backend;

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
