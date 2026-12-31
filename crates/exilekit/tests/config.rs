// SPDX-License-Identifier: AGPL-3.0-only
//! The settings part of the test suite, and where the data are,
use exilekit::{config, program};
use serde_json::json;
use std::{fs, os::windows::fs::OpenOptionsExt, path::Path, thread, time::Duration};

#[test]
fn a_missing_setting_has_its_usual_value() {
    let home = tempfile::tempdir().unwrap();
    fs::write(home.path().join("config.json"), r#"{"league": "Mine"}"#).unwrap();
    let settings = config::Settings::of(home.path()).unwrap();
    assert_eq!((settings.ehp_weight, settings.league.as_str(), settings.budgets.as_slice()), (0.5, "Mine", [20.0, 150.0, 1000.0].as_slice()));
}

#[test]
fn the_first_start_makes_the_file() {
    let home = tempfile::tempdir().unwrap();
    let settings = config::Settings::of(home.path().join("new user")).unwrap();
    assert!(home.path().join("new user").join("config.json").exists() && home.path().join("new user").join("data").is_dir());
    assert_eq!(settings.disabled_skills, "Barrage");
}

#[test]
fn a_broken_file_is_named_with_what_to_do() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("config.json");
    fs::write(&path, "{ no").unwrap();
    assert!(config::Settings::of(home.path()).unwrap_err().to_string().contains("config.json cannot be read"));
    fs::write(&path, "[1]").unwrap();
    assert!(config::Settings::of(home.path()).unwrap_err().to_string().contains("Correct it, or delete it"));
}

#[test]
fn settings_are_saved_although_another_program_reads_them() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("config.json");
    fs::write(&path, r#"{"a": 1}"#).unwrap();
    let held = fs::OpenOptions::new().read(true).share_mode(3).open(&path).unwrap(); // as Python opens it: no renaming over it
    let other = thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        drop(held)
    });
    config::write(&path, json!({"a": 2}).as_object().unwrap()).unwrap();
    other.join().unwrap();
    assert_eq!(serde_json::Value::from(config::read(&path).unwrap()), json!({"a": 2}));
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 1);
}

#[test]
fn where_the_data_are() {
    let folder = tempfile::tempdir().unwrap();
    let app = folder.path().join("app");
    fs::create_dir(&app).unwrap();
    let home = |chosen: Option<&Path>| program::home_of(chosen, &app, folder.path());
    let current = folder.path().join("ExileKit");
    let legacy = folder.path().join("PoE2 Tools");
    assert_eq!(home(None), current);
    fs::create_dir(&legacy).unwrap();
    assert_eq!(home(None), legacy);
    fs::create_dir(&current).unwrap();
    assert_eq!(home(None), current);
    fs::write(app.join(program::PORTABLE), "").unwrap();
    assert_eq!(home(None), app); // a portable one beside itself
    assert_eq!(home(Some(folder.path())), folder.path()); // unless a folder is named

    let repo = folder.path().join("repo");
    let target_debug = repo.join("target").join("debug");
    fs::create_dir_all(&target_debug).unwrap();
    fs::write(repo.join("Cargo.toml"), "[workspace]").unwrap();
    fs::write(repo.join("config.example.json"), "{}").unwrap();
    assert_eq!(program::source_root(&target_debug).as_deref(), Some(repo.as_path()));
    assert_eq!(program::source_root(&app), None);
}
