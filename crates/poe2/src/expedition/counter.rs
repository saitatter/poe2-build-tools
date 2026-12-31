// SPDX-License-Identifier: AGPL-3.0-only
//! How many explosives are left, from the number the game shows beside the flask of mana while you place them.
use image::{GrayImage, Luma, RgbImage, imageops};
use std::sync::LazyLock;

pub const AREA: (i32, u32, u32, u32) = (870, 1232, 98, 36);
const NUMBER: (u32, u32) = (0, 50);
const BUTTON: (u32, u32) = (62, 98);
const INK: u8 = 90;
const SURE: f64 = 0.65;
const CLEAR: f64 = 0.15;

const DIGITS: [(f64, &str); 10] = [
    (
        0.69,
        "0006cfffb400008eb79efd4006ea1006efc23de400009ff67fb100004efabf9000001cfdef80000009ffff80000008ffff80000008ffffa0000008fddfc100000afbafe400002df66ff900006fc21bfe6003de5003cfea9dd600003aefea4000",
    ),
    (
        0.49,
        "00000137beb200258ceffff56bdffecefff56ca74217fff501000004fff500000004fff500000004fff500000004fff500000004fff500000004fff500000004fff500000004fff500000004fff500000004fff500000004fff600000004fff8",
    ),
    (
        0.63,
        "04adffec71008efd99dffb10efd2003dff8069600008ffc100000006ffc100000006ff900000000afe400000004ef900000001afc200000008fd300000006ed400000006ed400000005ec300000016ea20000001affdccccccccffffffffffe8",
    ),
    (
        0.55,
        "039deffeb5104cfc757dff916ee30003eff603300000cff600000003efb20000003ce920000028de7100000038ceec6100000016eff7000000008ffd000000005fff000000005ffd00000001bfe600000029fe70111359dea3008bcdca730000",
    ),
    (
        0.68,
        "0000003df500000002cff50000001adff50000007b7ff5000004d45ff500002c905ff500008c205ff50004e7005ff5001bc1005ff5006e82116ff622dfeeeeeffeed999999bffb850000005ff5000000005ff5000000005ff5000000005ff700",
    ),
    (
        0.53,
        "07aaaaaaaaba0cfeeeeeedc70cd2111111100cc0000000000cc1000000000ce9875310000789bdfec8100000027dffb200000004dffa000000009ffe000000007fff000000008ffc00000003dfe50000004cfe60011359eea4006bcddb730000",
    ),
    (
        0.60,
        "00017cefed81002bfd9667b602cfc300001109fe400000004ef9000000008ff601222000cfe67bdeda40eff85459ffd5ffe200019ffbffe200004efeefe300002effcff500002efe8ff900003efa2cfd30007fd305dfc647ed50004bfffea300",
    ),
    (
        0.64,
        "effffffffffc4aceeedcdff700122212afb100000003ef500000000afb100000003ef500000000afb100000003ee5000000009fa000000003ee4000000009fa000000003ee4000000009fa000000003ee300000001af9000000004ca20000000",
    ),
    (
        0.59,
        "004adefeb50007ed8559ee604ee400006fc18fe300002ec17ff910004e802bffb403b91003bffebc7100002bfffe8100018c8bfffb302ac3016dffd49e500003cffcee2000005efffe3000003efdcf9100019fe64cfb657bfd60039defec8300",
    ),
    (
        0.60,
        "003aefffb40005de746cfd503df70003dfd39fe300008ff8dfe200005ffcffe200003efeffe400002effcffa10002eff5dffb6579ffe04addca66efb000111007ff800000001afe400000005ef904100004cfb209b8669efb20028cefec71000",
    ),
];

static LOOKS: LazyLock<Vec<(f64, Vec<f64>)>> =
    LazyLock::new(|| DIGITS.iter().map(|&(shape, hex)| (shape, hex.bytes().map(|b| (b as char).to_digit(16).unwrap_or(0) as f64).collect())).collect());

fn corrcoef(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len() as f64;
    let ma = a.iter().sum::<f64>() / n;
    let mb = b.iter().sum::<f64>() / n;
    let (mut num, mut da, mut db) = (0.0, 0.0, 0.0);
    for (&x, &y) in a.iter().zip(b) {
        let (dx, dy) = (x - ma, y - mb);
        num += dx * dy;
        da += dx * dx;
        db += dy * dy;
    }
    if da <= 0.0 || db <= 0.0 { 0.0 } else { num / (da * db).sqrt() }
}

