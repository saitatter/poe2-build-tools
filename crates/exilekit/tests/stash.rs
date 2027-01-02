// SPDX-License-Identifier: AGPL-3.0-only
//! Offline tests of stash tabs, triage, one-item pricing, sold history, public tab saving and removed tabs.
mod common;

use common::{Fake, Hands, good, market, refusing};
use exilekit::{
    items::{bare, parse},
    public_tabs, sold, stash, stash_icons,
    stash_jobs::{self, Board, Progress},
    stash_run,
    stash_tab::{self, GROUPS, SAYS, StashItem},
    store,
    trade::{Clock, Market, Price, sales},
    triage::{self, TriageOptions},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::Path,
};

fn ring(name: &str, note: &str) -> String {
    let tail = if note.is_empty() { String::new() } else { format!("\n--------\nNote: {note}") };
    format!("Item Class: Rings\nRarity: Rare\n{name} Loop\nRuby Ring\n--------\nItem Level: 80\n--------\n+30 to maximum Life{tail}")
}

fn entry(text: &str, worth: Option<f64>, verdict: &str, state: &str, now: f64) -> Value {
    let item = parse(text);
    let price = worth.map(|w| Price { typical: Some(w), low: Some(w), matches: Some(50), how: "x".into(), at: Some(now), ..Price::default() });
    let mut detail = triage::detail(None, None, &item, price.as_ref(), worth, Some(verdict), "", None, 1.0, None, &[], now);
    detail["state"] = json!(state);
    detail
}

fn write_tab(path: &Path, prices: &Path, texts: &[String], entries: &[Value]) {
    let body: String = texts.iter().enumerate().map(|(n, t)| format!("===== x 0,{n} 1x1 =====\n{t}\n")).collect();
    fs::write(path, body).unwrap();
    store::save(prices, &json!({"items": entries, "rates": {"divine": 300.0, "chaos": 15.0}, "left": 0})).unwrap();
}

#[test]
fn removed_tabs_and_folder_move() {
    let folder = tempfile::tempdir().unwrap();
    let base = folder.path().join("stash_open.txt");
    let tabs_dir = folder.path().join("tabs");
    fs::create_dir_all(&tabs_dir).unwrap();
    fs::write(&base, "").unwrap();
    fs::write(tabs_dir.join("public 2.txt"), "").unwrap();
    store::save(tabs_dir.join("public 2"), &json!({"left": 4})).unwrap();

    stash_jobs::remove_tab(&base, "public 2", None).unwrap();
    assert!(!store::exists(tabs_dir.join("public 2")).unwrap());
    assert_eq!(stash_jobs::removed_tab(&base).as_deref(), Some("public 2"));
    assert_eq!(stash_jobs::removed_tabs(&base), HashSet::from(["public 2".into()]));

    stash_jobs::new_tab(&base, "public 2").unwrap();
    let err = stash_jobs::restore_tab(&base).unwrap_err();
    assert!(err.contains("again already"), "{err}");

    // remove the new empty tab and restore the old one? First delete the new one manually and restore
    fs::remove_file(tabs_dir.join("public 2.txt")).unwrap();
    assert_eq!(stash_jobs::restore_tab(&base).unwrap(), "public 2");
    assert_eq!(store::load(tabs_dir.join("public 2")).unwrap(), json!({"left": 4}));
    assert!(tabs_dir.join("public 2.txt").exists());
    assert_eq!(stash_jobs::removed_tab(&base), None);

    // moved folder test
    let gone = tempfile::tempdir().unwrap();
    let moved_dir = folder.path().join("moved");
    fs::create_dir_all(moved_dir.join("tabs")).unwrap();
    for (number, name, in_tabs) in [("1", "Tab 1", false), ("2", "public 9", true)] {
        let stem = if name == "Tab 1" { "stash_open" } else { name };
        let rem = moved_dir.join("removed_tabs").join(number);
        fs::create_dir_all(&rem).unwrap();
        fs::write(rem.join(format!("{stem}.txt")), "").unwrap();
        store::save(rem.join(format!("{stem}.icons")), &json!({"0,0": name})).unwrap();
        let old_dir = if in_tabs { gone.path().join("tabs") } else { gone.path().to_path_buf() };
        store::save(
            rem.join("tab"),
            &json!({
                "name": name,
                "files": {format!("{stem}.txt"): old_dir.join(format!("{stem}.txt")).to_string_lossy()},
                "documents": {format!("{stem}.icons"): old_dir.join(format!("{stem}.icons")).to_string_lossy()},
            }),
        )
        .unwrap();
    }
    let moved = moved_dir.join("stash_open.txt");
    assert_eq!(stash_jobs::restore_tab(&moved).unwrap(), "public 9");
    assert_eq!(stash_jobs::restore_tab(&moved).unwrap(), "Tab 1");
    assert!(moved.exists() && moved_dir.join("tabs").join("public 9.txt").exists());
    assert_eq!(store::load(moved_dir.join("tabs").join("public 9.icons")).unwrap(), json!({"0,0": "public 9"}));
    assert_eq!(store::load(moved_dir.join("stash_open.icons")).unwrap(), json!({"0,0": "Tab 1"}));
}

