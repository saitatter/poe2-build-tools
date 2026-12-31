// SPDX-License-Identifier: AGPL-3.0-only
//! Embedded Edge WebView2 host for `Sales` trade-site login & authenticated history fetch
//! matching `poe2/app/session.py` (`data/site_session`, host allowlist, never reading cookies or passwords).
#![allow(clippy::missing_transmute_annotations)]
use crate::session::{HistoryAnswer, SITE, allowed};
use std::path::PathBuf;
use std::sync::mpsc::Sender;

pub enum WebEvent {
    LoginClosed,
    History(HistoryAnswer),
    Note(String),
}

/// Open a small native Win32 window hosting Edge WebView2 on `pathofexile.com/login`
/// using the persistent profile folder `data/site_session`.
pub fn open_login(profile_dir: PathBuf, tx: Sender<WebEvent>) {
    #[cfg(windows)]
    {
        let _ = std::thread::Builder::new().name("sales-login-webview".to_owned()).spawn(move || {
            if let Err(err) = run_webview_login(profile_dir, tx.clone()) {
                let _ = tx.send(WebEvent::Note(format!("WebView2 login unavailable: {err}")));
            }
            let _ = tx.send(WebEvent::LoginClosed);
        });
    }
    #[cfg(not(windows))]
    {
        let _ = profile_dir;
        let _ = tx.send(WebEvent::Note("Embedded WebView2 login is Windows-only.".into()));
    }
}

/// Fetch `/api/trade2/history/poe2/<league>` using a hidden Edge WebView2 instance sharing
/// `data/site_session`, letting the page itself send the credentialed `fetch()`.
pub fn fetch_history(profile_dir: PathBuf, league: String, tx: Sender<WebEvent>) {
    #[cfg(windows)]
    {
        let _ = std::thread::Builder::new().name("sales-fetch-webview".to_owned()).spawn(move || match run_webview_fetch(profile_dir, &league) {
            Ok(ans) => {
                let _ = tx.send(WebEvent::History(ans));
            }
            Err(err) => {
                let _ = tx.send(WebEvent::History(HistoryAnswer { status: 0, body: err, wait: None }));
            }
        });
    }
    #[cfg(not(windows))]
    {
        let _ = (profile_dir, league);
        let _ = tx.send(WebEvent::History(HistoryAnswer { status: 0, body: "Windows-only".into(), wait: None }));
    }
}

#[cfg(windows)]
fn extract_host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let host_port = rest.split(['/', '?', '#']).next()?;
    let host = host_port.split(':').next()?;
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

#[cfg(windows)]
fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(windows)]
unsafe extern "system" fn wnd_proc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::UI::WindowsAndMessaging::{DefWindowProcW, PostQuitMessage, WM_DESTROY};
    if msg == WM_DESTROY {
        unsafe { PostQuitMessage(0) };
        return 0;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(windows)]
