// SPDX-License-Identifier: AGPL-3.0-only
//! Where the map of an Expedition is now: it moves with the character, so a plan made on one picture of it has to follow.
use super::{
    fft2d::{fast_len, fft2_of, irfft2_pair, reduce2_rgb, rfft2},
    vision::{LEARNED, LOWER, Picture, THRESHOLD, find_icons, in_portraits, learn},
};
use image::{RgbImage, RgbaImage, imageops};
use rustfft::num_complex::Complex;
use std::collections::{HashMap, HashSet};

const FEW: usize = 6;
const MOST: usize = 12;
const LEAST: usize = 4;
pub const NEAR: i32 = 20;
const SURE: f64 = 0.68;
const ALONE: f64 = 0.6;
const SHOWN: f64 = 0.83;
const HALF: i32 = (LEARNED / 2) as i32;

pub struct Look {
    side: usize,
    weight: Vec<f32>,
    grey: Vec<f32>,
    total: f32,
    norm: f32,
}

impl Look {
    pub fn new(picture: &RgbaImage) -> Self {
        let side = ((picture.width() as f64 / 2.0).round() as u32).max(1);
        let small = imageops::resize(picture, side, side, imageops::FilterType::Triangle);
        let s = side as usize;
        let mut weight = vec![0.0f32; s * s];
        let mut raw_grey = vec![0.0f32; s * s];
        let (mut total, mut gsum) = (0.0f32, 0.0f32);
        for y in 0..s {
            for x in 0..s {
                let p = small.get_pixel(x as u32, y as u32).0;
                let a = p[3] as f32 / 255.0;
                let w = if a > 0.5 { a } else { 0.0 };
                let g = (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) / 255.0;
                let idx = y * s + x;
                weight[idx] = w;
                raw_grey[idx] = g;
                total += w;
                gsum += g * w;
            }
        }
        let mean = if total > 0.0 { gsum / total } else { 0.0 };
        let mut grey = vec![0.0f32; s * s];
        let mut norm_sq = 0.0f32;
        for i in 0..s * s {
            let v = (raw_grey[i] - mean) * weight[i];
            grey[i] = v;
            norm_sq += v * v / weight[i].max(1e-6);
        }
        Look { side: s, weight, grey, total, norm: norm_sq.sqrt() }
    }
}

pub struct Coarse {
    pub height: usize,
    pub width: usize,
    pad_h: usize,
    pad_w: usize,
    plain: Vec<Complex<f32>>,
    squares: Vec<Complex<f32>>,
}

