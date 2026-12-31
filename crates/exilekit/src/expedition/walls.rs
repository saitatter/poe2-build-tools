// SPDX-License-Identifier: AGPL-3.0-only
//! Where the ground is open on the map of an Expedition, read from the thin outline the game draws around walls.
use super::{
    Ground, Target,
    fft2d::{fast_len, irfft2_roll, reduce2_rgb, rfft2},
    vision::HEIGHT,
};
use image::{RgbImage, Rgba, RgbaImage};
use rustfft::num_complex::Complex;
use std::collections::HashSet;

const HALF: usize = 2;
pub const CELL: usize = 4;
const LINE: f32 = 3.0;
const SURE: f32 = 5.5;
const BLUE: f32 = -6.5;
const SHORT: usize = 9;
const AROUND: usize = 25;
const OPPOSITE: f64 = 0.25;
const FADE: f64 = 0.001;
const HAZE: f64 = 0.12;
const HAZY: f64 = 0.025;
const BORDER: usize = 20;
const BRIGHT: f32 = 9.0;
const MEMORY: f32 = 6.0;
const SPECK: usize = 12;
const ROOM: f32 = 1.0;
const NOT_OPEN: [&str; 3] = ["cave", "boss", "explosive"];

/// O(W*H) separable box mean filter with nearest-edge clamping (matches scipy.ndimage.uniform_filter).
fn uniform_filter(src: &[f32], h: usize, w: usize, size: usize) -> Vec<f32> {
    let half = size / 2;
    let mut tmp = vec![0.0f32; h * w];
    for y in 0..h {
        let mut prefix = vec![0.0f64; w + 1];
        for x in 0..w {
            prefix[x + 1] = prefix[x] + src[y * w + x] as f64;
        }
        for x in 0..w {
            let x0 = x as isize - half as isize;
            let x1 = x0 + size as isize;
            let left_pad = (-x0).max(0) as f64 * src[y * w] as f64;
            let right_pad = (x1 - w as isize).max(0) as f64 * src[y * w + w - 1] as f64;
            let c0 = x0.clamp(0, w as isize) as usize;
            let c1 = x1.clamp(0, w as isize) as usize;
            tmp[y * w + x] = ((prefix[c1] - prefix[c0] + left_pad + right_pad) / size as f64) as f32;
        }
    }
    let mut out = vec![0.0f32; h * w];
    for x in 0..w {
        let mut prefix = vec![0.0f64; h + 1];
        for y in 0..h {
            prefix[y + 1] = prefix[y] + tmp[y * w + x] as f64;
        }
        for y in 0..h {
            let y0 = y as isize - half as isize;
            let y1 = y0 + size as isize;
            let top_pad = (-y0).max(0) as f64 * tmp[x] as f64;
            let bot_pad = (y1 - h as isize).max(0) as f64 * tmp[(h - 1) * w + x] as f64;
            let c0 = y0.clamp(0, h as isize) as usize;
            let c1 = y1.clamp(0, h as isize) as usize;
            out[y * w + x] = ((prefix[c1] - prefix[c0] + top_pad + bot_pad) / size as f64) as f32;
        }
    }
    out
}

fn maximum_filter_3(src: &[f32], h: usize, w: usize) -> Vec<f32> {
    let mut out = vec![f32::NEG_INFINITY; h * w];
    for y in 0..h {
        let y0 = y.saturating_sub(1);
        let y1 = (y + 1).min(h - 1);
        for x in 0..w {
            let x0 = x.saturating_sub(1);
            let x1 = (x + 1).min(w - 1);
            let mut m = f32::NEG_INFINITY;
            for ny in y0..=y1 {
                for nx in x0..=x1 {
                    m = m.max(src[ny * w + nx]);
                }
            }
            out[y * w + x] = m;
        }
    }
    out
}