#[test]
fn stash_tool_filters_marks_and_board() {
    let folder = tempfile::tempdir().unwrap();
    let data = folder.path();
    let base = data.join("open.txt");
    let details = data.join("triage_items");
    fs::create_dir_all(data.join("tabs")).unwrap();
    let clock = Hands::new();
    let now = clock.now();

    let dear = ring("Dire", "~price 10 divine");
    let cheap = ring("Grim", "~price 1 exalted");
    let fair = ring("Plain", "");
    let fresh = ring("New", "");
    write_tab(
        &base,
        &details,
        &[dear.clone(), cheap.clone()],
        &[entry(&ring("Dire", ""), Some(60.0), "SELL", "done", now), entry(&cheap, Some(60.0), "SELL", "done", now)],
    );
    write_tab(
        &data.join("tabs").join("public 1.txt"),
        &data.join("tabs").join("public 1"),
        &[fair.clone(), fresh.clone()],
        &[entry(&fair, Some(45.0), "SELL", "done", now)],
    );

    let ctx =
        stash::Context { data: data.into(), base: base.clone(), first_details: details.clone(), league: "Test".into(), pob: data.join("no pob"), clock: clock.clone() };
    let said = stash::summary(&ctx).unwrap();
    assert!(said.contains("Tab 1 | 2 | 0 | 4 chaos (60 ex)") || said.contains("Tab 1 | 2 | 0 | 8 chaos (120 ex) | 2 |"), "{said}");
    assert!(said.contains("Tab 1 | 2 | 0 | 8 chaos (120 ex) | 2 |"), "{said}");
    assert!(said.contains("public 1 | 2 | 1 | 3 chaos (45 ex) | 0 |"), "{said}");

    let names = |tab: Option<&str>, show: &str, find: &str, min_worth: f64, limit: usize| -> Vec<String> {
        stash::table(&ctx, tab, show, find, min_worth, limit)
            .unwrap()
            .lines()
            .skip(2)
            .map(|line| line.split(" | ").nth(2).unwrap().split(' ').next().unwrap().to_owned())
            .collect()
    };
    assert_eq!(names(None, "overpriced", "", 0.0, 40), vec!["Dire"]);
    assert_eq!(names(None, "underpriced", "", 0.0, 40), vec!["Grim"]);
    assert_eq!(names(None, "unlisted", "", 0.0, 40), vec!["Plain"]);
    assert_eq!(names(None, "waiting", "", 0.0, 40), vec!["New"]);
    assert_eq!(names(None, "all", "plain life", 0.0, 40), vec!["Plain"]);
    assert_eq!(names(None, "all", "", 50.0, 40), vec!["Dire", "Grim"]);
    assert_eq!(names(Some("public 1"), "all", "", 0.0, 40), vec!["Plain", "New"]);
    assert_eq!(names(None, "all", "", 0.0, 1), vec!["Dire"]);
    assert!(stash::table(&ctx, None, "all", "", 0.0, 1).unwrap().contains("the dearest 1 shown"));

    let item_desc = stash::describe_ref(&ctx, "Tab 1@0,1", None).unwrap();
    assert!(item_desc.ends_with(&format!("TEXT\n{cheap}")), "{item_desc}");
    assert!(item_desc.contains("~price 4 chaos") && item_desc.contains("probably too little"), "{item_desc}");

    assert!(stash::describe_ref(&ctx, "Ruby Ring", None).unwrap_err().contains("Tab 1@0,0"));
    assert!(stash::table(&ctx, Some("nothing"), "all", "", 0.0, 40).unwrap_err().contains("public 1"));
    assert!(stash::describe_ref(&ctx, "nothing", None).unwrap_err().contains("no items"));

    let marked = stash::mark(&ctx, Some("Plain"), "sold", Some("3 chaos"), None, true).unwrap();
    assert!(marked.contains("sold for 3 chaos"), "{marked}");
    assert_eq!(names(Some("public 1"), "all", "", 0.0, 40), vec!["New"]);
    let ledger = sales::Ledger::new(data, "Test", &ctx.pob, clock.clone()).unwrap();
    assert_eq!(ledger.rows.last().unwrap().got, Some(45.0));

    let back = stash::mark(&ctx, None, "back", None, Some("public 1"), false).unwrap();
    assert!(back.contains("back"));
    assert_eq!(names(Some("public 1"), "marked", "", 0.0, 40), vec!["Plain"]);
    stash::mark(&ctx, Some("Plain"), "undo", None, None, false).unwrap();
    assert!(stash::mark(&ctx, Some("Plain"), "listed", None, None, false).is_err());
    assert!(stash::mark(&ctx, Some("Plain"), "lost", None, None, false).is_err());
    assert!(names(None, "marked", "", 0.0, 40).is_empty());

    // Board
    let board_path = data.join("stash_job");
    assert!(stash_jobs::running(&board_path, now).is_none());
    assert!(stash::status(&ctx).contains("Nothing runs"));
    assert_eq!(stash_run::to_price(&base, &details, &[]).unwrap(), vec!["public 1"]);
    assert_eq!(stash_run::to_price(&base, &details, &["Tab 1".into()]).unwrap(), vec!["Tab 1"]);

    let mut board = Board::start(&board_path, "a test", "price", &["a".into(), "b".into()], None, now).unwrap();
    assert!(stash_jobs::running(&board_path, now).is_some());
    assert!(stash::status(&ctx).contains("RUNNING"));
    assert!(stash_jobs::running(&board_path, now + stash_jobs::SILENT + 1.0).is_none());
    assert!(stash_jobs::ask_to_stop(&board_path, now).unwrap());
    assert!(board.asked_to_stop());
    board.end(false, "well", now);
    assert!(stash_jobs::running(&board_path, now).is_none());
    assert!(stash::status(&ctx).contains("ended: well"));
    assert!(!Board::start(&board_path, "x", "price", &[], None, now).unwrap().asked_to_stop());
}