fn recognize_digit(patch: &GrayImage) -> Option<u32> {
    let (w, h) = (patch.width(), patch.height());
    if w == 0 || h == 0 {
        return None;
    }
    let shape = w as f64 / h as f64;
    let resized = imageops::resize(patch, 12, 16, imageops::FilterType::Triangle);
    let small: Vec<f64> = resized.as_raw().iter().map(|&v| v as f64).collect();
    let mean = small.iter().sum::<f64>() / small.len() as f64;
    if small.iter().all(|&v| (v - mean).abs() < 1e-9) {
        return None;
    }
    let fits: Vec<f64> = LOOKS.iter().map(|(wide, look)| corrcoef(&small, look) - 0.3 * (shape / wide).ln().abs()).collect();
    let (mut best_i, mut best, mut second) = (0usize, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for (i, &f) in fits.iter().enumerate() {
        if f > best {
            second = best;
            best = f;
            best_i = i;
        } else if f > second {
            second = f;
        }
    }
    (best >= SURE && best - second >= CLEAR).then_some(best_i as u32)
}

pub fn place(width: u32) -> (i32, u32, u32, u32) {
    (width as i32 - AREA.0, AREA.1, AREA.2, AREA.3)
}

/// (explosives left, whether one is placed) from the picture of place(), None when the counter is not there.
pub fn read(area: &RgbImage) -> Option<(u32, bool)> {
    let h = area.height();
    let num_w = NUMBER.1.min(area.width());
    let mut gray = GrayImage::new(num_w, h);
    let mut vals = Vec::with_capacity((num_w * h) as usize);
    for y in 0..h {
        for x in NUMBER.0..num_w {
            let [r, g, b] = area.get_pixel(x, y).0;
            let l = (0.299 * r as f64 + 0.587 * g as f64 + 0.114 * b as f64).round().clamp(0.0, 255.0) as u8;
            gray.put_pixel(x - NUMBER.0, y, Luma([l]));
            vals.push(l);
        }
    }
    vals.sort_unstable();
    let med = vals[vals.len() / 2];
    if med > 20 {
        return None;
    }

    // 4-connected components of pixels > INK
    let (gw, gh) = (gray.width() as usize, gray.height() as usize);
    let mut visited = vec![false; gw * gh];
    let mut boxes = vec![];
    for sy in 0..gh {
        for sx in 0..gw {
            if visited[sy * gw + sx] || gray.get_pixel(sx as u32, sy as u32).0[0] <= INK {
                continue;
            }
            let mut stack = vec![(sx, sy)];
            visited[sy * gw + sx] = true;
            let (mut x0, mut y0, mut x1, mut y1) = (sx, sy, sx, sy);
            while let Some((x, y)) = stack.pop() {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
                for (nx, ny) in [(x + 1, y), (x.wrapping_sub(1), y), (x, y + 1), (x, y.wrapping_sub(1))] {
                    if nx < gw && ny < gh && !visited[ny * gw + nx] && gray.get_pixel(nx as u32, ny as u32).0[0] > INK {
                        visited[ny * gw + nx] = true;
                        stack.push((nx, ny));
                    }
                }
            }
            if y1 - y0 + 1 >= 8 {
                boxes.push((x0 as u32, y0 as u32, (x1 - x0 + 1) as u32, (y1 - y0 + 1) as u32));
            }
        }
    }
    boxes.sort_by_key(|b| b.0);
    if !(1..=2).contains(&boxes.len()) {
        return None;
    }
    let mut total = 0u32;
    for (x, y, bw, bh) in boxes {
        let patch = imageops::crop_imm(&gray, x, y, bw, bh).to_image();
        let d = recognize_digit(&patch)?;
        total = total * 10 + d;
    }
    let (mut sum, mut count) = (0.0, 0usize);
    for y in 4..32.min(area.height()) {
        for x in BUTTON.0..BUTTON.1.min(area.width()) {
            let [r, _, b] = area.get_pixel(x, y).0;
            sum += b as f64 - r as f64;
            count += 1;
        }
    }
    let has_placed = count > 0 && (sum / count as f64) > 20.0;
    Some((total, has_placed))
}

pub fn on_screen(image: &RgbImage) -> Option<(u32, bool)> {
    let (x, y, w, h) = place(image.width());
    if x < 0 || (x as u32 + w) > image.width() || (y + h) > image.height() {
        return None;
    }
    let area = imageops::crop_imm(image, x as u32, y, w, h).to_image();
    read(&area)
}