/// Exact 1D squared Euclidean distance transform (Felzenszwalb & Huttenlocher 2012) returning (dist_sq, argmin_index).
fn edt_1d(f: &[f32]) -> (Vec<f32>, Vec<usize>) {
    let n = f.len();
    let mut v = vec![0usize; n];
    let mut z = vec![0.0f32; n + 1];
    let mut k = 0usize;
    v[0] = 0;
    z[0] = f32::NEG_INFINITY;
    z[1] = f32::INFINITY;
    for q in 1..n {
        if !f[q].is_finite() {
            continue;
        }
        loop {
            let r = v[k];
            let s = ((f[q] + (q * q) as f32) - (f[r] + (r * r) as f32)) / (2.0 * (q as f32 - r as f32));
            if s <= z[k] {
                if k == 0 {
                    v[0] = q;
                    z[0] = f32::NEG_INFINITY;
                    z[1] = f32::INFINITY;
                    break;
                }
                k -= 1;
            } else {
                k += 1;
                v[k] = q;
                z[k] = s;
                z[k + 1] = f32::INFINITY;
                break;
            }
        }
    }
    let mut d = vec![0.0f32; n];
    let mut arg = vec![0usize; n];
    let mut idx = 0usize;
    for q in 0..n {
        while z[idx + 1] < q as f32 {
            idx += 1;
        }
        let r = v[idx];
        let diff = q as f32 - r as f32;
        d[q] = diff * diff + f[r];
        arg[q] = r;
    }
    (d, arg)
}

/// 2D exact Euclidean distance transform of `nonzero` (distance to nearest false pixel, with its (y, x) index).
fn edt_2d(nonzero: &[bool], h: usize, w: usize) -> (Vec<f32>, Vec<usize>, Vec<usize>) {
    let inf = 1e12f32;
    let mut col_d = vec![inf; h * w];
    let mut col_y = vec![0usize; h * w];
    let mut col_f = vec![0.0f32; h];
    for x in 0..w {
        let mut any_zero = false;
        for y in 0..h {
            if nonzero[y * w + x] {
                col_f[y] = inf;
            } else {
                col_f[y] = 0.0;
                any_zero = true;
            }
        }
        if !any_zero {
            continue;
        }
        let (d, arg) = edt_1d(&col_f);
        for y in 0..h {
            col_d[y * w + x] = d[y];
            col_y[y * w + x] = arg[y];
        }
    }
    let mut dist = vec![0.0f32; h * w];
    let mut near_y = vec![0usize; h * w];
    let mut near_x = vec![0usize; h * w];
    let mut row_f = vec![0.0f32; w];
    for y in 0..h {
        row_f.copy_from_slice(&col_d[y * w..(y + 1) * w]);
        let (d, argx) = edt_1d(&row_f);
        for x in 0..w {
            dist[y * w + x] = d[x].sqrt();
            let nx = argx[x];
            near_x[y * w + x] = nx;
            near_y[y * w + x] = col_y[y * w + nx];
        }
    }
    (dist, near_y, near_x)
}

/// 8-connected components of boolean mask, returning (labels, lengths_per_label).
fn pieces_8(lines: &[bool], h: usize, w: usize) -> (Vec<u32>, Vec<usize>) {
    let mut labels = vec![0u32; h * w];
    let mut lengths = vec![0usize];
    let mut next_id = 1u32;
    let mut stack = vec![];
    for sy in 0..h {
        for sx in 0..w {
            let start = sy * w + sx;
            if !lines[start] || labels[start] != 0 {
                continue;
            }
            let id = next_id;
            next_id += 1;
            labels[start] = id;
            stack.push((sx, sy));
            let (mut min_x, mut max_x, mut min_y, mut max_y) = (sx, sx, sy, sy);
            while let Some((x, y)) = stack.pop() {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
                for dy in -1isize..=1 {
                    let ny = y as isize + dy;
                    if ny < 0 || ny >= h as isize {
                        continue;
                    }
                    for dx in -1isize..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = x as isize + dx;
                        if nx >= 0 && nx < w as isize {
                            let idx = ny as usize * w + nx as usize;
                            if lines[idx] && labels[idx] == 0 {
                                labels[idx] = id;
                                stack.push((nx as usize, ny as usize));
                            }
                        }
                    }
                }
            }
            lengths.push((max_x - min_x + 1).max(max_y - min_y + 1));
        }
    }
    (labels, lengths)
}

