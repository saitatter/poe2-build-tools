// SPDX-License-Identifier: AGPL-3.0-only
//! In a program of its own, because it looks at the memory of the whole program. Needs Path of Building and says nothing without it.
#![cfg(windows)]
use exilekit::{
    config,
    pob_engine::{Engine, installed},
};

#[repr(C)]
#[derive(Default)]
struct Counters {
    size: u32,
    faults: u32,
    others: [usize; 8],
    private: usize,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn K32GetProcessMemoryInfo(process: isize, counters: *mut Counters, size: u32) -> i32;
    fn GetCurrentProcess() -> isize;
}

fn megabytes() -> usize {
    let mut counters = Counters::default();
    // SAFETY: the structure has the layout and the size that Windows is told.
    let done = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size_of::<Counters>() as u32) };
    assert_ne!(done, 0);
    counters.private / 1_048_576
}

#[test]
fn path_of_building_gives_its_memory_back() {
    let pob = config::pob_install("");
    if !installed(&pob) {
        return;
    }
    let lua = std::path::absolute(concat!(env!("CARGO_MANIFEST_DIR"), "/../../lua")).unwrap();
    let cache = tempfile::tempdir().unwrap();
    let before = megabytes();
    let engine = Engine::open(&pob, &lua, cache.path()).unwrap();
    let open = megabytes();
    drop(engine);
    let after = megabytes();
    assert!(open > before + 100, "{before} MB before, {open} MB open");
    assert!(after < before + 50, "{before} MB before, {after} MB after");
}
