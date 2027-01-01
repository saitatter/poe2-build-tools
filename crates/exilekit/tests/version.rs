// SPDX-License-Identifier: AGPL-3.0-only
//! The part of the test suite about new versions.
use exilekit::{
    store, update,
    version::{self, Installer, Release},
};
use serde_json::json;
use std::{cell::RefCell, fs};

#[test]
fn a_new_version() {
    let folder = tempfile::tempdir().unwrap();
    let (kept, asked) = (folder.path().join("version"), RefCell::new(vec![]));
    let released = |name: &str, page: &str, now: f64| {
        let (name, page) = (name.to_owned(), page.to_owned());
        version::newer(
            &kept,
            "1.2.3",
            || {
                asked.borrow_mut().push(name.clone());
                Ok(Release { version: name, page, installer: None })
            },
            now,
        )
    };
    let page = "https://github.com/x";
    assert_eq!(version::numbers("v1.2.3"), Some([1, 2, 3]));
    // without a network nothing is said, nor kept
    assert_eq!(version::newer(&kept, "1.2.3", || Err("no network".into()), 1e8), None);
    assert_eq!(store::load(&kept).unwrap(), serde_json::json!({}));
    // a newer one is found, and asked for once a day
    let found = Some(Release { version: "99.10.0".into(), page: page.into(), installer: None });
    assert_eq!(released("v99.10.0", page, 1e9), found);
    assert_eq!(released("v99.11.0", page, 1e9 + 3600.0), found);
    assert_eq!(*asked.borrow(), ["v99.10.0"]);
    // the same, an older one, none at all and one for testers are not
    for (n, name) in ["v1.2.3", "v0.0.1", "", "v99.0.0-rc.1"].iter().enumerate() {
        assert_eq!(released(name, page, 2e9 + n as f64 * 1e6), None);
    }
    // only a page of GitHub is opened
    assert_eq!(released("v99.0.0", "https://github.com.evil.net/x", 3e9), None);
}

/// The SHA-256 of "abc", from FIPS 180-2.
const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

#[test]
fn the_installer_of_a_release() {
    let url = format!("{}v9.0.0/{}", update::FILES, update::INSTALLER);
    let release = |name: &str, url: &str, digest: serde_json::Value| {
        let other = json!({"name": "other.zip", "browser_download_url": "x", "size": 1, "digest": "sha256:00"});
        let file = json!({"name": name, "browser_download_url": url, "size": 3, "digest": digest});
        version::release_of(&json!({"tag_name": "v9.0.0", "html_url": "https://github.com/x", "assets": [other, file]}))
    };
    let good = json!(format!("sha256:{ABC}"));
    let found = release(update::INSTALLER, &url, good.clone());
    assert_eq!(found.installer, Some(Installer { url: url.clone(), size: 3, sha256: ABC.into() }));
    assert!(release(update::INSTALLER, &url.to_lowercase(), good.clone()).installer.is_some());
    // without a checksum, from elsewhere or under another name there is only the page
    assert_eq!(release(update::INSTALLER, &url, json!(null)).installer, None);
    assert_eq!(release(update::INSTALLER, "https://github.com/someone/else/releases/download/v9.0.0/x.exe", good.clone()).installer, None);
    assert_eq!(release("poe2-tools-windows-x64-installer.exe", &url, good).installer, None);
    // it is still known later the same day, when GitHub is not asked
    let folder = tempfile::tempdir().unwrap();
    let kept = folder.path().join("version");
    for now in [1e9, 1e9 + 60.0] {
        let ask = || if now == 1e9 { Ok(found.clone()) } else { Err("asked again".into()) };
        assert_eq!(version::newer(&kept, "1.2.3", ask, now).unwrap().installer, found.installer);
    }
}

#[test]
fn only_the_whole_and_right_installer_is_kept() {
    let folder = tempfile::tempdir().unwrap();
    let to = folder.path().join("update");
    let installer = Installer { url: String::new(), size: 3, sha256: ABC.into() };
    for (sent, says) in [("ab", "broke off"), ("abcd", "larger"), ("abd", "SHA-256")] {
        assert!(update::keep(sent.as_bytes(), &installer, &to, |_| true).unwrap_err().contains(says), "{sent}");
        assert_eq!(fs::read_dir(&to).unwrap().count(), 0, "nothing is left of {sent}");
    }
    assert_eq!(update::keep("abc".as_bytes(), &installer, &to, |_| false).unwrap_err(), "stopped");
    let mut told = vec![];
    let file = update::keep("abc".as_bytes(), &installer, &to, |got| {
        told.push(got);
        true
    })
    .unwrap();
    assert_eq!((fs::read_to_string(&file).unwrap().as_str(), told), ("abc", vec![3]));
    update::clean_up(&to);
    assert!(!to.exists());
}

#[test]
fn only_an_installed_app_updates_itself() {
    let app = tempfile::tempdir().unwrap();
    assert!(!update::installed(app.path()), "a build of the source");
    fs::write(app.path().join("unins000.exe"), "").unwrap();
    assert!(update::installed(app.path()));
    fs::write(app.path().join("portable.txt"), "").unwrap();
    assert!(!update::installed(app.path()));
    // the script of the installer has the same names
    let script = include_str!("../../../packaging/installer.iss");
    let named = script.lines().find_map(|line| line.strip_prefix("OutputBaseFilename=")).unwrap();
    assert_eq!(format!("{named}.exe"), update::INSTALLER);
    assert!(update::arguments(app.path()).contains(&"/UPDATED=1".to_owned()) && script.contains("{param:UPDATED|0}"));
}