#[test]
fn triage_multi_tab_and_new_only() {
    let folder = tempfile::tempdir().unwrap();
    let clock = Hands::new();
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let asked_wire = asked.clone();
    let wire = Fake::new(move |url, body| {
        if url.contains("/data/stats") {
            return good(json!({"result": [{"id": "explicit", "entries": [{"id": "explicit.life", "text": "+# to maximum Life"}]}]}));
        }
        if url.contains("/search/") {
            let _ = body;
            return good(json!({"id": "q", "total": 50, "result": ["0", "1", "2"]}));
        }
        if url.contains("/fetch/") {
            return good(json!({"result": [
                {"id": "0", "item": {"ilvl": 80, "rarity": "Rare", "explicitMods": ["+30 to maximum Life"]}, "listing": {"price": {"amount": 5.0, "currency": "exalted"}}},
                {"id": "1", "item": {"ilvl": 80, "rarity": "Rare", "explicitMods": ["+30 to maximum Life"]}, "listing": {"price": {"amount": 9.0, "currency": "exalted"}}},
                {"id": "2", "item": {"ilvl": 80, "rarity": "Rare", "explicitMods": ["+30 to maximum Life"]}, "listing": {"price": {"amount": 12.0, "currency": "exalted"}}},
            ]}));
        }
        good(json!({}))
    });
    let mut shop = market(folder.path(), wire, clock.clone());
    common::know(&shop, "ninja Test", json!({"divine": 300.0, "divine orb": 300.0, "chaos": 15.0}), 0.0);

    let tab_a = folder.path().join("a");
    let tab_b = folder.path().join("b");
    let texts = vec![ring("Low", ""), ring("High", "~price 2 divine"), ring("Mid", "~price 3 chaos")];
    let files = vec![tab_a.clone(), tab_b.clone(), tab_a.clone()];

    let mut events = vec![];
    triage::triage(
        &texts,
        &mut shop,
        TriageOptions {
            details_files: Some(files.clone()),
            reuse: false,
            save: true,
            progress: Some(&mut |ev| {
                if ev["phase"] == "pricing" {
                    asked_wire.lock().unwrap().push(ev["item"].as_str().unwrap().split(' ').next().unwrap().into());
                }
                events.push(ev);
            }),
            ..TriageOptions::default()
        },
    )
    .unwrap();

    assert_eq!(*asked.lock().unwrap(), vec!["High", "Mid", "Low"]);
    let kept_a = store::load(&tab_a).unwrap();
    let kept_b = store::load(&tab_b).unwrap();
    assert_eq!(kept_a["left"], 0);
    assert_eq!(kept_b["left"], 0);
    let titles_of = |v: &Value| -> Vec<(String, Option<f64>, String)> {
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| (i["title"].as_str().unwrap().split(' ').next().unwrap().into(), i["worth"].as_f64(), i["state"].as_str().unwrap().into()))
            .collect()
    };
    assert_eq!(titles_of(&kept_a), vec![("Low".into(), Some(9.0), "done".into()), ("Mid".into(), Some(9.0), "done".into())]);
    assert_eq!(titles_of(&kept_b), vec![("High".into(), Some(9.0), "done".into())]);

    // new=true only searches the new item
    asked.lock().unwrap().clear();
    events.clear();
    let mut texts2 = texts.clone();
    texts2.push(ring("Late", ""));
    let mut files2 = files.clone();
    files2.push(tab_b.clone());
    triage::triage(
        &texts2,
        &mut shop,
        TriageOptions {
            details_files: Some(files2),
            reuse: false,
            save: true,
            only_new: true,
            progress: Some(&mut |ev| {
                if ev["phase"] == "pricing" {
                    asked_wire.lock().unwrap().push(ev["item"].as_str().unwrap().split(' ').next().unwrap().into());
                }
                events.push(ev);
            }),
            ..TriageOptions::default()
        },
    )
    .unwrap();
    assert_eq!(*asked.lock().unwrap(), vec!["Late"]);
    assert_eq!(events.last().unwrap(), &json!({"phase": "done", "done": 1, "total": 1}));
    assert_eq!(store::load(&tab_a).unwrap()["items"], kept_a["items"]);
    assert_eq!(titles_of(&store::load(&tab_b).unwrap()), vec![("High".into(), Some(9.0), "done".into()), ("Late".into(), Some(9.0), "done".into())]);
}