impl Coarse {
    pub fn new(frame: &RgbImage) -> Self {
        let crop_h = ((frame.height() as f64 * SHOWN) as u32).max(1).min(frame.height());
        let cropped = imageops::crop_imm(frame, 0, 0, frame.width(), crop_h).to_image();
        let (h, w, small) = reduce2_rgb(&cropped);
        let mut grey: Vec<f32> = small.iter().map(|p| (0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2]) / 255.0).collect();
        let mean = (grey.iter().map(|&v| v as f64).sum::<f64>() / (h * w).max(1) as f64) as f32;
        let mut sq = vec![0.0f32; h * w];
        for (g, s) in grey.iter_mut().zip(&mut sq) {
            *g -= mean;
            *s = *g * *g;
        }
        let pad_h = fast_len(h + 32);
        let pad_w = fast_len(w + 32);
        let plain = rfft2(&grey, h, w, pad_h, pad_w);
        let squares = rfft2(&sq, h, w, pad_h, pad_w);
        Coarse { height: h, width: w, pad_h, pad_w, plain, squares }
    }

    /// How well each look fits at every point. Two looks share one transform, and all with the same outline share the brightness around a point.
    pub fn fits(&self, looks: &[Look]) -> Vec<Vec<f32>> {
        let mut out = Vec::with_capacity(looks.len());
        let mut spread: Option<(&Look, Vec<f32>)> = None;
        let mut rest = looks;
        while let Some(first) = rest.first() {
            let second = rest.get(1).filter(|other| other.side == first.side && other.weight == first.weight);
            rest = &rest[1 + usize::from(second.is_some())..];
            if spread.as_ref().is_none_or(|(of, _)| of.side != first.side || of.weight != first.weight) {
                spread = Some((first, self.spread(first)));
            }
            let Some((_, spread)) = &spread else { continue };
            let (a, b) = self.pair(&first.grey, second.map(|look| &look.grey[..]), first.side);
            for (look, cross) in std::iter::once((first, a)).chain(second.map(|look| (look, b))) {
                out.push(if look.total <= 0.0 || look.norm <= 0.0 {
                    vec![0.0; self.height * self.width]
                } else {
                    cross.into_iter().zip(spread).map(|(c, s)| c / (s * look.norm)).collect()
                });
            }
        }
        out
    }

    /// The correlation of the picture with one or two small ones.
    fn pair(&self, one: &[f32], two: Option<&[f32]>, side: usize) -> (Vec<f32>, Vec<f32>) {
        let mut spec = fft2_of(side, side, self.pad_h, self.pad_w, |at| Complex::new(one[at], two.map_or(0.0, |two| -two[at])));
        spec.iter_mut().zip(&self.plain).for_each(|(k, &p)| *k = p * k.conj());
        irfft2_pair(spec, self.pad_h, self.pad_w, (side / 2, side / 2), (self.height, self.width))
    }

    /// How much the brightness varies inside the outline of a look, at every point.
    fn spread(&self, look: &Look) -> Vec<f32> {
        let mask = rfft2(&look.weight, look.side, look.side, self.pad_h, self.pad_w);
        let both = self.squares.iter().zip(&self.plain).zip(&mask).map(|((&s, &p), &m)| (s + Complex::new(0.0f32, 1.0) * p) * m.conj()).collect();
        let (squares, plain) = irfft2_pair(both, self.pad_h, self.pad_w, (look.side / 2, look.side / 2), (self.height, self.width));
        let floor = look.total * 1e-3;
        squares.into_iter().zip(plain).map(|(sq, pm)| (sq - pm * pm / look.total).max(floor).sqrt()).collect()
    }
}

pub struct Follow {
    pub places: Vec<(i32, i32)>,
    looks: Vec<RgbaImage>,
    small: Vec<Look>,
    pub good: Vec<usize>,
    /// How many signs the last near() saw, also when they were too few for an answer.
    pub seen: usize,
}

pub type Rect = (u32, u32, u32, u32);
pub type PartBox = (Vec<usize>, Rect);
type BestPart = (i64, Vec<usize>, (i32, i32, i32, i32));

impl Follow {
    pub fn new(image: &RgbImage, places: &[(i32, i32)]) -> Self {
        let (w, h) = (image.width() as i32, image.height() as i32);
        let kept: Vec<(i32, i32)> = places.iter().copied().filter(|&(x, y)| x >= HALF && x < w - HALF && y >= HALF && y < h - HALF).collect();
        let looks: Vec<RgbaImage> = kept.iter().map(|&(x, y)| learn(image, x, y)).collect();
        let small: Vec<Look> = looks.iter().take(MOST + 2).map(Look::new).collect();
        Follow { places: kept, looks, small, good: vec![], seen: 0 }
    }

    pub fn on_screen(&self, shift: (i32, i32), size: (u32, u32)) -> Vec<usize> {
        let (w, h) = (size.0 as f64, size.1 as f64);
        let mut seen: Vec<(f64, usize)> = self
            .places
            .iter()
            .enumerate()
            .filter_map(|(n, &(x, y))| {
                let (nx, ny) = (x + shift.0, y + shift.1);
                if nx > 20 && (nx as f64) < w - 20.0 && ny > 20 && (ny as f64) < h * SHOWN && !in_portraits(nx, ny) {
                    let dist = (nx as f64 - w / 2.0).abs() / w + (ny as f64 - h / 2.0).abs() / h;
                    Some((dist, n))
                } else {
                    None
                }
            })
            .collect();
        seen.sort_by(|a, b| a.0.total_cmp(&b.0));
        seen.into_iter().map(|(_, n)| n).collect()
    }