fn crests(blue: &[f32], h: usize, w: usize) -> Vec<f32> {
    let pad_h = fast_len(h + 40);
    let pad_w = fast_len(w + 40);
    let mean = (blue.iter().map(|&v| v as f64).sum::<f64>() / (h * w).max(1) as f64) as f32;
    let centered: Vec<f32> = blue.iter().map(|&v| v - mean).collect();
    let whole = rfft2(&centered, h, w, pad_h, pad_w);
    let mut best = vec![0.0f32; h * w];
    let mut kernel = vec![0.0f32; 29 * 29];
    for step in 0..12 {
        let angle = std::f32::consts::PI * step as f32 / 12.0;
        let (ca, sa) = (angle.cos(), angle.sin());
        let mut sum = 0.0f32;
        for ky in 0..29 {
            let y = ky as f32 - 14.0;
            for kx in 0..29 {
                let x = kx as f32 - 14.0;
                let along = x * ca + y * sa;
                let across = y * ca - x * sa;
                let v = (-along * along / 32.0).exp() * (1.0 - across * across) * (-across * across / 2.0).exp();
                kernel[ky * 29 + kx] = v;
                sum += v;
            }
        }
        let kmean = sum / (29.0 * 29.0);
        let mut abs_sum = 0.0f32;
        for v in &mut kernel {
            *v -= kmean;
            abs_sum += v.abs();
        }
        let norm = abs_sum / 2.0;
        for v in &mut kernel {
            *v /= norm;
        }
        let kspec = rfft2(&kernel, 29, 29, pad_h, pad_w);
        let prod: Vec<Complex<f32>> = whole.iter().zip(&kspec).map(|(&a, &b)| a * b.conj()).collect();
        let fit = irfft2_roll(&prod, pad_h, pad_w, 14, 14, h, w);
        for (b, f) in best.iter_mut().zip(fit) {
            if f > *b {
                *b = f;
            }
        }
    }
    best
}

pub struct Evidence {
    pub half_height: usize,
    pub half_width: usize,
    pub clear: Vec<f32>,
    pub blue: Vec<f32>,
    pub light: Vec<f32>,
    pub seen: Vec<f32>,
}

pub fn evidence(image: &RgbImage, corner: (i32, i32)) -> Evidence {
    let (cx, cy) = corner;
    let size_w = (image.width() as usize / CELL) * CELL;
    let size_h = ((HEIGHT as f64 * 0.83) as usize / CELL) * CELL;
    let mut cropped = RgbImage::new(size_w as u32, size_h as u32);
    let (iw, ih) = (image.width() as i32, image.height() as i32);
    for y in 0..size_h as i32 {
        let sy = cy + y;
        if sy < 0 || sy >= ih {
            continue;
        }
        for x in 0..size_w as i32 {
            let sx = cx + x;
            if sx >= 0 && sx < iw {
                cropped.put_pixel(x as u32, y as u32, *image.get_pixel(sx as u32, sy as u32));
            }
        }
    }
    let (hh, hw, small) = reduce2_rgb(&cropped);
    let blue: Vec<f32> = small.iter().map(|p| p[2] - (p[0] + p[1]) * 0.5).collect();
    let crest: Vec<f32> = crests(&blue, hh, hw).into_iter().map(|v| v.max(0.0)).collect();
    let smooth = uniform_filter(&crest, hh, hw, 51);
    let clear: Vec<f32> = crest.iter().zip(&smooth).map(|(&c, &s)| (c / (2.0 + s) * 3.0).min(BRIGHT)).collect();
    let blue_max = maximum_filter_3(&blue, hh, hw);
    let light: Vec<f32> = small.iter().map(|p| (p[0].min(p[1]).min(p[2]) + 6.0).ln()).collect();

    let mut seen = vec![0.0f32; hh * hw];
    let edge = if corner == (0, 0) { 0 } else { BORDER };
    let y0 = ((-cy).max(0) as usize / HALF + edge).min(hh);
    let y1 = (((size_h as i32 - cy.max(0)).max(0) as usize) / HALF).saturating_sub(edge).min(hh);
    let x0 = ((-cx).max(0) as usize / HALF + edge).min(hw);
    let x1 = (((size_w as i32 - cx.max(0)).max(0) as usize) / HALF).saturating_sub(edge).min(hw);
    for y in y0..y1 {
        for x in x0..x1 {
            seen[y * hw + x] = 1.0;
        }
    }
    Evidence { half_height: hh, half_width: hw, clear, blue: blue_max, light, seen }
}

pub struct Sight {
    half_height: usize,
    half_width: usize,
    clear: Vec<f32>,
    blue: Vec<f32>,
    light: Vec<f32>,
    times: Vec<f32>,
}

impl Sight {
    pub fn new(first: Evidence) -> Self {
        Sight { half_height: first.half_height, half_width: first.half_width, clear: first.clear, blue: first.blue, light: first.light, times: first.seen }
    }