#[test]
fn stash_tab_details_money_groups_and_partial_add() {
    let rates = BTreeMap::from([("divine".into(), 300.0), ("chaos".into(), 15.0)]);
    let money_list: Vec<String> = [0.9, 12.0, 30.0, 300.0, 450.0].into_iter().map(|v| stash_tab::money(Some(v), &rates, true)).collect();
    assert_eq!(money_list, vec!["0.9 ex", "12 ex", "2 chaos", "1.0 div", "1.5 div"]);

    assert_eq!(stash_jobs::price_note(2.7 * 375.7, &BTreeMap::from([("divine".into(), 375.7), ("chaos".into(), 22.9)])), "~price 44 chaos");
    assert_eq!(stash_jobs::price_note(5.0, &rates), "~price 5 exalted");
    assert_eq!(stash_jobs::price_note(30.0, &rates), "~price 2 chaos");
    assert_eq!(stash_jobs::price_note(450.0, &rates), "~price 30 chaos");

    for (verdict, _) in SAYS {
        let Some(v) = verdict else { continue };
        let matched: Vec<&str> = GROUPS[1..GROUPS.len() - 1]
            .iter()
            .filter(|(name, _)| stash_tab::in_group(&StashItem { verdict: Some((*v).into()), ..StashItem::default() }, name))
            .map(|(name, _)| *name)
            .collect();
        assert_eq!(matched.len(), 1, "verdict {v} matched {matched:?}");
        if v == "SALVAGE" {
            assert_eq!(matched, vec!["Salvage"]);
        }
        if v == "DISENCHANT" {
            assert_eq!(matched, vec!["Disenchant"]);
        }
    }

    // hotkey parsing
    assert_eq!(stash_jobs::hotkey("Alt+E").unwrap(), ("Alt+E".into(), vec![0x12, b'E' as u32]));
    assert_eq!(stash_jobs::hotkey("F5").unwrap(), ("F5".into(), vec![0x74]));
    assert!(stash_jobs::hotkey("Ctrl+C").is_err());
    assert!(stash_jobs::hotkey("Alt+F4").is_err());
    assert!(stash_jobs::hotkey("E").is_err());

    // icons host enforcement
    assert!(stash_icons::download("https://example.com/x.png").is_none());

    // wealth
    let folder = tempfile::tempdir().unwrap();
    let wealth_file = folder.path().join("wealth");
    stash_jobs::snapshot(&wealth_file, "a", 10.0, 100.0).unwrap();
    stash_jobs::snapshot(&wealth_file, "b", 5.0, 200.0).unwrap();
    stash_jobs::snapshot(&wealth_file, "a", 1.0, 300.0).unwrap();
    let rows = vec![
        sales::Row { state: "sold".into(), ended: Some(250.0), got: Some(3.0), ..sales::Row::default() },
        sales::Row { state: "listed".into(), ended: Some(0.0), got: Some(9.0), ..sales::Row::default() },
    ];
    stash_jobs::snapshot(&wealth_file, stash_jobs::ALL, 6.0, 400.0).unwrap(); // it would count every tab twice
    let (listed, sold_pts) = stash_jobs::wealth(&wealth_file, &rows).unwrap();
    assert_eq!(listed.iter().map(|(_, v)| *v).collect::<Vec<_>>(), vec![10.0, 15.0, 6.0]);
    assert_eq!(sold_pts, vec![(250.0, 3.0)]);

    // partial add & take_out
    let partial = folder.path().join("partial.txt");
    let make_ring = |name: &str| format!("Item Class: Rings\nRarity: Rare\n{name}\nRuby Ring\n--------\n+5 to Strength");
    let first = stash_tab::add(&partial, &[(0, 0, 1, 1, make_ring("One")), (0, 1, 1, 1, make_ring("Two"))], &HashSet::new()).unwrap();
    stash_tab::take_out(&partial, (0, 1), "salvaged").unwrap();
    let more = stash_tab::add(
        &partial,
        &[
            (0, 0, 1, 1, make_ring("Three")),
            (1, 0, 1, 1, make_ring("One")),
            (2, 0, 1, 1, make_ring("Two")),
            (0, 0, 1, 1, make_ring("One") + "\n--------\nNote: ~price 1 chaos"),
            (3, 0, 1, 1, make_ring("Four")),
        ],
        &HashSet::new(),
    )
    .unwrap();
    assert_eq!(first, vec![(0, 0), (0, 1)]);
    assert_eq!(more, vec![(0, 0), (3, 0)]);
    let scan = stash_tab::read_scan(&partial).unwrap();
    assert_eq!(scan.iter().map(|r| (r.0, r.1)).collect::<Vec<_>>(), vec![(0, 0), (3, 0)]);
    assert!(scan[0].4.contains("~price 1 chaos"));
    assert!(!stash_tab::gone(&partial).unwrap().is_empty());

    // Progress
    let mut progress = Progress::new(100.0);
    progress.take(&json!({"phase": "pricing", "done": 0, "total": 4, "searches": 4, "item": "a"}), 100.0);
    progress.take(&json!({"phase": "pricing", "done": 2, "total": 4, "searches": 2, "item": "b"}), 130.0);
    assert_eq!(progress.seconds_left(130.0), 30.0);
    let mut reading = Progress::new(100.0);
    reading.take(&json!({"phase": "public", "done": 10, "total": 63}), 100.0);
    reading.take(&json!({"phase": "limit", "wait": 60}), 100.0);
    assert_eq!(reading.words(110.0), "reading your public tabs on the trade site: 10 of 63 | waiting for the trade site limit: 0:50 | 0:10 so far");
    let mut finding = Progress::new(100.0);
    finding.take(&json!({"phase": "listing", "done": 40, "total": 277}), 100.0);
    assert!(finding.words(100.0).contains("finding your public items on the trade site: 40 of 277"));
    progress.take(&json!({"phase": "pricing", "done": 3, "total": 9, "searches": 4, "cheap": true}), 99.0);
    assert!(progress.words(99.0).contains("you can stop here"));
    progress.take(&json!({"phase": "limit", "wait": 120}), 100.0);
    assert!(progress.words(130.0).contains("waiting for the trade site limit: 1:30"));
}