    pub fn part(&self, shift: (i32, i32), size: (u32, u32), reach: i32) -> Option<PartBox> {
        let seen: HashSet<usize> = self.on_screen(shift, size).into_iter().collect();
        let good: Vec<usize> = self.good.iter().copied().filter(|n| seen.contains(n)).collect();
        if good.len() < LEAST {
            return None;
        }
        let mut best: Option<BestPart> = None;
        for &n in &good {
            let mut near = good.clone();
            near.sort_by_key(|&m| (self.places[m].0 - self.places[n].0).abs().max((self.places[m].1 - self.places[n].1).abs()));
            near.truncate(FEW);
            let min_x = near.iter().map(|&m| self.places[m].0).min().unwrap();
            let max_x = near.iter().map(|&m| self.places[m].0).max().unwrap();
            let min_y = near.iter().map(|&m| self.places[m].1).min().unwrap();
            let max_y = near.iter().map(|&m| self.places[m].1).max().unwrap();
            let area = (max_x - min_x + 2 * reach) as i64 * (max_y - min_y + 2 * reach) as i64;
            if best.as_ref().is_none_or(|b| area < b.0) {
                best = Some((area, near, (min_x, min_y, max_x, max_y)));
            }
        }
        let (_, chosen, (l, t, r, b)) = best?;
        let edge = reach + HALF;
        let left = (l + shift.0 - edge).max(0) as u32;
        let top = (t + shift.1 - edge).max(0) as u32;
        let right = ((r + shift.0 + edge + 1).min(size.0 as i32)).max(left as i32 + 1) as u32;
        let bottom = ((b + shift.1 + edge + 1).min(size.1 as i32)).max(top as i32 + 1) as u32;
        Some((chosen, (left, top, right - left, bottom - top)))
    }

    pub fn near(&mut self, frame: &RgbImage, shift: (i32, i32), reach: i32, chosen: Option<&[usize]>, corner: (i32, i32)) -> Option<((i32, i32), f64, usize)> {
        let whole = chosen.is_none();
        let owned;
        let chosen = match chosen {
            Some(c) => c,
            None => {
                owned = self.on_screen(shift, (frame.width(), frame.height())).into_iter().take(MOST).collect::<Vec<_>>();
                &owned
            }
        };
        self.seen = 0;
        if chosen.len() < LEAST {
            return None;
        }
        let side = (2 * reach + 1) as usize;
        let edge = reach + HALF;
        let patch_side = (2 * edge + 1) as u32;
        let mut maps: Vec<Vec<f32>> = Vec::with_capacity(chosen.len());
        let (fw, fh) = (frame.width() as i32, frame.height() as i32);
        for &n in chosen {
            let cx = self.places[n].0 + shift.0 - corner.0;
            let cy = self.places[n].1 + shift.1 - corner.1;
            let mut piece = RgbImage::new(patch_side, patch_side);
            for py in 0..patch_side as i32 {
                let sy = cy - edge + py;
                if sy < 0 || sy >= fh {
                    continue;
                }
                for px in 0..patch_side as i32 {
                    let sx = cx - edge + px;
                    if sx >= 0 && sx < fw {
                        piece.put_pixel(px as u32, py as u32, *frame.get_pixel(sx as u32, sy as u32));
                    }
                }
            }
            let corr = Picture::new(&piece).correlation(&self.looks[n]);
            let pw = patch_side as usize;
            let mut sub = vec![0.0f32; side * side];
            for y in 0..side {
                for x in 0..side {
                    sub[y * side + x] = corr[(HALF as usize + y) * pw + (HALF as usize + x)].clamp(0.0, 1.0);
                }
            }
            maps.push(sub);
        }
        let best_k = LEAST.max(maps.len() / 2);
        let (mut best_val, mut bx, mut by) = (f64::NEG_INFINITY, 0usize, 0usize);
        let mut col = Vec::with_capacity(maps.len());
        for y in 0..side {
            for x in 0..side {
                col.clear();
                for m in &maps {
                    col.push(m[y * side + x]);
                }
                col.sort_by(|a, b| b.total_cmp(a));
                let mean = col.iter().take(best_k).map(|&v| v as f64).sum::<f64>() / best_k as f64;
                if mean > best_val {
                    best_val = mean;
                    bx = x;
                    by = y;
                }
            }
        }
        let mut there = Vec::with_capacity(maps.len());
        for m in &maps {
            let mut peak = 0.0f32;
            for dy in -1isize..=1 {
                let ny = by as isize + dy;
                if ny < 0 || ny >= side as isize {
                    continue;
                }
                for dx in -1isize..=1 {
                    let nx = bx as isize + dx;
                    if nx >= 0 && nx < side as isize {
                        peak = peak.max(m[ny as usize * side + nx as usize]);
                    }
                }
            }
            there.push(peak as f64 >= ALONE);
        }
        let count = there.iter().filter(|&&t| t).count();
        self.seen = count;
        if best_val < SURE || count < LEAST {
            return None;
        }
        if whole {
            self.good = chosen.iter().zip(&there).filter_map(|(&n, &ok)| ok.then_some(n)).collect();
        }
        Some(((shift.0 + bx as i32 - reach, shift.1 + by as i32 - reach), best_val, count))
    }

