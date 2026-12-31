// SPDX-License-Identifier: AGPL-3.0-only
//! the test suite the database, and taking over the files of older versions.
use exilekit::store::{self, Error, Put};
use serde_json::{Map, Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    thread,
};

fn map(value: Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

fn write(folder: &Path, name: &str, text: impl ToString) -> PathBuf {
    let path = folder.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, text.to_string()).unwrap();
    path
}

fn names(folder: &Path) -> Vec<String> {
    fs::read_dir(folder).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect()
}

#[test]
fn documents_and_collections() {
    let home = tempfile::tempdir().unwrap();
    let inside = |name: &str| home.path().join(name);
    // reading what was never saved makes no file
    assert_eq!(store::load(inside("a")).unwrap(), json!({}));
    assert!(store::entries(inside("a"), "").unwrap().is_empty());
    assert_eq!(store::stamp(inside("a")).unwrap(), 0.0);
    assert!(names(home.path()).is_empty());
    // a tab is in the database of the data folder
    let tab = inside("tabs").join("public 1");
    store::save(&tab, &json!({"é": [1, null]})).unwrap();
    assert_eq!(store::load(&tab).unwrap(), json!({"é": [1, null]}));
    assert_eq!(names(home.path()), [store::NAME]);
    // documents are found by how they begin
    assert_eq!(store::documents(inside("tabs").join("pub")).unwrap(), std::slice::from_ref(&tab));
    assert!(store::documents(inside("pub")).unwrap().is_empty());
    // every change has a later stamp
    let before = store::stamp(&tab).unwrap();
    store::save(&tab, &json!({})).unwrap();
    assert!(store::stamp(&tab).unwrap() > before);
    // entries are added, written over and taken out, and the stamp tells
    let c = inside("c");
    store::put(&c, &map(json!({"x": 1, "y": 2})), Put::default()).unwrap();
    let before = store::stamp(&c).unwrap();
    store::put(&c, &map(json!({"x": 3})), Put { gone: vec!["y".into()], ..Put::default() }).unwrap();
    assert_eq!(store::entries(&c, "").unwrap(), map(json!({"x": 3})));
    assert_eq!(store::entry(&c, "y").unwrap(), None);
    assert!(store::stamp(&c).unwrap() > before);
    // only the newest are kept
    let nine = (0..9).map(|n| (n.to_string(), json!(n))).collect();
    store::put(&c, &nine, Put { keep: Some(3), ..Put::default() }).unwrap();
    assert_eq!(store::entries(&c, "").unwrap().keys().collect::<Vec<_>>(), ["6", "7", "8"]);
    // after an error nothing of a transaction stays
    let spoiled = store::transaction(&c, || {
        store::put(&c, &map(json!({"half": 1})), Put::default())?;
        store::save(inside("d"), &json!({"half": 1}))?;
        Err::<(), _>(Error::Other("no".into()))
    });
    assert_eq!(spoiled.unwrap_err().to_string(), "no");
    assert_eq!(store::entry(&c, "half").unwrap(), None);
    assert!(!store::exists(inside("d")).unwrap());
}

#[test]
fn a_document_gets_another_name_and_leaves() {
    let home = tempfile::tempdir().unwrap();
    let (a, b) = (home.path().join("a"), home.path().join("b"));
    store::save(&a, &json!([1])).unwrap();
    store::rename(&a, &b).unwrap();
    assert_eq!((store::exists(&a).unwrap(), store::load(&b).unwrap()), (false, json!([1])));
    store::save(&a, &json!([2])).unwrap();
    assert!(store::rename(&a, &b).unwrap_err().to_string().contains("already"));
    store::remove(&b).unwrap();
    assert!(!store::exists(&b).unwrap());
}

/// Not a test of its own: what the three programs of the next one run.
#[test]
fn helper_that_writes() {
    let (Ok(path), Ok(name)) = (std::env::var("STORE_BUSY"), std::env::var("STORE_NAME")) else { return };
    let count = format!("{path} count");
    for number in 0..50 {
        store::put(&path, &map(json!({format!("{name} {number}"): number})), Put::default()).unwrap();
        store::transaction(&count, || {
            let n = store::load(&count)?["n"].as_i64().unwrap_or(0);
            store::save(&count, &json!({"n": n + 1}))
        })
        .unwrap();
    }
}

#[test]
fn three_programs_that_write_at_once_lose_nothing() {
    let home = tempfile::tempdir().unwrap();
    let busy = home.path().join("busy");
    let others: Vec<_> = ["a", "b", "c"]
        .map(|name| {
            Command::new(std::env::current_exe().unwrap()).args(["helper_that_writes", "--exact"]).env("STORE_BUSY", &busy).env("STORE_NAME", name).spawn().unwrap()
        })
        .into();
    for mut one in others {
        assert!(one.wait().unwrap().success());
    }
    assert_eq!(store::entries(&busy, "").unwrap().len(), 150);
    assert_eq!(store::load(home.path().join("busy count")).unwrap(), json!({"n": 150}));
}

