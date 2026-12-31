// SPDX-License-Identifier: AGPL-3.0-only
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use exilekit::{config, stash_jobs};
use exilekit_app::{look, overlay, window::AppWindow};
use gpui::{App, Bounds, WindowBounds, WindowOptions, prelude::*, px, size};
use serde_json::{Map, json};
use std::io::Write;
use std::sync::mpsc;

const INSTANCE_NAME: &str = "exilekit-main";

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

    let home = exilekit::program::home();
    let settings = config::Settings::of(&home).unwrap_or_else(|e| {
        eprintln!("config error: {e}");
        std::process::exit(1);
    });
    install_panic_log(&settings.home);

    let (ipc_tx, ipc_rx) = mpsc::channel::<String>();
    let _server = overlay::InstanceServer::listen(INSTANCE_NAME, move |msg| {
        let _ = ipc_tx.send(msg);
    });

    let opts_file = look::options_path(&settings.home.join("data"));
    let opts = stash_jobs::options(&opts_file);
    let whole = opts.extra.get("whole").and_then(|v| v.as_bool()).unwrap_or(false);
    let saved_rect = opts
        .extra
        .get("window")
        .and_then(|v| v.as_array())
        .filter(|a| a.len() == 4)
        .and_then(|a| Some((a[0].as_i64()? as i32, a[1].as_i64()? as i32, a[2].as_i64()? as i32, a[3].as_i64()? as i32)))
        .filter(|&(x, y, w, h)| overlay::on_screen(x, y, w, h))
        .map(|(x, y, w, h)| Bounds::new(gpui::point(px(x as f32), px(y as f32)), size(px(w as f32), px(h as f32))));

    gpui_platform::application().run(move |cx: &mut App| {
        look::load_fontin_font(cx, &settings.home);
        let rect = saved_rect.unwrap_or_else(|| Bounds::centered(None, size(px(1560.0), px(1040.0)), cx));
        let win_opts = WindowOptions {
            window_bounds: Some(if whole { WindowBounds::Maximized(rect) } else { WindowBounds::Windowed(rect) }),
            titlebar: Some(gpui::TitlebarOptions { title: Some(exilekit::program::NAME.into()), ..Default::default() }),
            ..WindowOptions::default()
        };
        let page = initial_page.clone();
        let settings_c = settings.clone();
        let opts_save = opts_file.clone();
        cx.open_window(win_opts, move |window, cx| {
            let view = cx.new(|cx| AppWindow::new(settings_c, page, Some(ipc_rx), cx));
            let view_close = view.clone();
            window.on_window_should_close(cx, move |window, cx| {
                let b = window.bounds();
                let rect = [
                    f32::from(b.origin.x).round() as i32,
                    f32::from(b.origin.y).round() as i32,
                    f32::from(b.size.width).round() as i32,
                    f32::from(b.size.height).round() as i32,
                ];
                let mut m = Map::new();
                m.insert("window".into(), json!(rect));
                let _ = stash_jobs::remember(&opts_save, &m);
                view_close.update(cx, |win, _| win.shutdown());
                true
            });
            view
        })
        .detach();
    });
}
