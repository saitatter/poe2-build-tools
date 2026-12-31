// SPDX-License-Identifier: AGPL-3.0-only
//! Offline microbenchmarks. Run with cargo run -p exilekit-app --example features.
use exilekit::{expedition::walls, waystone::Known};
use exilekit_app::waystones::WaystonesState;
use std::{hint::black_box, time::Instant};

fn measure<T>(name: &str, count: usize, mut run: impl FnMut() -> T) {
    drop(black_box(run()));
    let mut samples = [0.0; 11];
    for sample in &mut samples {
        let start = Instant::now();
        for _ in 0..count {
            drop(black_box(run()));
        }
        *sample = start.elapsed().as_secs_f64() * 1e6 / count as f64;
    }
    samples.sort_by(f64::total_cmp);
    println!("{name}: {:.3} us (median of 11 x {count})", samples[5]);
}

fn main() {
    measure("Waystone catalog", 5, Known::read);
    let dir = tempfile::tempdir().unwrap();
    let mut state = WaystonesState::load(dir.path().join("waystone"));
    state.filter_text = "damage".into();
    measure("Filter damage", 2000, || state.filtered_mods());
    let (h, w) = (720, 1280);
    let clear: Vec<f32> = (0..h * w).map(|i| if i % 53 == 0 || i / w % 71 == 0 { 8. } else { 1. }).collect();
    let blue = vec![0.; h * w];
    let light = vec![12.; h * w];
    measure("Expedition trace", 2, || walls::trace(&clear, &blue, &light, h, w));
}
