// SPDX-License-Identifier: AGPL-3.0-only
//! Offline repaint benchmarks using a temporary profile.
use exilekit::{config::Settings, stash_jobs::FIRST};
use exilekit_app::{
    price_tags::{ChoiceRow, PriceTagsState},
    stash_state::StashState,
};
use image::{Rgba, RgbaImage};
use std::{hint::black_box, time::Instant};

fn measure(label: &str, count: usize, mut run: impl FnMut()) {
    run();
    let mut times = [0.; 11];
    for time in &mut times {
        let start = Instant::now();
        for _ in 0..count {
            run();
        }
        *time = start.elapsed().as_secs_f64() * 1000. / count as f64;
    }
    times.sort_by(f64::total_cmp);
    println!("{label}: {:.3} ms", times[5]);
}

fn main() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    std::fs::create_dir_all(home.join("data")).unwrap();
    let mut tags = PriceTagsState::default();
    for i in 0..8 {
        let path = home.join(format!("icon{i}.png"));
        RgbaImage::from_fn(96, 96, |x, y| Rgba([x as u8, y as u8, i as u8, 255])).save(&path).unwrap();
        tags.rows.push(ChoiceRow {
            name: format!("Choice {i}"),
            count: Some(1),
            low: Some(2.),
            high: Some(2.),
            top: 240 + i * 78,
            edge: 700,
            icon: Some(path.display().to_string()),
            gathering: false,
        });
    }
    assert_eq!(tags.tags().len(), 8);
    measure("Remnant scroll", 5, || {
        tags.shift = 1 - tags.shift;
        black_box(tags.paint());
    });
    let text: String =
        (0..144).map(|i| format!("===== tab {},{} 1x1 =====\nItem Class: Rings\nRarity: Normal\nRuby Ring\n--------\nItem Level: 80\n", i % 12, i / 12)).collect();
    std::fs::write(home.join("data/stash_open.txt"), text).unwrap();
    let mut stash = StashState::open(Settings::of(home).unwrap());
    assert_eq!(stash.tab, FIRST);
    assert_eq!(stash.items.len(), 144);
    assert!(stash.tab_render.is_some());
    measure("Stash filter change", 2, || {
        stash.search = if stash.search.is_empty() { "amulet".into() } else { String::new() };
        stash.rebuild_tab_picture();
        black_box(&stash.tab_render);
    });
    measure("Unchanged stash", 2, || {
        stash.rebuild_tab_picture();
        black_box(&stash.tab_render);
    });
}