fn run_webview_login(profile_dir: PathBuf, tx: Sender<WebEvent>) -> Result<(), String> {
    use std::cell::RefCell;
    use std::rc::Rc;
    use webview2_com::Microsoft::Web::WebView2::Win32::{CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2Controller};
    use webview2_com::{
        CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler, ExecuteScriptCompletedHandler, NavigationCompletedEventHandler,
        NavigationStartingEventHandler,
    };
    use windows_core::{HSTRING, PCWSTR, PWSTR};
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW, MSG, RegisterClassW, SW_SHOW, ShowWindow, TranslateMessage, WNDCLASSW,
        WS_OVERLAPPEDWINDOW,
    };

    let _ = std::fs::create_dir_all(&profile_dir);
    unsafe {
        let _ = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
    }

    let class_name: Vec<u16> = "Poe2ToolsLoginWebView\0".encode_utf16().collect();
    let title_w: Vec<u16> = "Log in to pathofexile.com\0".encode_utf16().collect();
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: std::ptr::null_mut(),
        hIcon: std::ptr::null_mut(),
        hCursor: std::ptr::null_mut(),
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: class_name.as_ptr(),
    };
    let hwnd: HWND = unsafe {
        RegisterClassW(&wc);
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            title_w.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            120,
            80,
            1000,
            820,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        unsafe { CoUninitialize() };
        return Err("could not create login window".into());
    }
    unsafe { ShowWindow(hwnd, SW_SHOW) };

    let controller_slot: Rc<RefCell<Option<ICoreWebView2Controller>>> = Rc::new(RefCell::new(None));
    let controller_slot_c = controller_slot.clone();
    let user_data = HSTRING::from(profile_dir.as_os_str());
    let hwnd_raw = hwnd as isize;
    let env_handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |res, env| {
        if res.is_err() {
            return Ok(());
        }
        let Some(env) = env else { return Ok(()) };
        let tx_nav = tx.clone();
        let slot_ctrl = controller_slot_c.clone();
        let ctrl_handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |res, ctrl| {
            if res.is_err() {
                return Ok(());
            }
            let Some(ctrl) = ctrl else { return Ok(()) };
            let mut rc = RECT { left: 0, top: 0, right: 980, bottom: 780 };
            unsafe {
                let _ = GetClientRect(hwnd_raw as HWND, &mut rc);
                let _ = ctrl.SetBounds(std::mem::transmute::<RECT, _>(rc));
            }
            if let Ok(wv) = unsafe { ctrl.CoreWebView2() } {
                let tx_block = tx_nav.clone();
                let mut tok1 = 0i64;
                let nav_start = NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        let mut uri = PWSTR::null();
                        if unsafe { args.Uri(&mut uri) }.is_ok() && !uri.is_null() {
                            let s = unsafe { uri.to_string().unwrap_or_default() };
                            let ok = s.starts_with("about:") || (s.starts_with("https://") && extract_host(&s).is_some_and(|h| allowed(&h)));
                            if !ok {
                                let _ = unsafe { args.SetCancel(true) };
                                let host = extract_host(&s).unwrap_or(s);
                                let _ = tx_block.send(WebEvent::Note(format!("not opened, only the login pages are: {host}")));
                            }
                        }
                    }
                    Ok(())
                }));
                let _ = unsafe { wv.add_NavigationStarting(&nav_start, &mut tok1) };

                let mut tok2 = 0i64;
                let nav_done = NavigationCompletedEventHandler::create(Box::new(move |sender, _| {
                    if let Some(wv) = sender {
                        let mut uri = PWSTR::null();
                        if unsafe { wv.Source(&mut uri) }.is_ok() && !uri.is_null() {
                            let s = unsafe { uri.to_string().unwrap_or_default() };
                            if extract_host(&s).is_some_and(|h| h == "pathofexile.com" || h.ends_with(".pathofexile.com")) && !s.contains("/login") {
                                let js = HSTRING::from("!!document.querySelector('a[href*=\"/logout\"], form[action*=\"/logout\"]')");
                                let exec_cb = ExecuteScriptCompletedHandler::create(Box::new(move |_, result| {
                                    if result == "true" {
                                        unsafe {
                                            let _ = DestroyWindow(hwnd_raw as HWND);
                                        }
                                    }
                                    Ok(())
                                }));
                                let _ = unsafe { wv.ExecuteScript(PCWSTR(js.as_ptr()), &exec_cb) };
                            }
                        }
                    }
                    Ok(())
                }));
                let _ = unsafe { wv.add_NavigationCompleted(&nav_done, &mut tok2) };

                let start_url = HSTRING::from(format!("{SITE}/login"));
                let _ = unsafe { wv.Navigate(PCWSTR(start_url.as_ptr())) };
            }
            *slot_ctrl.borrow_mut() = Some(ctrl);
            Ok(())
        }));
        let _ = unsafe { env.CreateCoreWebView2Controller(std::mem::transmute::<isize, _>(hwnd_raw), &ctrl_handler) };
        Ok(())
    }));

    unsafe {
        CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), PCWSTR(user_data.as_ptr()), None, &env_handler).map_err(|e| format!("WebView2 init failed: {e}"))?;
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        drop(controller_slot);
        CoUninitialize();
    }
    Ok(())
}

