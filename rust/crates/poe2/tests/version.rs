// SPDX-License-Identifier: AGPL-3.0-only
//! The part of tests/test_program.py about new versions.
use poe2::{
    store,
    version::{self, Release},
};
use std::cell::RefCell;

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
                Ok(Release { version: name, page })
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
    let found = Some(Release { version: "99.10.0".into(), page: page.into() });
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
