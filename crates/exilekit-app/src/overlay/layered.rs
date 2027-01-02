// SPDX-License-Identifier: AGPL-3.0-only
//! Pictures over the game that the mouse goes through.
use super::ScreenBox;
use image::RgbaImage;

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