#[test]
fn a_trial_key_is_priced_as_an_item() {
    let folder = tempfile::tempdir().unwrap();
    let site = common::selling(5000, &[1.0, 1.0, 1.0, 2.0]);
    let mut shop = market(folder.path(), site.clone(), Hands::new());
    common::know(&shop, "ninja Test", json!({"divine": 300.0, "divine orb": 300.0, "chaos": 15.0}), 0.0);
    let text = "Item Class: Trial Coins\nRarity: Currency\nDjinn Barya\n--------\nArea Level: 80\nNumber of Trials: 4\n--------\nItem Level: 80\n--------\n\"Take me to the Trial of the Sekhemas.\nI will serve.\"\n--------\nTake this item to the Relic Altar at the Trial of the Sekhemas.";
    let found = exilekit::one::price(&mut shop, text, 2.0, None, false).unwrap();
    assert_eq!((found["worth"].as_f64(), site.count()), (Some(1.0), 2), "one search, and its listings");
    let asked = site.query();
    assert_eq!((&asked["type"], &asked["filters"]["type_filters"]["filters"]), (&json!("Djinn Barya"), &json!({"ilvl": {"min": 80}})));
}

#[test]
fn judge_safety_rules() {
    let folder = tempfile::tempdir().unwrap();
    let clock = Hands::new();
    let mut shop = market(folder.path(), refusing(), clock);
    common::know(&shop, "ninja Test", json!({"divine": 300.0, "divine orb": 300.0, "chaos": 15.0}), 0.0);

    let plain = parse(&ring("Plain", ""));
    let bare_base = parse("Item Class: Belts\nRarity: Normal\nUtility Belt\n--------\nItem Level: 60");
    assert_ne!(triage::judge(&mut shop, &bare_base, None, 2.0, true, None).unwrap().verdict, "CHECK");
    let enchanted = parse("Item Class: Amulets\nRarity: Normal\nGold Amulet\n--------\nItem Level: 60\n--------\nAllocates Warding Potions (enchant)");
    assert_eq!(triage::judge(&mut shop, &enchanted, None, 2.0, true, None).unwrap().verdict, "CHECK");

    let tablet = parse("Item Class: Tablet\nRarity: Magic\nBreach Tablet\n--------\nItem Level: 80\n--------\n+10% increased Quantity");
    let flask = parse("Item Class: Life Flasks\nRarity: Magic\nGargantuan Life Flask\n--------\nItem Level: 80\n--------\n10% increased Amount");
    assert!(triage::worth_pricing(&tablet) && !triage::worth_pricing(&flask));

    let jewel = parse("Item Class: Jewels\nRarity: Magic\nEmerald\n--------\nItem Level: 60\n--------\n10% increased Fire Damage");
    assert!(triage::worth_pricing(&jewel));

    // cheap prediction is never destroyed
    let pred = Price { history: Some("cheap".into()), typical: Some(1.0), low: Some(1.0), how: "x".into(), ..Price::default() };
    let v = triage::judge(&mut shop, &plain, None, 2.0, false, Some(pred)).unwrap();
    assert_eq!(v.verdict, "KEEP");
    assert!(v.why.contains("not searched"));

    // borrowed same-item price is never destroyed
    let borrowed = Price { history: Some("same".into()), typical: Some(1.0), low: Some(1.0), matches: Some(50), how: "x".into(), ..Price::default() };
    let mut low_ilvl = plain.clone();
    low_ilvl.ilvl = 60;
    let v = triage::judge(&mut shop, &low_ilvl, None, 2.0, false, Some(borrowed)).unwrap();
    assert_eq!(v.verdict, "KEEP");
    assert_eq!(v.worth, Some(1.0));

    // asking much more than price -> CHECK
    let mut asked_high = low_ilvl.clone();
    asked_high.note = "~b/o 6 chaos".into();
    let cheap_price = Price { typical: Some(1.0), low: Some(1.0), matches: Some(2966), how: "x".into(), ..Price::default() };
    assert_eq!(triage::judge(&mut shop, &asked_high, None, 2.0, false, Some(cheap_price.clone())).unwrap().verdict, "CHECK");
    let mut asked_low = low_ilvl.clone();
    asked_low.note = "~b/o 1 exalted".into();
    assert_eq!(triage::judge(&mut shop, &asked_low, None, 2.0, false, Some(cheap_price)).unwrap().verdict, "DISENCHANT");

    // few listings that differ a lot -> CHECK
    let wild = Price { typical: Some(22.0), low: Some(22.0), high: Some(900.0), matches: Some(4), how: "x".into(), ..Price::default() };
    assert_eq!(triage::judge(&mut shop, &low_ilvl, None, 2.0, false, Some(wild)).unwrap().verdict, "CHECK");
    let tight = Price { typical: Some(22.0), low: Some(22.0), high: Some(60.0), matches: Some(4), how: "x".into(), ..Price::default() };
    assert_eq!(triage::judge(&mut shop, &low_ilvl, None, 2.0, false, Some(tight)).unwrap().verdict, "SELL");
    let many = Price { typical: Some(22.0), low: Some(22.0), high: Some(900.0), matches: Some(400), how: "x".into(), ..Price::default() };
    assert_eq!(triage::judge(&mut shop, &low_ilvl, None, 2.0, false, Some(many)).unwrap().verdict, "SELL");
}

