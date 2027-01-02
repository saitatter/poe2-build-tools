// SPDX-License-Identifier: AGPL-3.0-only
//! Offline integration tests of `exilekit-app`.
//! No real windows, screen, clipboard, network, or Path of Building installation are used.
use exilekit::{
    config,
    expedition::{self, Marks, Target, follow::Follow},
    stash_jobs, stash_tab, store,
    trade::sales::Ledger,
};
use exilekit_app::{
    card::{self, Rect},
    expedition::ExpeditionState,
    look::Rates,
    map_marks::{self, MapMarks, SeenMap, Watch},
    overlay::{self, Backend, InstanceServer, ScreenBox},
    pages::{SettingsForm, ToDoState, WealthState, assistant_command},
    plate,
    price_panel::{Offer, PricePanelState, between},
    price_tags::{ChoiceRow, PriceTagsState, StripImage, moved},
    session::{self, HistoryAnswer, Session},
    stash_state::StashState,
    upkeep::{AGAIN, BY, Upkeep, UpkeepAction},
    waystones::{self, WaystonesState},
    window::all_button_explanations,
};
use image::{Rgb, RgbImage};
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;
use tempfile::tempdir;

const RING: &str = "Item Class: Rings\nRarity: Rare\nDire Loop\nRuby Ring\n--------\nItem Level: 80\n--------\n+30(20-40) to maximum Life";
const BOW: &str = "Item Class: Bows\nRarity: Magic\nLong Bow\n--------\nItem Level: 81\n--------\nUnidentified (Tier 3)";

struct FakeBackend {
    front: Mutex<(usize, bool)>,
    mouse_down: Mutex<bool>,
    cursor: Mutex<(i32, i32)>,
    copied: Mutex<Vec<String>>,
    screen: Mutex<Option<RgbImage>>,
}

impl FakeBackend {
    fn new() -> Self {
        FakeBackend { front: Mutex::new((7, false)), mouse_down: Mutex::new(false), cursor: Mutex::new((0, 0)), copied: Mutex::new(vec![]), screen: Mutex::new(None) }
    }
}

impl Backend for FakeBackend {
    fn front(&self) -> (usize, bool) {
        *self.front.lock().unwrap()
    }
    fn mouse_pressed(&self) -> bool {
        *self.mouse_down.lock().unwrap()
    }
    fn key_down(&self, _: u32) -> bool {
        false
    }
    fn game_box(&self) -> Option<ScreenBox> {
        Some(ScreenBox::new(0, 0, 2560, 1440))
    }
    fn capture(&self, r: ScreenBox) -> Option<RgbImage> {
        if let Some(screen) = self.screen.lock().unwrap().as_ref() {
            if (r.x, r.y, r.w, r.h) == (0, 0, 2560, 1440) {
                return Some(screen.clone());
            }
            let at = |x: u32, y: u32| screen.get_pixel_checked(x + r.x as u32, y + r.y as u32).copied().unwrap_or(Rgb([0, 0, 0]));
            return Some(RgbImage::from_fn(r.w as u32, r.h as u32, at));
        }
        Some(RgbImage::from_pixel(r.w.max(1) as u32, r.h.max(1) as u32, Rgb([0, 0, 0])))
    }
    fn send_copy(&self) -> bool {
        false
    }
    fn cursor_pos(&self) -> (i32, i32) {
        *self.cursor.lock().unwrap()
    }
    fn clipboard_seq(&self) -> u32 {
        self.copied.lock().unwrap().len() as u32
    }
    fn clipboard_text(&self) -> Option<String> {
        self.copied.lock().unwrap().last().cloned()
    }
    fn set_clipboard_text(&self, text: &str) -> bool {
        self.copied.lock().unwrap().push(text.to_owned());
        true
    }
    fn clipboard_image(&self) -> Option<RgbImage> {
        None
    }
    fn leave_out(&self, _: usize) -> bool {
        true
    }
    fn open_url(&self, _: &str) -> bool {
        true
    }
}

#[test]
fn every_button_is_explained_and_mcp_command_names_server() {
    let buttons = all_button_explanations();
    assert!(!buttons.is_empty());
    for (label, help) in &buttons {
        assert!(!label.trim().is_empty(), "empty button label");
        assert!(!help.trim().is_empty(), "button {label} has no explanation");
    }
    let tmp = tempdir().unwrap();
    let cmd = assistant_command(tmp.path());
    assert!(cmd.starts_with("claude mcp add --scope user pob -- "));
    assert!(cmd.ends_with(" mcp"));
}

#[test]
fn plate_header_fallback_ligature_spans_and_wrap() {
    let mut asked = vec![];
    let found = plate::header_assets("Rare", true, |name| {
        asked.push(name.to_owned());
        name != "runicitemsheaderrareleft"
    });
    assert_eq!(found, Some(["itemsheaderrareleft".into(), "itemsheaderraremiddle".into(), "itemsheaderrareright".into()]));
    assert_eq!(asked.last().map(String::as_str), Some("itemsheaderrareright"));

    assert_eq!(plate::whole("Suffix of Life"), "Suf\u{200c}f\u{200c}ix of Life");

    let line = plate::spans("Adds 5(4-6) to 9(8-11) \u{e000}Critical Hit\u{e001} Damage", plate::BLUE);
    let max_w = "Adds 5(4-6) to 9(8-11) Crit".len() as f64;
    let broken = plate::wrap(&line, |s| s.len() as f64, max_w);
    assert_eq!(broken.len(), 2);
    let linked_words: Vec<&str> = broken[1].iter().filter(|s| s.linked).map(|s| s.text.as_str()).collect();
    assert_eq!(linked_words, vec!["Critical", " ", "Hit"]);
    let rejoined: String = broken.iter().map(|p| plate::plain(p)).collect();
    assert_eq!(rejoined, "Adds 5(4-6) to 9(8-11)Critical Hit Damage");
    assert!(broken[0].iter().any(|s| s.text == "(4-6)" && s.color == plate::RANGE && !s.linked));
}

#[test]
fn card_spot_placement_matches_python() {
    let room = Rect::new(0, 50, 1000, 700);
    let cases = [
        ("above", Rect::new(500, 600, 50, 50), 300, (305, 294)),
        ("below", Rect::new(500, 100, 50, 50), 300, (305, 155)),
        ("at the right", Rect::new(100, 300, 50, 200), 600, (155, 100)),
        ("inside the page", Rect::new(0, 700, 50, 50), 300, (0, 394)),
    ];
    for (name, anchor, high, (wx, wy)) in cases {
        let put = card::spot(anchor, 440, high, room);
        assert!((put.x - wx).abs() <= 1 && (put.y - wy).abs() <= 1, "{name}: got ({}, {}) expected ({wx}, {wy})", put.x, put.y);
        assert_eq!(put.h, high, "{name} height");
        assert!(room.contains_rect(&put), "{name} inside room");
        assert!(!put.intersects(&anchor), "{name} must not cover anchor");
    }
    let anchor = Rect::new(330, 300, 50, 50);
    let tight = card::spot(anchor, 440, 650, Rect::new(0, 50, 700, 700));
    assert!(!tight.intersects(&anchor));
    assert!(tight.h < 650);
}