    pub fn add(&mut self, more: &Evidence) {
        let n = self.times.len().min(more.seen.len());
        for i in 0..n {
            let s = more.seen[i];
            self.times[i] = (self.times[i] + s).min(MEMORY);
            let w = s / self.times[i].max(1.0);
            self.clear[i] += (more.clear[i] - self.clear[i]) * w;
            self.blue[i] += (more.blue[i] - self.blue[i]) * w;
            self.light[i] += (more.light[i] - self.light[i]) * w;
        }
    }

    pub fn outlines(&self) -> Outline {
        trace(&self.clear, &self.blue, &self.light, self.half_height, self.half_width)
    }
}

#[derive(Debug, Clone)]
pub struct Outline {
    pub half_height: usize,
    pub half_width: usize,
    pub lines: Vec<bool>,
    pub cell_height: usize,
    pub cell_width: usize,
    pub hazy: Vec<f32>,
}

fn haze(light: &[f32], lines: &[bool], h: usize, w: usize) -> Vec<f32> {
    let not_lines: Vec<bool> = lines.iter().map(|&v| !v).collect();
    let (far, near_y, near_x) = edt_2d(&not_lines, h, w);
    let smooth_light = uniform_filter(light, h, w, 3);
    let mut beside = vec![0.0f32; h * w];
    let mut more = vec![0.0f32; h * w];
    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            let f = far[idx];
            if (3.0..=11.0).contains(&f) {
                beside[idx] = 1.0;
                let oy = (2 * near_y[idx] as isize - y as isize).clamp(0, h as isize - 1) as usize;
                let ox = (2 * near_x[idx] as isize - x as isize).clamp(0, w as isize - 1) as usize;
                more[idx] = smooth_light[idx] - smooth_light[oy * w + ox];
            }
        }
    }
    let more_s = uniform_filter(&more, h, w, 15);
    let beside_s = uniform_filter(&beside, h, w, 15);
    let (ch, cw) = (h / 2, w / 2);
    let mut out = vec![0.0f32; ch * cw];
    for cy in 0..ch {
        for cx in 0..cw {
            let mut sum = 0.0f32;
            for dy in 0..2 {
                for dx in 0..2 {
                    let idx = (cy * 2 + dy) * w + (cx * 2 + dx);
                    sum += (more_s[idx] / beside_s[idx].max(0.05)) * beside[idx];
                }
            }
            out[cy * cw + cx] = sum * 0.25;
        }
    }
    out
}

// A weak pixel cannot be a line, so skip its neighborhood and avoid a full-size maximum buffer.
fn line_candidates(clear: &[f32], h: usize, w: usize) -> Vec<bool> {
    (0..h * w)
        .map(|i| {
            let value = clear[i];
            if value <= LINE {
                return false;
            }
            let (y, x) = (i / w, i % w);
            let mut peak = value;
            for row in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for &v in &clear[row * w + x.saturating_sub(1)..=row * w + (x + 1).min(w - 1)] {
                    peak = peak.max(v);
                }
            }
            value >= peak * 0.75
        })
        .collect()
}

#[test]
fn candidates_match_full_peak_filter() {
    for (h, w) in [(1, 1), (1, 17), (12, 1), (19, 23), (128, 96)] {
        let values: Vec<_> = (0..h * w).map(|i| [0., LINE, 3.01, 6., 8., 12., -1.][(i * 31 + i / 5) % 7]).collect();
        let peaks = maximum_filter_3(&values, h, w);
        let expected: Vec<_> = values.iter().zip(peaks).map(|(&v, m)| v > LINE && v >= 0.75 * m).collect();
        assert_eq!(line_candidates(&values, h, w), expected);
    }
}

