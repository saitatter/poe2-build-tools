#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use gpui::{App, Bounds, WindowBounds, WindowOptions, prelude::*, px, size};
use poe2::{config, stash_jobs};
use poe2_app::{look, overlay, window::AppWindow};
use std::io::Write;
use std::sync::mpsc;

const INSTANCE_NAME: &str = "poe2-tools-main";

fn install_panic_log(home: &std::path::Path) {
    let log_path = home.join("data").join("app.log");
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(parent) = log_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&log_path) {
            let _ = writeln!(f, "[{}] panic: {info}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
        }
        prev(info);
    }));
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let initial_page = args.first().cloned().unwrap_or_else(|| "stash".into());
    let initial_tab = args.get(1).map(String::as_str);

    // Single-instance check: if an instance is already running, tell it to switch pages and exit.
    if overlay::show_open(&initial_page, initial_tab, INSTANCE_NAME) {
        return;
    }

    let home = poe2::program::home();
    let settings = config::Settings::of(&home).unwrap_or_else(|e| {
        eprintln!("config error: {e}");
        std::process::exit(1);
    });
    install_panic_log(&settings.home);

    let (ipc_tx, ipc_rx) = mpsc::channel::<String>();
    let _server = overlay::InstanceServer::listen(INSTANCE_NAME, move |msg| {
        let _ = ipc_tx.send(msg);
    });

    let opts = stash_jobs::options(&look::options_path(&settings.home.join("data")));
    let bounds = opts
        .extra
        .get("window")
        .and_then(|v| v.as_array())
        .filter(|a| a.len() == 4)
        .and_then(|a| Some((a[0].as_i64()? as i32, a[1].as_i64()? as i32, a[2].as_i64()? as i32, a[3].as_i64()? as i32)))
        .filter(|&(x, y, w, h)| overlay::on_screen(x, y, w, h))
        .map(|(x, y, w, h)| WindowBounds::Windowed(Bounds::new(gpui::point(px(x as f32), px(y as f32)), size(px(w as f32), px(h as f32)))));

    gpui_platform::application().run(move |cx: &mut App| {
        look::load_fontin_font(cx, &settings.home);
        let win_opts = WindowOptions {
            window_bounds: bounds.or_else(|| Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1280.0), px(820.0)), cx)))),
            ..WindowOptions::default()
        };
        let page = initial_page.clone();
        let settings_c = settings.clone();
        cx.open_window(win_opts, move |_, cx| cx.new(|cx| AppWindow::new(settings_c, page, Some(ipc_rx), cx))).detach();
    });
}