#[test]
fn price_panel_sorting_persistence_toggles_rates_and_close() {
    let tmp = tempdir().unwrap();
    let data = tmp.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    let fake = Arc::new(FakeBackend::new());
    overlay::set_backend(Some(fake.clone()));

    let mut panel = PricePanelState::load_with_options(&data);
    let rates: Rates = BTreeMap::from([("divine".into(), 300.0), ("chaos".into(), 15.0)]);
    panel.rates = rates.clone();
    panel.offers = vec![
        Offer { amount: 1.0, currency: "divine".into(), ilvl: 70, seller: "Bea".into(), listed: "2026-12-03T10:00:00Z".into() },
        Offer { amount: 40.0, currency: "exalted".into(), ilvl: 82, seller: "adam".into(), listed: "2026-12-09T10:00:00Z".into() },
        Offer { amount: 3.0, currency: "chaos".into(), ilvl: 75, seller: "Cid".into(), listed: "2026-12-01T10:00:00Z".into() },
    ];
    let mut seq = vec![];
    for col in ["price", "price", "ilvl", "ilvl", "listed", "seller"] {
        panel.sort_by(col, Some(&data));
        let initials: String = panel.sorted_offers().iter().map(|o| o.seller.chars().next().unwrap()).collect();
        seq.push(initials);
    }
    assert_eq!(seq, vec!["BCa", "aCB", "aCB", "BCa", "aBC", "aBC"]);
    let reloaded = PricePanelState::load_with_options(&data);
    assert_eq!(reloaded.sort_by, "seller");
    assert!(!reloaded.sort_desc);

    panel.show_item(RING, vec![("+30 to maximum Life".into(), Some(30.0), true)]);
    panel.toggle(0);
    assert!(panel.chosen().is_empty());
    panel.toggle(0);
    assert_eq!(panel.chosen(), vec![("+30 to maximum Life".into(), Some(24.0))]);
    panel.lower(1.0);
    assert_eq!(panel.chosen(), vec![("+30 to maximum Life".into(), Some(30.0))]);

    panel.show_price(&json!({"worth": 45.0, "rates": {"divine": 45.0}}), &rates, None);
    assert_eq!(panel.note, "~price 1 divine");
    assert!(panel.headline().contains("1.0 div"));

    assert_eq!(between(12.0, Some(120.0), 45.0, &BTreeMap::from([("chaos".into(), 15.0)])), "0.8 to 8 chaos");
    assert_eq!(between(3.0, None, 3.0, &Rates::new()), "3 ex");

    // Outside click & foreground window close rules
    panel.frame = Rect::new(100, 100, 400, 300);
    let inside = (250, 250);
    let beside = (600, 600);

    *fake.front.lock().unwrap() = (7, false);
    *fake.cursor.lock().unwrap() = inside;
    *fake.mouse_down.lock().unwrap() = true;
    panel.visible = true;
    assert!(panel.look_around(7, 99), "click inside keeps panel");

    *fake.cursor.lock().unwrap() = beside;
    assert!(panel.look_around(7, 99), "held drag moving outside does not close");

    *fake.mouse_down.lock().unwrap() = false;
    assert!(panel.look_around(7, 99), "hovering outside without click keeps panel");

    *fake.mouse_down.lock().unwrap() = true;
    assert!(!panel.look_around(7, 99), "fresh click outside closes panel");

    panel.visible = true;
    *fake.mouse_down.lock().unwrap() = false;
    *fake.cursor.lock().unwrap() = inside;
    *fake.front.lock().unwrap() = (8, false);
    assert!(!panel.look_around(7, 99), "another window in front closes panel");

    panel.visible = true;
    *fake.front.lock().unwrap() = (99, true);
    assert!(panel.look_around(7, 99), "panel itself in front stays open");

    overlay::set_backend(None);
}

#[test]
fn price_tags_scroll_tracking_and_layout() {
    let mut tags = PriceTagsState::default();
    tags.place(ScreenBox::new(0, 0, 1600, 900));
    let rates: Rates = BTreeMap::from([("divine".into(), 300.0), ("chaos".into(), 15.0)]);
    let row = |name: &str, count: Option<u32>, low: Option<f64>, high: Option<f64>, top: i32| ChoiceRow {
        name: name.into(),
        count,
        low,
        high,
        top,
        edge: 400,
        tall: false,
        icon: None,
        gathering: false,
    };
    tags.show_choices(
        vec![
            row("Orb of <b>", Some(2), Some(0.6), Some(0.6), 200),
            row("Uncut Spirit Gem", Some(1), Some(11.0), Some(70.0), 260),
            row("Bauble", None, Some(0.046), Some(0.046), 320),
            row("New", Some(1), None, None, 380),
        ],
        rates,
        false,
        0,
    );
    let shown = tags.text();
    assert!(shown.contains("11 to 70"));
    assert!(shown.contains("0.05"));
    assert!(shown.contains("each"));
    assert!(shown.contains("no price"));

    let list = tags.tags();
    let ys: Vec<i32> = list.iter().map(|t| t.y).collect();
    assert_eq!(ys, vec![208, 268, 328, 388]);
    assert!(list.iter().all(|t| t.x == 443));
    let bests: Vec<bool> = list.iter().map(|t| t.best).collect();
    assert_eq!(bests, vec![false, true, false, false]);
    assert_eq!(tags.paint().width(), 1600);

    // the price of a row of two lines is between them
    tags.rows[1].tall = true;
    assert_eq!(tags.tags()[1].y, 252);
    tags.rows[1].tall = false;

    tags.move_to(-150, false);
    let scrolled_ys: Vec<i32> = tags.tags().iter().map(|t| t.y).collect();
    assert_eq!(scrolled_ys, vec![178, 238]);

    tags.move_to(0, true);
    assert!(tags.tags().is_empty());

    // Deterministic synthetic vertical scroll test
    let (w, h) = (32usize, 700usize);
    let mut base = vec![0.0f32; w * h];
    let mut seed: u64 = 12345;
    for v in &mut base {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        *v = ((seed >> 33) % 256) as f32;
    }
    let slice_img = |start: usize| StripImage { width: w, height: 500, data: base[start * w..(start + 500) * w].to_vec() };
    let before = slice_img(100);
    for by in [0i32, 1, 63, -40] {
        let now = slice_img((100 - by) as usize);
        let (got, _) = moved(&before, &now, 1440);
        assert_eq!(got, by, "scroll offset {by}");
    }
    let flipped = StripImage { width: w, height: 500, data: before.data.iter().rev().copied().collect() };
    assert!(moved(&before, &flipped, 1440).1 > 14.0);
}