pub fn trace(clear: &[f32], blue: &[f32], light: &[f32], h: usize, w: usize) -> Outline {
    let mut lines = line_candidates(clear, h, w);
    let (named, lengths) = pieces_8(&lines, h, w);
    let mut max_clear = vec![f32::NEG_INFINITY; lengths.len()];
    for i in 0..h * w {
        let id = named[i] as usize;
        if id > 0 {
            max_clear[id] = max_clear[id].max(clear[i]);
        }
    }
    for i in 0..h * w {
        let id = named[i] as usize;
        if id == 0 || !(max_clear[id] > SURE && lengths[id] >= 2 * SHORT && blue[i] > BLUE - 3.0) {
            lines[i] = false;
        }
    }
    let (named, lengths) = pieces_8(&lines, h, w);
    let mut blue_buckets: Vec<Vec<f32>> = vec![vec![]; lengths.len()];
    for i in 0..h * w {
        let id = named[i] as usize;
        if id > 0 {
            blue_buckets[id].push(blue[i]);
        }
    }
    let keep: Vec<bool> = (0..lengths.len())
        .map(|id| {
            if id == 0 || lengths[id] < SHORT || blue_buckets[id].is_empty() {
                return false;
            }
            blue_buckets[id].sort_by(f32::total_cmp);
            let m = blue_buckets[id].len() / 2;
            let med = if blue_buckets[id].len() % 2 == 1 { blue_buckets[id][m] } else { (blue_buckets[id][m - 1] + blue_buckets[id][m]) * 0.5 };
            med > BLUE
        })
        .collect();
    for i in 0..h * w {
        if !keep[named[i] as usize] {
            lines[i] = false;
        }
    }
    let hazy = haze(light, &lines, h, w);
    Outline { half_height: h, half_width: w, lines, cell_height: h / 2, cell_width: w / 2, hazy }
}

pub fn outlines(image: &RgbImage) -> Outline {
    let ev = evidence(image, (0, 0));
    trace(&ev.clear, &ev.blue, &ev.light, ev.half_height, ev.half_width)
}