#[test]
fn files_of_versions_before_the_database() {
    let home = tempfile::tempdir().unwrap();
    let (folder, league) = (home.path(), "Some League");
    let inside = |name: &str| folder.join(name);
    let row = |id: &str| json!({"id": id, "title": "Old Loop, Ruby Ring", "since": 5, "ended": 9, "got": 3.0});
    for (name, value) in [
        ("window.json", json!({"narrow": true})),
        ("tabs/public 1.json", json!({"items": []})),
        ("tabs/public 1.icons.json", json!({"0,0": "x"})),
        ("sales.json", json!({league: [row("i"), row("j")]})),
        ("price_cache.json", json!({"k": {"time": 7, "price": null}})),
        ("combos.json", json!({league: {"prices": {"Rings|[]": {"time": 1, "price": 2}}, "learned": {"Rings": [["n", []]]}}})),
        ("price_history.json", json!({league: [{"id": "h", "time": 4}]})),
        ("wealth.json", json!({"points": [{"time": 1, "tab": "a", "value": 2.0}]})),
        ("rate_state.json", json!({"blocked": 12.0})),
        ("public_items.json", json!({"text": {"name": "n"}})),
        ("mine.json", json!({"a": 1})),
        ("expedition/view.json", json!({"lines": 5})),
        ("removed_tabs/17/public 2.json", json!({"left": 4})),
    ] {
        write(folder, name, value);
    }
    write(folder, "rate_log.jsonl", "{\"wait\": 1}\n{\"wait\": 2}\n");
    write(folder, "upgrades_ring.json", "{ broken");
    // documents of older versions are there
    assert_eq!(store::load(inside("window")).unwrap(), json!({"narrow": true}));
    assert_eq!(store::load(inside("tabs/public 1.icons")).unwrap(), json!({"0,0": "x"}));
    assert_eq!(store::load(inside("rate_state")).unwrap(), json!({"blocked": 12.0}));
    assert_eq!(store::load(inside("expedition/view")).unwrap(), json!({"lines": 5}));
    assert_eq!(store::load(inside("removed_tabs/17/public 2")).unwrap(), json!({"left": 4}));
    // and collections
    assert_eq!(store::entry(inside("price_cache"), "k").unwrap().unwrap(), json!({"time": 7, "price": null}));
    assert_eq!(store::entry(inside("public_items"), "text").unwrap().unwrap(), json!({"name": "n"}));
    assert_eq!(store::entries(inside("rate_log"), "").unwrap().values().map(|e| e["wait"].as_i64().unwrap()).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(store::entry(inside("combos"), &format!("{league}|learned|Rings")).unwrap().unwrap(), json!([["n", []]]));
    assert_eq!(store::entry(inside("price_history"), &format!("{league}|h")).unwrap().unwrap()["time"], 4);
    assert_eq!(store::entries(inside("wealth"), "").unwrap().keys().collect::<Vec<_>>(), ["0000000001.000000|a"]);
    assert_eq!(store::entries(inside("sales"), &format!("{league}|")).unwrap().values().map(|r| r["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>(), ["i", "j"]);
    // the files are moved away, not deleted; a broken one and one of the user stay
    let away = inside("backup").join("json files");
    assert!(away.join("sales.json").exists() && away.join("tabs").join("public 1.json").exists() && !inside("sales.json").exists());
    assert!(inside("upgrades_ring.json").exists() && inside("mine.json").exists() && !store::exists(inside("upgrades_ring")).unwrap());
    // files are taken over once
    write(folder, "window.json", json!({"narrow": false}));
    assert_eq!(store::load(inside("window")).unwrap(), json!({"narrow": true}));
}

#[test]
fn databases_that_cannot_be_used() {
    let home = tempfile::tempdir().unwrap();
    let window = home.path().join("window");
    store::save(&window, &json!(1)).unwrap();
    rusqlite::Connection::open(home.path().join(store::NAME)).unwrap().execute_batch("PRAGMA user_version = 99").unwrap();
    assert!(store::load(&window).unwrap_err().to_string().contains("newer version"));
    write(home.path(), &format!("bad/{}", store::NAME), "this is not a database, only text that is long enough to look at".repeat(20));
    let error = store::save(home.path().join("bad").join("x"), &json!(1)).unwrap_err();
    assert!(matches!(error, Error::Store(_)) && error.to_string().contains(store::NAME));
}

#[test]
fn programs_that_start_together_all_see_the_old_data() {
    let home = tempfile::tempdir().unwrap();
    write(home.path(), "both/window.json", json!({"narrow": true}));
    let window = home.path().join("both").join("window");
    let readers: Vec<_> = (0..6)
        .map(|_| {
            let window = window.clone();
            thread::spawn(move || store::load(window).unwrap())
        })
        .collect();
    for reader in readers {
        assert_eq!(reader.join().unwrap(), json!({"narrow": true}));
    }
}

#[test]
fn existing_profile_is_used_without_splitting_its_database() {
    let dir = tempfile::tempdir().unwrap();
    let key = dir.path().join("settings");
    store::save(&key, &serde_json::json!({"n":1})).unwrap();
    let current = dir.path().join(store::NAME);
    let legacy = dir.path().join("poe2.db");
    std::fs::rename(&current, &legacy).unwrap();
    assert_eq!(store::load(&key).unwrap()["n"], 1);
    store::save(&key, &serde_json::json!({"n":2})).unwrap();
    assert_eq!(store::load(&key).unwrap()["n"], 2);
    assert!(!current.exists());
}