#[test]
fn upkeep_scheduling_yield_stop_and_resume() {
    let tmp = tempdir().unwrap();
    let board_path = tmp.path().join("board");
    let cut_off = tmp.path().join("cut_off");
    let hour = 3600.0;
    let mut now = 100.0 * hour;
    let mut upkeep = Upkeep::new();
    let new_one = BTreeMap::from([("public 1".to_owned(), 2usize)]);

    // Quiet window / no account / switched off -> nothing
    assert_eq!(upkeep.due(now, false, true, "Me#1", 97.0 * hour, now - 60.0, || new_one.clone()), None);
    assert_eq!(upkeep.due(now, false, true, "", 97.0 * hour, 99.0 * hour, || new_one.clone()), None);
    assert_eq!(upkeep.due(now, false, false, "Me#1", 97.0 * hour, 99.0 * hour, || new_one.clone()), None);

    // After 2 hours -> Import
    assert_eq!(upkeep.due(now, false, true, "Me#1", 97.0 * hour, 99.0 * hour, || new_one.clone()), Some(UpkeepAction::Import));
    // After import finishes -> Price new items
    let done_import = json!({"by": BY, "kind": "import", "failed": false});
    assert_eq!(upkeep.ended(&done_import, now, || new_one.clone()), Some(UpkeepAction::Price(vec!["public 1".into()])));

    // User price check stops automatic job & waits 10 min
    let steps = vec!["public 1".to_owned()];
    let board = stash_jobs::Board::start(&board_path, BY, "price", &steps, None, now).unwrap();
    assert!(upkeep.give_way(&board_path, Some(&board.state), now));
    assert!(board.asked_to_stop());
    now += 300.0;
    assert_eq!(upkeep.due(now, false, true, "Me#1", now, 99.0 * hour, || new_one.clone()), None);
    now += 301.0;
    assert_eq!(upkeep.due(now, false, true, "Me#1", now, 99.0 * hour, || new_one.clone()), Some(UpkeepAction::Price(vec!["public 1".into()])));

    // User Stop -> quiet for 2h
    upkeep.stopped(now);
    now += hour;
    assert_eq!(upkeep.due(now, false, true, "Me#1", 90.0 * hour, 99.0 * hour, || new_one.clone()), None);

    // >200 new items left to user
    let huge = BTreeMap::from([("public 1".to_owned(), 270usize)]);
    assert_eq!(upkeep.ended(&done_import, now, || huge.clone()), None);

    // Startup resume of cut-off & crashed jobs
    let all_new = BTreeMap::from([("public 1".to_owned(), 2usize), ("Rings".to_owned(), 1usize)]);
    Upkeep::save_cut_off(&cut_off, &json!({"kind": "price", "steps": ["public 1", "gone"], "by": BY}), now);
    let mut fresh = Upkeep::new();
    assert_eq!(fresh.check_resume(&cut_off, &json!({}), true, || all_new.clone(), now + 60.0), Some((UpkeepAction::Price(vec!["public 1".into()]), BY)));
    assert_eq!(fresh.check_resume(&cut_off, &json!({}), true, || all_new.clone(), now + 60.0), None);

    let mut crashed = Upkeep::new();
    let crash_board = json!({"running": true, "beat": now - hour, "by": "Price all tabs", "kind": "price", "steps": ["Rings"]});
    assert_eq!(crashed.check_resume(&cut_off, &crash_board, true, || all_new.clone(), now), Some((UpkeepAction::Price(vec!["Rings".into()]), AGAIN)));

    // what ran by itself does not go on once that is switched off
    Upkeep::save_cut_off(&cut_off, &json!({"kind": "import", "steps": [], "by": BY}), now);
    assert_eq!(Upkeep::new().check_resume(&cut_off, &json!({}), false, || all_new.clone(), now), None);

    let mut stale = Upkeep::new();
    let old_board = json!({"running": true, "beat": now - 48.0 * hour, "kind": "price", "steps": ["Rings"]});
    assert_eq!(stale.check_resume(&cut_off, &old_board, true, || all_new.clone(), now), None);
}