pub fn ground(outline: &Outline, icons: &[Target]) -> Option<Ground> {
    let (ch, cw) = (outline.cell_height, outline.cell_width);
    let inside_icons: Vec<(&str, i32, i32)> = icons
        .iter()
        .map(|t| (t.kind.as_str(), t.x as i32, t.y as i32))
        .filter(|&(_, x, y)| x >= 0 && x < (cw * CELL) as i32 && y >= 0 && y < (ch * CELL) as i32)
        .collect();
    if inside_icons.iter().all(|(kind, _, _)| NOT_OPEN.contains(kind)) {
        return None;
    }
    let mut lines = outline.lines.clone();
    let (hh, hw) = (outline.half_height, outline.half_width);
    let (named, lengths) = pieces_8(&lines, hh, hw);
    let mut drop_ids = HashSet::new();
    for &(_, ix, iy) in &inside_icons {
        let (hx, hy) = (ix as usize / HALF, iy as usize / HALF);
        for y in hy.saturating_sub(9)..(hy + 10).min(hh) {
            for x in hx.saturating_sub(9)..(hx + 10).min(hw) {
                let id = named[y * hw + x] as usize;
                if id > 0 && lengths[id] <= 20 {
                    drop_ids.insert(id as u32);
                }
            }
        }
    }
    if !drop_ids.is_empty() {
        for i in 0..hh * hw {
            if drop_ids.contains(&named[i]) {
                lines[i] = false;
            }
        }
    }
    let left = inside_icons.iter().map(|i| i.1 as usize / CELL).min().unwrap().saturating_sub(AROUND);
    let top = inside_icons.iter().map(|i| i.2 as usize / CELL).min().unwrap().saturating_sub(AROUND);
    let right = (inside_icons.iter().map(|i| i.1 as usize / CELL).max().unwrap() + AROUND).min(cw);
    let bottom = (inside_icons.iter().map(|i| i.2 as usize / CELL).max().unwrap() + AROUND).min(ch);
    let (rows, cols) = (bottom.saturating_sub(top), right.saturating_sub(left));
    if rows == 0 || cols == 0 {
        return None;
    }
    let (sub_h, sub_w) = (rows * 2, cols * 2);
    let mut sub_lines = vec![false; sub_h * sub_w];
    for y in 0..sub_h {
        for x in 0..sub_w {
            sub_lines[y * sub_w + x] = lines[(top * 2 + y) * hw + (left * 2 + x)];
        }
    }
    let mut sub_hazy = vec![0.0f32; rows * cols];
    for y in 0..rows {
        for x in 0..cols {
            sub_hazy[y * cols + x] = outline.hazy[(top + y) * cw + (left + x)];
        }
    }
    let n = rows * cols;
    let mut free = vec![true; n];
    for r in 0..rows {
        for c in 0..cols {
            let blocked = sub_lines[(r * 2) * sub_w + c * 2]
                || sub_lines[(r * 2) * sub_w + c * 2 + 1]
                || sub_lines[(r * 2 + 1) * sub_w + c * 2]
                || sub_lines[(r * 2 + 1) * sub_w + c * 2 + 1];
            free[r * cols + c] = !blocked;
        }
    }
    let mut adj: Vec<Vec<(usize, f64)>> = vec![vec![]; n];
    let mut add_tie = |a: usize, b: usize, w: f64| {
        if a != b && free[a] && free[b] {
            adj[a].push((b, w));
            adj[b].push((a, w));
        }
    };
    for r in 0..rows {
        for c in 0..cols {
            let a = r * cols + c;
            if r + 1 < rows {
                add_tie(a, (r + 1) * cols + c, 1.0);
            }
            if c + 1 < cols {
                add_tie(a, r * cols + c + 1, 1.0);
            }
        }
    }
    let not_sub: Vec<bool> = sub_lines.iter().map(|&v| !v).collect();
    let (far, near_y, near_x) = edt_2d(&not_sub, sub_h, sub_w);
    for y in 0..sub_h {
        for x in 0..sub_w {
            let f = far[y * sub_w + x];
            if !(2.5..=5.5).contains(&f) {
                continue;
            }
            let oy = 2 * near_y[y * sub_w + x] as isize - y as isize;
            let ox = 2 * near_x[y * sub_w + x] as isize - x as isize;
            if oy < 0 || ox < 0 || oy >= sub_h as isize || ox >= sub_w as isize {
                continue;
            }
            let (oy, ox) = (oy as usize, ox as usize);
            if (far[oy * sub_w + ox] - f).abs() < 1.2 {
                add_tie((y / 2) * cols + (x / 2), (oy / 2) * cols + (ox / 2), -OPPOSITE);
            }
        }
    }
    let mut seeds = vec![false; n];
    for &(kind, ix, iy) in &inside_icons {
        if NOT_OPEN.contains(&kind) {
            continue;
        }
        let cx = ix as usize / CELL - left;
        let cy = iy as usize / CELL - top;
        for dy in -1isize..=1 {
            let ny = cy as isize + dy;
            if ny < 0 || ny >= rows as isize {
                continue;
            }
            for dx in -1isize..=1 {
                let nx = cx as isize + dx;
                if nx >= 0 && nx < cols as isize {
                    let idx = ny as usize * cols + nx as usize;
                    if free[idx] {
                        seeds[idx] = true;
                    }
                }
            }
        }
    }
    let mut pull: Vec<f64> = seeds.iter().map(|&s| if s { 1.0 } else { 0.0 }).collect();
    let mut hold: Vec<f64> = seeds.iter().map(|&s| if s { 1.0 + FADE } else { FADE }).collect();

    // 8-iteration binary dilation of seeds masked by free
    let mut beside = seeds.clone();
    for _ in 0..8 {
        let prev = beside.clone();
        for r in 0..rows {
            for c in 0..cols {
                let idx = r * cols + c;
                if !free[idx] || prev[idx] {
                    continue;
                }
                if (r > 0 && prev[(r - 1) * cols + c])
                    || (r + 1 < rows && prev[(r + 1) * cols + c])
                    || (c > 0 && prev[r * cols + c - 1])
                    || (c + 1 < cols && prev[r * cols + c + 1])
                {
                    beside[idx] = true;
                }
            }
        }
    }
    let mut hazy_vals: Vec<f64> = (0..n).filter(|&i| beside[i] && sub_hazy[i] != 0.0).map(|i| sub_hazy[i] as f64).collect();
    let lit = if hazy_vals.len() >= 50 {
        hazy_vals.sort_by(f64::total_cmp);
        let m = hazy_vals.len() / 2;
        -(if hazy_vals.len() % 2 == 1 { hazy_vals[m] } else { (hazy_vals[m - 1] + hazy_vals[m]) * 0.5 })
    } else {
        0.0
    };
    if lit >= HAZE {
        for i in 0..n {
            if free[i] {
                let sign = (-sub_hazy[i] as f64 / lit).clamp(-1.0, 1.0) * HAZY;
                pull[i] += sign;
                hold[i] += sign.abs();
            }
        }
    }
    let whole: Vec<f64> = (0..n).map(|i| adj[i].iter().map(|(_, w)| w.abs()).sum::<f64>() + hold[i]).collect();

    // Jacobi-preconditioned Conjugate Gradient solving (diag(whole) - adj) x = pull
    let mut x = vec![0.0f64; n];
    let mut r = pull.clone();
    let mut z: Vec<f64> = (0..n).map(|i| r[i] / whole[i]).collect();
    let mut p = z.clone();
    let mut rz: f64 = r.iter().zip(&z).map(|(a, b)| a * b).sum();
    let b_norm: f64 = pull.iter().map(|v| v * v).sum::<f64>().sqrt();
    let tol = 1e-4 * b_norm.max(1e-12);
    let mut ap = vec![0.0f64; n];
    for _ in 0..1500 {
        let r_norm = r.iter().map(|v| v * v).sum::<f64>().sqrt();
        if r_norm <= tol {
            break;
        }
        for i in 0..n {
            let mut sum = whole[i] * p[i];
            for &(j, w) in &adj[i] {
                sum -= w * p[j];
            }
            ap[i] = sum;
        }
        let pap: f64 = p.iter().zip(&ap).map(|(a, b)| a * b).sum();
        if pap.abs() < 1e-30 {
            break;
        }
        let alpha = rz / pap;
        for i in 0..n {
            x[i] += alpha * p[i];
            r[i] -= alpha * ap[i];
        }
        let mut new_rz = 0.0;
        for i in 0..n {
            z[i] = r[i] / whole[i];
            new_rz += r[i] * z[i];
        }
        let beta = new_rz / rz.max(1e-30);
        for i in 0..n {
            p[i] = z[i] + beta * p[i];
        }
        rz = new_rz;
    }

    let (clear_dist, _, _) = edt_2d(&free, rows, cols);
    let found_mask: Vec<bool> = (0..n).map(|i| x[i] > 0.0 && clear_dist[i] > ROOM).collect();
    // 4-connected component size filtering >= SPECK
    let mut comp = vec![0u32; n];
    let mut counts = vec![0usize];
    let mut cid = 1u32;
    let mut stack = vec![];
    for sy in 0..rows {
        for sx in 0..cols {
            let idx = sy * cols + sx;
            if !found_mask[idx] || comp[idx] != 0 {
                continue;
            }
            let id = cid;
            cid += 1;
            comp[idx] = id;
            stack.push((sx, sy));
            let mut cnt = 0usize;
            while let Some((cx, cy)) = stack.pop() {
                cnt += 1;
                for (nx, ny) in [(cx + 1, cy), (cx.wrapping_sub(1), cy), (cx, cy + 1), (cx, cy.wrapping_sub(1))] {
                    if nx < cols && ny < rows {
                        let ni = ny * cols + nx;
                        if found_mask[ni] && comp[ni] == 0 {
                            comp[ni] = id;
                            stack.push((nx, ny));
                        }
                    }
                }
            }
            counts.push(cnt);
        }
    }
    let mut out = vec![false; ch * cw];
    for r in 0..rows {
        for c in 0..cols {
            let idx = r * cols + c;
            if found_mask[idx] && counts[comp[idx] as usize] >= SPECK {
                out[(top + r) * cw + (left + c)] = true;
            }
        }
    }
    Some(Ground::from_fn(cw, ch, |x, y| out[y * cw + x]))
}

pub fn shade(ground: &Ground, icons: &[Target], reach: usize) -> (RgbaImage, (usize, usize)) {
    let rc = reach / CELL;
    let min_x = icons.iter().map(|i| (i.x as usize) / CELL).min().unwrap_or(0).saturating_sub(rc);
    let min_y = icons.iter().map(|i| (i.y as usize) / CELL).min().unwrap_or(0).saturating_sub(rc);
    let max_x = icons.iter().map(|i| (i.x as usize) / CELL).max().unwrap_or(0) + rc;
    let max_y = icons.iter().map(|i| (i.y as usize) / CELL).max().unwrap_or(0) + rc;
    let w = max_x.saturating_sub(min_x).max(1);
    let h = max_y.saturating_sub(min_y).max(1);
    let mut img = RgbaImage::from_pixel(w as u32, h as u32, Rgba([0, 0, 0, 0]));
    for y in 0..h {
        for x in 0..w {
            let px = ((min_x + x) * CELL) as f64;
            let py = ((min_y + y) * CELL) as f64;
            if !ground.is_open((px, py)) {
                img.put_pixel(x as u32, y as u32, Rgba([255, 40, 40, 255]));
            }
        }
    }
    (img, (min_x * CELL, min_y * CELL))
}