    pub fn anywhere(&mut self, frame: &RgbImage) -> Option<((i32, i32), f64, usize)> {
        let screen = Coarse::new(frame);
        let (high, wide) = (screen.height, screen.width);
        let (vh, vw) = (2 * high + 1, 2 * wide + 1);
        let mut votes = vec![0.0f32; vh * vw];
        for (&(x, y), fit) in self.places.iter().zip(screen.fits(&self.small)) {
            let top = high as isize - (y / 2) as isize;
            let left = wide as isize - (x / 2) as isize;
            if top < 0 || left < 0 {
                continue;
            }
            let (top, left) = (top as usize, left as usize);
            for fy in 0..high {
                for fx in 0..wide {
                    let v = fit[fy * wide + fx].clamp(0.0, 1.0);
                    votes[(top + fy) * vw + (left + fx)] += v * v;
                }
            }
        }
        for _ in 0..5 {
            let (mut best_i, mut best_v) = (0usize, f32::NEG_INFINITY);
            for (i, &v) in votes.iter().enumerate() {
                if v > best_v {
                    best_v = v;
                    best_i = i;
                }
            }
            let (y, x) = (best_i / vw, best_i % vw);
            let shift = (2 * (x as i32 - wide as i32), 2 * (y as i32 - high as i32));
            if let Some(found) = self.near(frame, shift, 6, None, (0, 0)) {
                return Some(found);
            }
            for dy in y.saturating_sub(3)..(y + 4).min(vh) {
                for dx in x.saturating_sub(3)..(x + 4).min(vw) {
                    votes[dy * vw + dx] = 0.0;
                }
            }
        }
        None
    }
}

pub struct Finder {
    pictures: HashMap<String, Vec<RgbaImage>>,
    looks: Vec<Look>,
}

impl Finder {
    pub fn new(detonators: Vec<RgbaImage>) -> Self {
        let looks = detonators.iter().map(Look::new).collect();
        Finder { pictures: HashMap::from([("detonator".into(), detonators)]), looks }
    }

    pub fn sees(&self, frame: &RgbImage) -> bool {
        let screen = Coarse::new(frame);
        let (h, w) = (screen.height, screen.width);
        for mut fit in screen.fits(&self.looks) {
            for _ in 0..4 {
                let (mut best_i, mut best_v) = (0usize, f32::NEG_INFINITY);
                for (i, &v) in fit.iter().enumerate() {
                    if v > best_v {
                        best_v = v;
                        best_i = i;
                    }
                }
                if (best_v as f64) < THRESHOLD - LOWER {
                    break;
                }
                let (y, x) = (best_i / w, best_i % w);
                for dy in y.saturating_sub(4)..(y + 5).min(h) {
                    for dx in x.saturating_sub(4)..(x + 5).min(w) {
                        fit[dy * w + dx] = 0.0;
                    }
                }
                let x0 = (2 * x as i32 - 40).max(0) as u32;
                let y0 = (2 * y as i32 - 40).max(0) as u32;
                let x1 = ((2 * x as i32 + 40).min(frame.width() as i32)).max(x0 as i32 + 1) as u32;
                let y1 = ((2 * y as i32 + 40).min(frame.height() as i32)).max(y0 as i32 + 1) as u32;
                let piece = imageops::crop_imm(frame, x0, y0, x1 - x0, y1 - y0).to_image();
                if !find_icons(&piece, &self.pictures, THRESHOLD).is_empty() {
                    return true;
                }
            }
        }
        false
    }
}