#[cfg(windows)]
fn run_webview_fetch(profile_dir: PathBuf, league: &str) -> Result<HistoryAnswer, String> {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};
    use webview2_com::Microsoft::Web::WebView2::Win32::{CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2Controller};
    use webview2_com::{
        CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler, NavigationCompletedEventHandler, WebMessageReceivedEventHandler,
    };
    use windows_core::{HSTRING, PCWSTR, PWSTR};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, KillTimer, MSG, RegisterClassW, SetTimer, TranslateMessage, WM_TIMER, WNDCLASSW, WS_POPUP,
    };

    let _ = std::fs::create_dir_all(&profile_dir);
    unsafe {
        let _ = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
    }

    let class_name: Vec<u16> = "Poe2ToolsFetchWebView\0".encode_utf16().collect();
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: std::ptr::null_mut(),
        hIcon: std::ptr::null_mut(),
        hCursor: std::ptr::null_mut(),
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: class_name.as_ptr(),
    };
    let hwnd: HWND = unsafe {
        RegisterClassW(&wc);
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        unsafe { CoUninitialize() };
        return Err("could not create hidden fetch window".into());
    }
    unsafe { SetTimer(hwnd, 1, 45_000, None) };

    let answer: Arc<Mutex<Option<HistoryAnswer>>> = Arc::new(Mutex::new(None));
    let answer_c = answer.clone();
    let controller_slot: Rc<RefCell<Option<ICoreWebView2Controller>>> = Rc::new(RefCell::new(None));
    let controller_slot_c = controller_slot.clone();
    let api_path = format!("/api/trade2/history/poe2/{}", percent_encode(league));
    let user_data = HSTRING::from(profile_dir.as_os_str());
    let hwnd_raw = hwnd as isize;

    let env_handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |res, env| {
        if res.is_err() {
            return Ok(());
        }
        let Some(env) = env else { return Ok(()) };
        let ans_cb = answer_c.clone();
        let slot_ctrl = controller_slot_c.clone();
        let api_url = api_path.clone();
        let ctrl_handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |res, ctrl| {
            if res.is_err() {
                return Ok(());
            }
            let Some(ctrl) = ctrl else { return Ok(()) };
            if let Ok(wv) = unsafe { ctrl.CoreWebView2() } {
                let mut tok_msg = 0i64;
                let msg_cb = WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        let mut text = PWSTR::null();
                        if unsafe { args.TryGetWebMessageAsString(&mut text) }.is_ok() && !text.is_null() {
                            let s = unsafe { text.to_string().unwrap_or_default() };
                            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) {
                                *ans_cb.lock().unwrap() = Some(HistoryAnswer {
                                    status: v["status"].as_u64().unwrap_or(0) as u16,
                                    body: v["body"].as_str().unwrap_or("").to_owned(),
                                    wait: v["wait"].as_str().map(str::to_owned),
                                });
                            }
                            unsafe {
                                let _ = DestroyWindow(hwnd_raw as HWND);
                            }
                        }
                    }
                    Ok(())
                }));
                let _ = unsafe { wv.add_WebMessageReceived(&msg_cb, &mut tok_msg) };

                let mut tok_nav = 0i64;
                let fired = Rc::new(RefCell::new(false));
                let nav_cb = NavigationCompletedEventHandler::create(Box::new(move |sender, _| {
                    if *fired.borrow() {
                        return Ok(());
                    }
                    *fired.borrow_mut() = true;
                    if let Some(wv) = sender {
                        let script = format!(
                            r#"fetch({}, {{credentials: "include", headers: {{Accept: "application/json"}}}}).then(async r => {{
  window.chrome.webview.postMessage(JSON.stringify({{status: r.status, wait: r.headers.get("Retry-After"), body: await r.text()}}));
}}).catch(e => {{ window.chrome.webview.postMessage(JSON.stringify({{status: 0, body: String(e)}})); }});"#,
                            serde_json::to_string(&api_url).unwrap_or_default()
                        );
                        let js = HSTRING::from(script);
                        let _ = unsafe { wv.ExecuteScript(PCWSTR(js.as_ptr()), None) };
                    }
                    Ok(())
                }));
                let _ = unsafe { wv.add_NavigationCompleted(&nav_cb, &mut tok_nav) };

                let robots = HSTRING::from(format!("{SITE}/robots.txt"));
                let _ = unsafe { wv.Navigate(PCWSTR(robots.as_ptr())) };
            }
            *slot_ctrl.borrow_mut() = Some(ctrl);
            Ok(())
        }));
        let _ = unsafe { env.CreateCoreWebView2Controller(std::mem::transmute::<isize, _>(hwnd_raw), &ctrl_handler) };
        Ok(())
    }));

    unsafe {
        CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), PCWSTR(user_data.as_ptr()), None, &env_handler).map_err(|e| format!("WebView2 init failed: {e}"))?;
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_TIMER {
                let _ = DestroyWindow(hwnd);
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = KillTimer(hwnd, 1);
        drop(controller_slot);
        CoUninitialize();
    }
    answer.lock().unwrap().take().ok_or_else(|| "the site did not answer".to_owned())
}