#[test]
fn session_hosts_rate_limit_lockout_and_login_state() {
    assert!(session::allowed("www.pathofexile.com"));
    assert!(session::allowed("steamcommunity.com"));
    assert!(!session::allowed("pathofexile.com.evil.net"));
    assert!(!session::allowed("evilpathofexile.com"));

    let tmp = tempdir().unwrap();
    let mut sess = Session::open(tmp.path().join("hist_state"), tmp.path().join("hist_last"));
    let mut now = 1_000_000.0;
    assert!(!sess.is_due(now));

    let ok = sess.take(&HistoryAnswer { status: 200, body: r#"{"result": []}"#.into(), wait: None }, now);
    assert!(ok.is_some());
    assert!(sess.logged_in());
    assert!(sess.is_due(now));
    sess.note_asked(now);
    assert!(!sess.is_due(now + 60.0));
    assert!(sess.is_due(now + 1801.0));

    // At most 8 requests in 3 hours
    sess.keep(json!({"asked": (1..=8).map(|n| now - (9 - n) as f64).collect::<Vec<_>>()}));
    let w = sess.wait(now);
    assert!(w > 10700.0 && w <= 10800.0);

    sess.keep(json!({"asked": []}));
    sess.take(&HistoryAnswer { status: 429, body: String::new(), wait: Some("600".into()) }, now);
    assert_eq!(sess.wait(now), 600.0);
    assert!(sess.words.contains("locked"));

    now += 700.0;
    sess.take(&HistoryAnswer { status: 403, body: "<html>checking".into(), wait: None }, now);
    assert!(sess.logged_in(), "403 browser check keeps login flag");

    sess.take(&HistoryAnswer { status: 401, body: "{}".into(), wait: None }, now);
    assert!(!sess.logged_in(), "401 clears login flag");
}

#[test]
fn waystones_regex_profiles_and_trade_url() {
    let tmp = tempdir().unwrap();
    let mut ws = WaystonesState::load(waystones::profile_path(tmp.path()));
    ws.toggle_rarity("rare");
    ws.set_total("item_rarity", 80);
    let words = ws.search_words();
    assert!(words.contains("y: r"));
    assert!(words.len() <= exilekit::waystone::LIMIT);

    assert!(ws.save_profile("Farm"));
    ws.reset();
    assert!(ws.search_words().is_empty());
    assert!(ws.load_profile("Farm"));
    assert!(ws.search_words().contains("y: r"));

    let (url, _) = ws.trade_url("Standard");
    assert!(url.contains("trade2/search/poe2/Standard?q="));
    assert!(ws.delete_profile("Farm"));
}

#[test]
fn stash_todo_wealth_settings_and_instance_ipc() {
    let tmp = tempdir().unwrap();
    let home = tmp.path().to_path_buf();
    let data = home.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let cfg_path = home.join("config.json");
    let mut cfg = serde_json::Map::new();
    cfg.insert("league".into(), json!("Test"));
    cfg.insert("character".into(), json!("Hero"));
    cfg.insert("build".into(), json!("Main"));
    cfg.insert("kept".into(), json!(1));
    config::write(&cfg_path, &cfg).unwrap();

    let scan = data.join("stash_open.txt");
    std::fs::write(&scan, format!("===== tab 2,0 1x1 =====\n{RING}\n===== tab 2,1 1x1 =====\n{RING}\n===== tab 0,2 4x2 =====\n{BOW}\n")).unwrap();
    let known = json!({
        "text": RING, "title": "Dire Loop, Ruby Ring", "class": "Rings", "rarity": "Rare", "ilvl": 80,
        "corrupted": false, "unidentified": false, "verdict": "SELL", "why": "~30 ex", "worth": 30.0,
        "price": {"low": 5.0, "typical": 30.0, "matches": 9, "how": "x"}, "listed": 90.0
    });
    store::save(data.join("triage_items"), &json!({"items": [known], "rates": {"divine": 300.0, "chaos": 15.0}, "left": 0})).unwrap();

    let fake = Arc::new(FakeBackend::new());
    overlay::set_backend(Some(fake.clone()));

    let mut settings = config::Settings::of(&home).unwrap();
    settings.league = "Test".into();
    let mut st = StashState::open(settings);
    assert_eq!(st.items.len(), 3);

    // Search + Escape
    st.pinned = Some(0);
    st.search = "ruby ring".into();
    assert_eq!(st.shown_indices().len(), 2);
    st.escape();
    assert!(st.search.is_empty());
    assert!(st.pinned.is_some());
    st.escape();
    assert!(st.pinned.is_none());

    // Arrow stepping
    st.pinned = Some(0);
    st.step_arrow(0, 1);
    assert_eq!(st.items[st.pinned.unwrap()].item.cell.1, 1);
    st.step_arrow(0, -1);
    assert_eq!(st.items[st.pinned.unwrap()].item.cell.1, 0);

    // Copy price note
    let note = st.copy_price_note(0).unwrap();
    assert_eq!(note, "~price 2 chaos");

    // Take off tab & bring back
    st.take_off_tab(0, "salvaged");
    assert_eq!(st.items.len(), 2);
    assert!(st.bring_back());
    assert_eq!(st.items.len(), 3);

    // Create, remove, restore tab
    st.create_tab("Rings").unwrap();
    assert_eq!(st.tab, "Rings");
    assert!(st.remove_tab("Rings"));
    assert!(st.restore_removed_tab());
    assert_eq!(st.tab, "Rings");
    st.open_tab("Tab 1");

    // Customizable stash color coding persisted in exilekit::store
    st.set_color("SELL", "#3dd6c6");
    assert_eq!(st.color_hex_for(Some("SELL")), "#3dd6c6");
    assert_eq!(st.color_u32_for(Some("SELL")), 0x3dd6c6);
    let reloaded_st = StashState::open(st.settings.clone());
    assert_eq!(reloaded_st.color_hex_for(Some("SELL")), "#3dd6c6");
    st.reset_colors();
    assert_eq!(st.color_hex_for(Some("SELL")), "#7fd97f");

    // ToDo confirm sold + Wealth chart series
    let sold_text = RING.replace("Dire", "Sold");
    store::save(
        stash_tab::left_file(&st.base_scan),
        &json!({"items": [{"title": "Sold Loop, Ruby Ring", "text": sold_text, "tab": "public 19", "asked": 30.0, "time": 0}]}),
    )
    .unwrap();
    let mut todo = ToDoState::default();
    todo.refresh(&st);
    assert!(!todo.lines.is_empty());
    assert!(todo.confirm_sold(&mut st, 0, Some(30.0)));
    let ledger = Ledger::new(&data, "Test", &home, Arc::new(exilekit::trade::World)).unwrap();
    assert_eq!(ledger.rows.iter().filter(|r| r.state == "sold").count(), 1);

    stash_jobs::snapshot(&st.wealth_file, "Tab 1", 20.0, 100.0).unwrap();
    let mut wealth = WealthState::default();
    wealth.refresh(&st);
    assert_eq!(wealth.sold_series.len(), 1);
    assert_eq!(wealth.listed_series.len(), 1);

    // Settings save preserves unknown keys
    let mut form = SettingsForm::load(cfg_path.clone(), data.clone());
    form.league = "Next".into();
    form.skills = "Lightning Arrow, Bow Shot".into();
    form.max_cost = "50".into();
    form.save().unwrap();
    let written = config::read(&cfg_path).unwrap();
    assert_eq!(written.get("league").and_then(|v| v.as_str()), Some("Next"));
    assert_eq!(written.get("kept").and_then(|v| v.as_i64()), Some(1));
    assert_eq!(stash_jobs::options(&data).max_cost, 50.0);

    // Single-instance IPC & on_screen check
    let inst = format!("exilekit-test-{}", std::process::id());
    assert!(!overlay::show_open("sales", None, &inst));
    let (tx, rx) = mpsc::channel();
    let _srv = InstanceServer::listen(&inst, move |m| {
        let _ = tx.send(m);
    })
    .unwrap();
    assert!(overlay::show_open("sales", Some("Tab 1"), &inst));
    let got = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(got.contains("sales") && got.contains("Tab 1"));
    assert!(!overlay::on_screen(90000, 50, 1000, 700));
    assert!(overlay::on_screen(40, 40, 1000, 700));

    overlay::set_backend(None);
}

#[test]
fn expedition_marks_reach_learning_and_map_marks() {
    let tmp = tempdir().unwrap();
    let folder = tmp.path().join("exp");
    std::fs::create_dir_all(&folder).unwrap();
    let vals = expedition::parse_values("").unwrap();
    let mut exp = ExpeditionState::new(folder.clone(), 3, None, 110.0, 38.0, vals, true);
    exp.show_map(RgbImage::new(600, 400), None, folder.join("marks"));
    let marks = Marks::new(vec![Target::new("remnant", 100.0, 200.0), Target::new("currency", 500.0, 200.0)], Some((300.0, 200.0)));
    exp.marks = Some(marks);
    exp.mark(100.0, 200.0, 0.0, true, false);
    exp.plan_now(&[]);
    assert!(exp.status.contains("important: 1 of 1"));
    assert!(store::exists(exp.saved_key.as_ref().unwrap()).unwrap());

    exp.mark(500.0, 200.0, 0.0, false, false);
    assert_eq!(exp.marks.as_ref().unwrap().forbid, vec![(500.0, 200.0)]);
    exp.plan_now(&[]);
    assert!(!exp.chain.is_empty());

    // Reach learning: immediate use, min of last maps, outlier ignored
    let usual = exp.usual;
    exp.learn_reach(usual * 1.2);
    assert!((exp.reach - usual * 1.2).abs() < 0.1);
    assert!((exp.learned_reach() - usual).abs() < 0.1);
    exp.saved_key = Some(folder.join("another map"));
    exp.learn_reach(usual * 1.1);
    exp.learn_reach(usual * 5.0);
    assert!((exp.learned_reach() - usual * 1.1).abs() < 0.2);

    // MapMarks projection & painting
    let mut over = MapMarks::default();
    over.plan((900.0, 480.0), exp.chain.clone(), 38.0, vec![], 0);
    let box_ = ScreenBox::new(0, 0, 2560, 1440);
    over.follow(Some(SeenMap { game_box: box_, shift: (52, -21) }));
    assert!(over.visible);
    let (gx, gy) = over.on_game((1000.0, 500.0), box_, (52, -21));
    assert!((gx - 1052.0).abs() < 0.5 && (gy - 479.0).abs() < 0.5);
    let painted = over.paint(box_, Some((52, -21)));
    assert_eq!(painted.dimensions(), (2560, 1440));
    let moved = over.paint(box_, Some((92, 9)));
    let (a, b) = (image::imageops::crop_imm(&painted, 400, 300, 900, 400).to_image(), image::imageops::crop_imm(&moved, 440, 330, 900, 400).to_image());
    assert!(a == b && a.pixels().any(|p| p[3] > 0), "the plan moves with the map");

    // Zoom, pan, fade sliders persistence, and Spacebar hide
    let s0 = exp.scale();
    exp.zoom(300.0, 200.0, true);
    assert!(exp.scale() > s0);
    exp.move_view(20.0, -10.0);
    exp.fade_live("frames", 35);
    assert_eq!(exp.shown.frames, 35);
    exp.fade("lines", 50);
    assert_eq!(exp.shown.lines, 50);
    assert!(store::exists(folder.join("view")).unwrap());
    exp.hide_marks(true);
    assert!(exp.hidden);
    exp.hide_marks(false);
    assert!(!exp.hidden);

    // Semi-transparent paint-brush masking: left = priority (+1), right = avoid (-1), undo restores
    exp.clear_marks();
    exp.begin_stroke();
    exp.paint_brush_segment((95.0, 195.0), (105.0, 205.0), 1);
    exp.finish_stroke((95.0, 195.0), true, false, true);
    assert!(exp.marks.as_ref().unwrap().must.contains(&(100.0, 200.0)));
    assert!(exp.mask_render.is_some());

    exp.begin_stroke();
    exp.paint_brush_segment((495.0, 195.0), (505.0, 205.0), -1);
    exp.finish_stroke((495.0, 195.0), false, false, true);
    assert!(exp.marks.as_ref().unwrap().forbid.contains(&(500.0, 200.0)));
    assert!(!exp.marks.as_ref().unwrap().avoid.is_empty());

    exp.undo();
    assert!(!exp.marks.as_ref().unwrap().forbid.contains(&(500.0, 200.0)));
}

#[test]
fn stash_paint_draws_orb_icons_and_plate_assets_load() {
    use exilekit::{stash_grid::Grid, stash_paint, stash_tab::StashItem};
    use image::{Rgba, RgbaImage};
    use std::collections::HashMap;

    let mut icons = HashMap::new();
    icons.insert("chaos".to_owned(), RgbaImage::from_pixel(32, 32, Rgba([0, 255, 255, 255])));
    let rates: Rates = BTreeMap::from([("divine".into(), 300.0), ("chaos".into(), 15.0)]);
    let grid = Grid { x: 12.0, y: 12.0, cell: 70.0, columns: 12, rows: 12 };
    let pic = stash_paint::empty_stash(grid);
    let item = StashItem {
        text: RING.into(),
        title: "Dire Loop, Ruby Ring".into(),
        class: "Rings".into(),
        rarity: "Rare".into(),
        verdict: Some("SELL".into()),
        worth: Some(30.0),
        state: "done".into(),
        cell: (0, 0, 2, 2),
        ..StashItem::default()
    };
    let (painted, _, _) = stash_paint::paint(&pic, grid, &[item], &rates, (900, 900), |_| true, None, &[], &icons);
    assert!(painted.pixels().any(|p| p.0 == [0, 255, 255]), "painted stash image must draw the orb icon pixels");

    let tmp = tempdir().unwrap();
    let assets_dir = tmp.path().join("Assets");
    std::fs::create_dir_all(&assets_dir).unwrap();
    for part in ["left", "middle", "right"] {
        RgbaImage::from_pixel(8, 8, Rgba([200, 150, 50, 255])).save(assets_dir.join(format!("itemsheaderrare{part}.png"))).unwrap();
    }
    let loaded = plate::PlateAssets::load(tmp.path());
    assert!(loaded.header_for("Rare", true).is_some(), "falls back from missing runic header to rarity header");
}

#[test]
fn plate_layout_and_ornate_button_match_python() {
    use exilekit::{affixes, items::parse};
    use exilekit_app::{look::pob_install_dir, price_panel};
    use std::collections::HashSet;

    let essence = "Item Class: Stackable Currency\nRarity: Currency\nPerfect Essence of Ice\n--------\nStack Size: 1/10\n--------\nRemoves a random modifier and augments a Rare item with a new guaranteed modifier\nOne Handed Melee Weapon or Bow: Gain (15-20)% of Damage as Extra Cold Damage\nTwo Handed Melee Weapon, Trap or Crossbow: Gain (25-33)% of Damage as Extra Cold Damage\n--------\nRight click this item then left click a Rare item to apply it.";
    let rare = "Item Class: Rings\nRarity: Rare\nBrimstone Coil\nBreach Ring\n--------\nQuality: +20% (augmented)\n--------\nItem Level: 82\n--------\n+84 to maximum Life\n+38% to Cold Resistance\n+42% to Lightning Resistance\nAdds 12 to 24 Fire Damage to Attacks\n+28 to Dexterity";

    let home = exilekit::program::home();
    let pob_dir = pob_install_dir(&home);
    let assets = plate::PlateAssets::load_with_home(&pob_dir, &home);

    let e_item = parse(essence);
    let e_rows = affixes::rows(essence, None, &pob_dir);
    let e_look = affixes::look(&e_item, &e_rows, None);
    let e_layout = plate::PlateLayout::build(&e_item, &e_rows, &e_look, 1.0, 416.0, Some(0.0), &assets);
    assert_eq!(e_layout.head, 34.0);
    assert!(e_layout.height > 150.0 && e_layout.height < 340.0, "essence plate height {}", e_layout.height);
    let e_img = e_layout.paint(&HashSet::new(), &assets);
    assert_eq!(e_img.width(), 416);

    let r_item = parse(rare);
    let r_rows = affixes::rows(rare, None, &pob_dir);
    let r_look = affixes::look(&r_item, &r_rows, None);
    let r_layout = plate::PlateLayout::build(&r_item, &r_rows, &r_look, 1.0, 536.0, Some(66.0), &assets);
    assert_eq!(r_layout.head, 54.0);
    let marked: HashSet<usize> = [2, 4, 5].into_iter().collect();
    let r_img = r_layout.paint(&marked, &assets);
    assert_eq!(r_img.width(), 536);

    let btn_img = price_panel::paint_ornate_button(536.0, false, None, assets.ui_font.as_deref().map(Vec::as_slice).unwrap_or(&[]));
    assert_eq!((btn_img.width(), btn_img.height()), (536, 48));

    if let Ok(dump) = std::env::var("EXILEKIT_DUMP_PLATES") {
        let dir = std::path::PathBuf::from(dump);
        e_img.save(dir.join("rust_plate_essence.png")).unwrap();
        r_img.save(dir.join("rust_plate_rare.png")).unwrap();
        btn_img.save(dir.join("rust_ornate_btn.png")).unwrap();
    }
}

/// The trade site without an answer.
fn no_market(_: &config::Settings) -> exilekit::trade::Result<exilekit::trade::Market> {
    Err(exilekit::trade::Error::Site("no network in a test".into()))
}

/// A trade site where every item sells for 9 exalted.
struct Shop;

impl exilekit::trade::Wire for Shop {
    fn send(&self, url: &str, _: Option<&serde_json::Value>) -> Result<exilekit::trade::Reply, String> {
        let entry = |id: &str, ask: f64| json!({"id": id, "item": {"ilvl": 80, "rarity": "Rare", "explicitMods": ["+30 to maximum Life"]}, "listing": {"price": {"amount": ask, "currency": "exalted"}}});
        let body = if url.contains("/data/stats") {
            json!({"result": [{"id": "explicit", "entries": [{"id": "explicit.life", "text": "+# to maximum Life"}]}]})
        } else if url.contains("/search/") {
            json!({"id": "q", "total": 50, "result": ["0", "1", "2"]})
        } else if url.contains("/fetch/") {
            json!({"result": [entry("0", 5.0), entry("1", 9.0), entry("2", 12.0)]})
        } else {
            json!({"core": {"rates": {"exalted": 300.0}}, "items": [], "lines": []})
        };
        Ok(exilekit::trade::Reply { status: 200, headers: vec![], body: body.to_string().into_bytes() })
    }
}

fn shop(settings: &config::Settings) -> exilekit::trade::Result<exilekit::trade::Market> {
    exilekit::trade::Market::new(&settings.home.join("data"), "Test", std::path::Path::new("no pob"), Arc::new(Shop), Arc::new(exilekit::trade::World))
}

fn stash_with(home: &std::path::Path, account: &str) -> StashState {
    std::fs::create_dir_all(home.join("data")).unwrap();
    let mut cfg = serde_json::Map::new();
    cfg.insert("league".into(), json!("Test"));
    cfg.insert("account".into(), json!(account));
    config::write(&home.join("config.json"), &cfg).unwrap();
    std::fs::write(home.join("data/stash_open.txt"), format!("===== tab 0,0 1x1 =====\n{RING}\n")).unwrap();
    let mut st = StashState::open(config::Settings::of(home).unwrap());
    st.checking = false; // the game and the clipboard are not looked at
    st.open_market = no_market;
    st
}

fn until(st: &mut StashState, done: impl Fn(&StashState) -> bool) {
    // by time and not by rounds: a busy computer can stand still for seconds
    let begun = std::time::Instant::now();
    while begun.elapsed() < Duration::from_secs(60) {
        st.tick();
        if done(st) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("it did not happen: {}", st.message);
}

#[test]
fn upkeep_starts_what_is_due_and_goes_on_after_a_restart() {
    let tmp = tempdir().unwrap();
    let mut st = stash_with(tmp.path(), "");
    st.begin_upkeep();
    st.upkeep_due(store::now());
    assert_eq!(st.running_kind, None, "nothing is imported without an account");

    let mut st = stash_with(tmp.path(), "Me#1");
    stash_jobs::imported(&st.base_scan, store::now()).unwrap();
    st.upkeep_due(store::now());
    assert_eq!(st.running_kind, None, "the last import is not two hours old");
    stash_jobs::imported(&st.base_scan, store::now() - 3.0 * 3600.0).unwrap();
    st.upkeep_due(store::now());
    assert_eq!(st.running_kind.as_deref(), Some("import"));
    until(&mut st, |st| st.running_kind.is_none());
    let board = stash_jobs::last_board(&st.board_path);
    assert!(board["by"] == BY && board["failed"] == true && st.message.contains("no network"), "{board}");
    st.upkeep_due(store::now());
    assert_eq!(st.running_kind, None, "it waits after a failure");

    // the app was closed while it priced
    Upkeep::save_cut_off(&st.cut_off_path, &json!({"kind": "price", "steps": ["Tab 1"], "by": "the stash window"}), store::now());
    let mut st = stash_with(tmp.path(), "Me#1");
    st.open_market = shop;
    st.begin_upkeep();
    assert_eq!(st.running_kind.as_deref(), Some("price"));
    st.start_price_all();
    until(&mut st, |st| st.running_kind.is_none());
    assert_eq!(stash_jobs::last_board(&st.board_path)["by"], AGAIN);
    assert_eq!(st.items[0].item.worth, Some(9.0));
}

#[test]
fn what_another_program_priced_is_shown_when_it_ends() {
    let tmp = tempdir().unwrap();
    let mut st = stash_with(tmp.path(), "");
    let mut board = stash_jobs::Board::start(&st.board_path, "an agent", "price", &["Tab 1".into()], None, store::now()).unwrap();
    st.tick();
    st.start_price_all();
    assert!(st.running_kind.is_none() && st.message.starts_with("an agent already"), "{}", st.message);
    store::save(st.data_dir.join("triage_items"), &json!({"items": [{"text": RING, "worth": 9.0, "state": "done"}]})).unwrap();
    board.end(false, "Tab 1: 1 items priced", store::now());
    until(&mut st, |st| st.message == "Tab 1: 1 items priced");
    assert_eq!(st.items[0].item.worth, Some(9.0));
}

#[test]
fn a_searched_price_is_kept_in_its_tab_and_shown_only_for_its_item() {
    let tmp = tempdir().unwrap();
    let mut st = stash_with(tmp.path(), "");
    st.open_market = shop;
    st.price_one(RING.into(), None, true, false);
    until(&mut st, |st| st.message.contains("Dire Loop"));
    assert_eq!(st.items[0].item.worth, Some(9.0), "{}", st.message);

    // the answer comes when the panel shows another item, and when it was closed
    for (text, visible) in [(BOW, true), (RING, false)] {
        st.message.clear();
        {
            let mut panel = st.panel.lock().unwrap();
            panel.show_item(text, vec![]);
            panel.visible = visible;
        }
        st.price_one(RING.into(), None, false, true);
        until(&mut st, |st| st.message.contains("Dire Loop"));
        assert!(!st.panel_open_requested && st.panel.lock().unwrap().worth.is_none());
    }
}

#[test]
fn a_placed_explosive_keeps_the_plan_and_teaches_the_reach() {
    let tmp = tempdir().unwrap();
    let folder = tmp.path().join("exp");
    let mut exp = ExpeditionState::new(folder.clone(), 3, None, 110.0, 38.0, expedition::parse_values("").unwrap(), true);
    exp.show_map(RgbImage::new(600, 400), None, folder.join("marks"));
    exp.marks = Some(Marks::new(vec![Target::new("remnant", 100.0, 200.0), Target::new("currency", 500.0, 200.0)], Some((300.0, 200.0))));
    exp.plan_now(&[]);
    assert!(exp.chain.len() > 1);
    let (first, rest) = (exp.chain[0].at, exp.chain[1..].iter().map(|spot| spot.at).collect::<Vec<_>>());
    exp.put(&[first], None, &[first]);
    assert_eq!(exp.chain.iter().map(|spot| spot.at).collect::<Vec<_>>(), rest, "the rest of the plan stays as it is");

    let (usual, start) = (exp.usual, 300.0);
    let far = (start, 200.0 + usual * 1.3);
    exp.marks.as_mut().unwrap().placed.clear();
    exp.put(&[far], None, &[far]);
    assert!(exp.reach > usual * 1.05, "{} {usual}", exp.reach);
}

/// A map with icons of random dots, and where they are.
fn dotted_map() -> (RgbImage, Vec<(i32, i32)>) {
    let mut seed = 7u32;
    let mut dot = |most: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        Rgb([8, 16, 24].map(|by| ((seed >> by) % most) as u8))
    };
    let mut map = RgbImage::from_fn(1600, 1440, |_, _| dot(60));
    let places: Vec<(i32, i32)> = (0..12).map(|n| (500 + 130 * (n % 4) + 7 * n, 450 + 130 * (n / 4))).collect();
    for &(x, y) in &places {
        for (dx, dy) in (-10..=10).flat_map(|dx| (-10..=10).map(move |dy| (dx, dy))) {
            map.put_pixel((x + dx) as u32, (y + dy) as u32, dot(255));
        }
    }
    (map, places)
}

#[test]
fn marks_over_the_game_outlast_one_missed_look() {
    let fake = Arc::new(FakeBackend::new());
    overlay::set_backend(Some(fake.clone()));
    let (map, places) = dotted_map();
    let show = |picture: &RgbImage| *fake.screen.lock().unwrap() = Some(picture.clone());
    let (mut watch, _news) = Watch::new(Some(Follow::new(&map, &places)), false, false, vec![], None, None, HashMap::new());
    let seen = watch.seen.clone();
    let shift = || seen.lock().unwrap().as_ref().map(|s| s.shift);

    show(&map);
    watch.step();
    assert_eq!(shift(), Some((0, 0)));
    show(&RgbImage::new(1600, 1440));
    watch.last_found = std::time::Instant::now() - Duration::from_secs(5);
    watch.step();
    assert_eq!(shift(), Some((0, 0)), "one look without the map, however long it took");
    for _ in 1..map_marks::BLINKS {
        watch.step();
    }
    assert_eq!(shift(), None, "the map is closed");
    // an effect over most of the icons: some are still there, so the map is too
    show(&map);
    watch.step();
    let mut covered = map.clone();
    for &(x, y) in &places[3..] {
        image::imageops::replace(&mut covered, &RgbImage::from_pixel(40, 40, Rgb([60, 60, 60])), i64::from(x) - 20, i64::from(y) - 20);
    }
    show(&covered);
    for _ in 0..4 {
        watch.step();
    }
    assert_eq!(shift(), Some((0, 0)), "most icons are covered");
    show(&RgbImage::new(1600, 1440));
    watch.step();
    assert_eq!(shift(), None, "the map is closed");
    show(&map);
    watch.step();
    assert_eq!(shift(), Some((0, 0)));
    overlay::set_backend(None);
}

#[test]
fn every_new_plan_is_followed_over_the_game() {
    let fake = Arc::new(FakeBackend::new());
    overlay::set_backend(Some(fake.clone()));
    let tmp = tempdir().unwrap();
    let folder = tmp.path().join("exp");
    let (map, places) = dotted_map();
    *fake.screen.lock().unwrap() = Some(map.clone());
    let mut exp = ExpeditionState::new(folder.clone(), 3, None, 195.0, 95.0, expedition::parse_values("").unwrap(), true);
    exp.show_map(map, None, folder.join("marks"));
    let targets = places.iter().map(|&(x, y)| Target::new("currency", f64::from(x), f64::from(y))).collect();
    exp.marks = Some(Marks::new(targets, Some((700.0, 520.0))));
    exp.over_on = true;
    let drawn = |exp: &mut ExpeditionState| {
        (0..600).any(|_| {
            exp.poll();
            std::thread::sleep(Duration::from_millis(50));
            exp.over.visible
        })
    };
    exp.plan_now(&[]);
    assert!(drawn(&mut exp), "the first plan");
    exp.marks_changed();
    exp.poll();
    assert!(!exp.over.visible, "the old plan is no longer valid");
    exp.plan_now(&[]);
    assert!(drawn(&mut exp), "the plan after a change");
    let watch = exp.watch_flag.clone().unwrap();
    exp.plan_now(&[]);
    assert!(Arc::ptr_eq(&watch, exp.watch_flag.as_ref().unwrap()), "the same map goes on being followed");
    assert!(exp.over.drawn.is_none(), "the new plan is drawn at the next look");
    exp.end_over();
    overlay::set_backend(None);
}

#[test]
fn dragged_tabs_keep_their_new_order() {
    let tmp = tempdir().unwrap();
    let mut st = stash_with(tmp.path(), "");
    for name in ["A", "B"] {
        stash_jobs::new_tab(&st.base_scan, name).unwrap();
    }
    st.reload_tabs();
    assert_eq!(st.tab_names, [stash_jobs::ALL, "Tab 1", "A", "B"]);
    st.move_tab("B", "Tab 1");
    st.move_tab("A", stash_jobs::ALL); // the list of all tabs stays first
    assert_eq!(st.tab_names, [stash_jobs::ALL, "B", "Tab 1", "A"]);
    st.move_tab("B", "A");
    drop(st);
    let st = StashState::open(config::Settings::of(tmp.path()).unwrap());
    assert_eq!(st.tab_names, [stash_jobs::ALL, "Tab 1", "A", "B"]);
}

#[test]
fn sales_are_listed_with_name_price_and_picture() {
    let tmp = tempdir().unwrap();
    let st = stash_with(tmp.path(), "");
    let row = |title: &str, state: &str, ended: f64| {
        json!({"id": title, "title": title, "class": "Rings", "rarity": "Rare", "mods": ["+30 to maximum Life"], "state": state,
        "ilvl": 80, "text": "", "since": 1000.0, "seen": 2000.0, "guess": null, "asked": 9.0, "got": if state == "sold" { json!(5.0) } else { json!(null) }, "ended": ended, "corrupted": false})
    };
    let mut sold = row("Dire Loop, Ruby Ring", "sold", 5000.0);
    sold["item"] = json!({"baseType": "Ruby Ring", "icon": ""});
    let mut old = row("x", "sold", 4000.0);
    old["text"] = json!("Item Class: \nRarity: Magic\nTough Waystone (Tier 15)\n--------\nItem Level: 81");
    let mut listed = row("Fate Eye, Ruby Ring", "listed", 0.0);
    listed["ended"] = json!(null);
    let rows = [("Test|1", listed), ("Test|2", sold), ("Test|3", old)].map(|(key, row)| (key.to_owned(), row));
    store::put(st.data_dir.join("sales"), &rows.into_iter().collect(), store::Put::default()).unwrap();
    let mut sales = exilekit_app::pages::SalesState::open(&st.data_dir);
    sales.refresh(&st);
    let titles = |sales: &exilekit_app::pages::SalesState| sales.shown().iter().map(|&n| sales.lines[n].title.clone()).collect::<Vec<_>>();
    sales.group = "Sold";
    assert_eq!(titles(&sales), ["Dire Loop, Ruby Ring", "Tough Waystone (Tier 15)"]);
    let line = &sales.lines[sales.shown()[0]];
    assert!(line.price.starts_with('5') && line.asked.starts_with('9') && line.rarity == "Rare" && line.text.contains("+30 to maximum Life"), "{line:?}");
    assert!(sales.lines[sales.shown()[1]].text.starts_with("Item Class: Waystones\n"));
    sales.group = "All";
    assert_eq!(sales.shown().len(), 3);
}

#[test]
fn the_temple_page_plans_a_hand_and_keeps_it() {
    use exilekit::temple::{Room, Tile, cell_by_name};
    use exilekit_app::temple::{Into, TempleState};
    let tmp = tempdir().unwrap();
    let mut t = TempleState::load(tmp.path());
    for tile in [Tile::path(5), Tile::new(Room::Vault), Tile::new(Room::Smithy)] {
        t.pick(tile);
    }
    t.start_plan();
    let begun = std::time::Instant::now();
    while t.plan.is_none() && begun.elapsed() < Duration::from_secs(60) {
        t.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(t.plan.as_ref().unwrap().moves.len(), 3);
    t.redraw((800, 700));
    let e7 = cell_by_name("E7").unwrap();
    let at = (0..800).step_by(4).flat_map(|x| (0..700).step_by(4).map(move |y| (x as f32, y as f32))).filter(|(x, y)| t.cell_at(*x, *y) == Some(e7)).count();
    assert!(at > 50, "the cell can be clicked");
    t.placed();
    assert_eq!((t.board.0.iter().flatten().count(), t.hand.len()), (4, 0));

    let t = TempleState::load(tmp.path());
    assert_eq!(t.board.0.iter().flatten().count(), 4, "kept for the next start");

    let mut t = t;
    let free = (0..81).find(|c| t.board[*c].is_none()).unwrap();
    t.into = Into::Temple;
    t.pick(Tile::new(Room::Golem));
    t.click_cell(free);
    let tier = |t: &TempleState| t.board.tiers(3)[free];
    assert_eq!(tier(&t), 1);
    t.click_cell(free);
    assert_eq!(tier(&t), 2, "another click raises the tier");
    t.empty_cell(free);
    assert!(t.board[free].is_none());
    t.undo();
    assert_eq!(tier(&t), 2);
}

#[cfg(windows)]
#[test]
fn the_price_panel_changes_size_without_taking_the_keyboard() {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, GetClientRect, SWP_NOMOVE, SetWindowPos, WS_OVERLAPPEDWINDOW};
    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    let none = std::ptr::null_mut();
    unsafe {
        // never shown
        let hwnd = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), WS_OVERLAPPEDWINDOW, 0, 0, 300, 200, none, none, none, std::ptr::null());
        assert!(!hwnd.is_null() && GetActiveWindow().is_null());
        let at = overlay::fit_behind(hwnd as usize, 560, 590, None, 0).unwrap();
        let mut inner = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        GetClientRect(hwnd, &mut inner);
        assert_eq!((inner.right, inner.bottom), (560, 590));
        assert!(GetActiveWindow().is_null(), "the game stays in front");

        let first = overlay::window_box(hwnd as usize).unwrap();
        assert_eq!((first.x, first.y), at);
        let (dx, dy) = overlay::spot((0, 0), None, 0);
        assert!((first.x + first.w / 2 - dx).abs() <= 1 && (first.y + first.h / 2 - dy).abs() <= 1, "in the middle");
        let (x, y) = overlay::fit_behind(hwnd as usize, 400, 320, Some((at.0, 100_000)), 0).unwrap();
        let low = overlay::window_box(hwnd as usize).unwrap();
        assert!(x == at.0 && y < 20_000 && overlay::on_screen(low.x, low.y, low.w, low.h), "whole on the screen: {low:?}");
        assert!(GetActiveWindow().is_null());
        SetWindowPos(hwnd, none, 0, 0, 400, 300, SWP_NOMOVE);
        assert_eq!(GetActiveWindow(), hwnd, "what the panel did before, so that this test can fail");
        DestroyWindow(hwnd);
    }
}