#[test]
fn public_tabs_changes_save_and_sold_history() {
    let folder = tempfile::tempdir().unwrap();
    let data = folder.path();
    let base = data.join("open.txt");
    let tab_file = data.join("tabs").join("public 1.txt");
    fs::create_dir_all(data.join("tabs")).unwrap();
    let clock = Hands::new();
    let mut shop = market(data, refusing(), clock.clone());
    common::know(&shop, "ninja Test", json!({"divine": 300.0, "divine orb": 300.0, "chaos": 15.0}), 0.0);

    let known = HashMap::from([("Ruby Ring".into(), "Rings".into())]);
    let made = |name: &str, life: u32| {
        json!({"name": name, "typeLine": "Ruby Ring", "baseType": "Ruby Ring", "rarity": "Rare", "ilvl": 80, "frameType": 2, "properties": [],
               "explicitMods": [{"description": format!("+{life} to maximum Life")}], "league": "Test"})
    };
    let orb = json!({"typeLine": "Regal Orb", "baseType": "Regal Orb", "frameType": 5, "stackSize": 3, "properties": []});
    let asked = json!({"type": "~price", "amount": 5, "currency": "chaos"});
    let text_of = |item: Value, price: Value| public_tabs::text_of(&json!({"item": item, "listing": {"price": price}}), &known);

    let t1 = text_of(made("One", 30), asked.clone());
    let t2 = text_of(made("Two", 30), asked.clone());
    let t3 = text_of(made("Three", 30), asked.clone());
    let torb = text_of(orb.clone(), Value::Null);
    fs::write(&tab_file, format!("===== public 0,0 1x1 =====\n{t1}\n===== public 0,1 1x1 =====\n{t2}\n===== public 0,2 1x1 =====\n{torb}\n")).unwrap();
    store::save(data.join("tabs").join("public 1"), &json!({"items": [{"text": bare(&t1), "worth": 60.0}]})).unwrap();
    store::save(stash_tab::left_file(&base), &json!({"items": [{"title": "Three", "text": t3, "tab": "public 1", "asked": 75.0, "time": 0.0}]})).unwrap();

    // partial save creates tab and adds to it
    let partial_entry = json!({"listing": {"stash": {"name": "19", "x": 10, "y": 0}}, "item": made("Alpha", 30)});
    let partial_entry2 = json!({"listing": {"stash": {"name": "19", "x": 0, "y": 0}}, "item": made("Beta", 30)});
    public_tabs::save(&mut shop, &base, &[partial_entry], &known, &|_| None, &mut |_| {}, true).unwrap();
    public_tabs::save(&mut shop, &base, &[partial_entry2], &known, &|_| None, &mut |_| {}, true).unwrap();
    assert_eq!(stash_tab::read_scan(&data.join("tabs").join("public 19.txt")).unwrap().len(), 2);
    fs::remove_file(data.join("tabs").join("public 19.txt")).unwrap();

    // sold history recording
    assert_eq!(sold::moment("2026-12-28T10:00:00Z").unwrap(), 1798452000.0);
    let sale =
        |id: &str, item: Value, amount: f64, unit: &str, when: &str| json!({"item_id": id, "time": when, "price": {"amount": amount, "currency": unit}, "item": item});
    let rates = BTreeMap::from([("divine".into(), 300.0), ("chaos".into(), 15.0)]);
    let answer = json!({"result": [
        sale("1", made("One", 30), 4.0, "chaos", "2026-12-28T10:00:00Z"),
        sale("3", made("Three", 30), 4.0, "chaos", "2026-12-28T10:00:00Z"),
        sale("4", orb.clone(), 4.0, "chaos", "2026-12-28T10:00:00Z"),
        sale("5", made("Five", 30), 1.0, "strange-orb", "2026-12-28T10:00:00Z"),
        sale("6", json!({"name": "Six", "typeLine": "Ruby Ring", "baseType": "Ruby Ring", "rarity": "Rare", "ilvl": 80, "frameType": 2, "properties": [], "explicitMods": [], "league": "Another"}), 4.0, "chaos", "2026-12-28T10:00:00Z"),
        {"item_id": "7"},
    ]});
    let first = sold::record(data, "Test", &shop.pob, &base, &rates, &answer, &known, clock.clone()).unwrap();
    assert_eq!(first.new, vec!["One, Ruby Ring", "Three, Ruby Ring", "Regal Orb"]);
    assert_eq!(first.unknown, 2);

    let ledger = sales::Ledger::new(data, "Test", &shop.pob, clock.clone()).unwrap();
    let one_row = ledger.rows.iter().find(|r| r.title == "One, Ruby Ring").unwrap();
    assert_eq!((one_row.got, one_row.asked, one_row.guess), (Some(60.0), Some(75.0), Some(60.0)));
    assert_eq!(one_row.ended, Some(1798452000.0));
    let left_items = stash_tab::read_scan(&tab_file).unwrap();
    assert_eq!(left_items.iter().map(|r| r.4.lines().nth(2).unwrap()).collect::<Vec<_>>(), vec!["Two", "Regal Orb"]);
    assert_eq!(store::load(stash_tab::left_file(&base)).unwrap()["items"], json!([]));

    // same answer again changes nothing
    let second = sold::record(data, "Test", &shop.pob, &base, &rates, &answer, &known, clock.clone()).unwrap();
    assert!(second.new.is_empty());

    // taken back after 2 readings apart
    let left_entry = |name: &str| json!({"title": name, "text": text_of(made(name, 30), asked.clone()), "tab": "public 1", "asked": 75.0, "time": 1000000.0});
    let stack_entry = json!({"title": "Orb", "text": text_of(json!({"typeLine": "Regal Orb", "baseType": "Regal Orb", "frameType": 5, "stackSize": 7, "properties": []}), Value::Null), "tab": "public 1", "asked": Value::Null, "time": 1000000.0});
    store::save(stash_tab::left_file(&base), &json!({"items": [left_entry("Mine"), stack_entry]})).unwrap();
    let read_at = |minutes: f64, items: Vec<Value>| {
        let c = Hands::new();
        let shift = 1000000.0 + 60.0 * minutes - c.now();
        c.turn(shift);
        sold::record(data, "Test", &shop.pob, &base, &rates, &json!({"result": items}), &known, c).unwrap().back
    };
    assert!(read_at(5.0, vec![]).is_empty());
    assert!(read_at(30.0, vec![]).is_empty());
    assert!(read_at(31.0, vec![]).is_empty());
    assert!(read_at(60.0, vec![json!({"item_id": "9"})]).is_empty());
    assert_eq!(read_at(61.0, vec![]), vec!["Mine"]);

    // public_tabs::changes
    let listed = |name: &str, tab: &str| {
        json!({"listing": {"stash": {"name": tab, "x": 0, "y": 0}},
               "item": {"name": format!("{name} Loop"), "typeLine": "Ruby Ring", "baseType": "Ruby Ring", "rarity": "Rare", "ilvl": 80, "frameType": 2, "explicitMods": ["+30 to maximum Life"]}})
    };
    let pub1 = data.join("tabs").join("public 1.txt");
    fs::write(&pub1, format!("===== x 0,0 1x1 =====\n{}\n===== x 0,1 1x1 =====\n{}\n", ring("Plain", ""), ring("New", ""))).unwrap();
    let (left, missing) = public_tabs::changes(&base, &[listed("Plain", "1")], &known, clock.now()).unwrap();
    assert_eq!(left.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), vec!["New Loop, Ruby Ring"]);
    assert!(missing.is_empty());
    let (left2, missing2) = public_tabs::changes(&base, &[listed("Plain", "2")], &known, clock.now()).unwrap();
    assert!(left2.is_empty() && missing2 == vec!["public 1"]);
}

#[test]
fn one_item_choices_and_link() {
    let folder = tempfile::tempdir().unwrap();
    let clock = Hands::new();
    let wire = Fake::new(|url, _| {
        if url.contains("/data/stats") {
            return good(json!({"result": [{"id": "explicit", "entries": [
                {"id": "explicit.life", "text": "+# to maximum Life"},
                {"id": "explicit.res", "text": "+#% to Fire Resistance"}
            ]}]}));
        }
        good(json!({}))
    });
    let mut shop = Market::new(folder.path(), "Test", Path::new("no pob"), wire, clock).unwrap();
    let item = parse("Item Class: Rings\nRarity: Rare\nDire Loop\nRuby Ring\n--------\nItem Level: 80\n--------\n+80 to maximum Life\n+30% to Fire Resistance");
    let ch = exilekit::one::choices(&mut shop, &item).unwrap();
    assert_eq!(ch.len(), 2);
    assert_eq!(ch[0].1, Some(64.0));
    assert!(ch[0].2);
    let url = exilekit::one::link(&mut shop, &item, None).unwrap();
    assert!(url.starts_with("https://www.pathofexile.com/trade2/search/poe2/Test?q="));
}