#[test]
fn the_price_panel_stays_where_the_user_moved_it() {
    let fake = Arc::new(FakeBackend::new());
    overlay::set_backend(Some(fake.clone()));
    let mut panel = PricePanelState::default();
    assert_eq!(panel.follow(ScreenBox::new(5, 5, 500, 400)), None, "not placed yet");
    panel.put_at = Some((700, 300));
    assert_eq!(panel.follow(ScreenBox::new(700, 300, 500, 400)), None);
    assert_eq!(panel.place, None, "the app's own place is not the user's");
    *fake.mouse_down.lock().unwrap() = true;
    assert_eq!(panel.follow(ScreenBox::new(650, 200, 500, 400)), None, "still dragged");
    *fake.mouse_down.lock().unwrap() = false;
    assert_eq!(panel.follow(ScreenBox::new(640, 190, 500, 400)), Some((640, 190)));
    assert_eq!(panel.follow(ScreenBox::new(640, 190, 500, 800)), None, "kept once");

    let tmp = tempdir().unwrap();
    stash_jobs::remember(tmp.path(), &serde_json::Map::from_iter([("panel_at".to_owned(), json!([640, 190]))])).unwrap();
    assert_eq!(PricePanelState::load_with_options(tmp.path()).place, Some((640, 190)));
    overlay::set_backend(None);
}
