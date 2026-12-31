// SPDX-License-Identifier: AGPL-3.0-only
//! Finding Expedition icons and the detonator on a screenshot using 2D FFT normalized cross-correlation.
use super::fft2d::{fast_len, irfft2_roll, reduce2_rgb_image, rfft2};
use image::{RgbImage, Rgba, RgbaImage, imageops};
use rustfft::num_complex::Complex;
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    io::Read,
    path::Path,
    time::Duration,
};

pub const HEIGHT: u32 = 1440;
pub const ICONS: [u32; 2] = [22, 23];
pub const PLACED: [u32; 2] = [33, 34];
pub const THRESHOLD: f64 = 0.7;
pub const LEARNED: u32 = 21;
pub const SOURCE: &str = "https://cdn.poe2db.tw/image/Art/2DArt/minimap/player/";
const PAD: usize = 32;
pub const LOWER: f64 = 0.25;
const COVERED: f64 = 0.74;
const AHEAD: f64 = 0.02;

pub const ICON_NAMES: [(&str, Option<&str>); 20] = [
    ("golden chest", None),
    ("currency", Some("RewardChestCurrencyRare")),
    ("unique", Some("RewardChestUnique")),
    ("maps", Some("RewardChestMaps")),
    ("generic", Some("RewardChestGeneric")),
    ("runes", Some("RewardChestRunes")),
    ("expedition", Some("RewardChestExpedition")),
    ("fragments", Some("RewardChestFragment")),
    ("gems", Some("RewardChestGems")),
    ("trinkets", Some("RewardChestTrinkets")),
    ("essence", Some("RewardChestEssence")),
    ("armour", Some("RewardChestArmour")),
    ("weapons", Some("RewardChestWeapons")),
    ("boss", Some("ExpeditionBoss")),
    ("point of interest", Some("ExpeditionPOI")),
    ("cave", Some("ExpeditionCavernEntrance")),
    ("remnant", Some("Expedition2RemnantActive")),
    ("marked place", None),
    ("detonator", Some("ExpeditionDetonator")),
    ("explosive", Some("ExpeditionDynamite")),
];

pub fn in_portraits(x: i32, y: i32) -> bool {
    x <= 330 && y <= 460
}

pub fn fit_height(image: &RgbImage) -> RgbImage {
    if image.height() == HEIGHT {
        return image.clone();
    }
    let nw = ((image.width() as f64 * HEIGHT as f64 / image.height().max(1) as f64).round() as u32).max(1);
    imageops::resize(image, nw, HEIGHT, imageops::FilterType::Lanczos3)
}

pub fn open_rgb(path: &Path) -> Result<RgbImage, String> {
    image::open(path).map(|i| i.to_rgb8()).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn learn(image: &RgbImage, x: i32, y: i32) -> RgbaImage {
    let half = (LEARNED / 2) as i32;
    let mut piece = RgbaImage::from_pixel(LEARNED, LEARNED, Rgba([0, 0, 0, 0]));
    let center = (LEARNED as f64 - 1.0) / 2.0;
    let rad = (LEARNED as f64 - 3.0) / 2.0;
    for py in 0..LEARNED {
        for px in 0..LEARNED {
            let (dx, dy) = (px as f64 - center, py as f64 - center);
            if dx * dx + dy * dy > rad * rad {
                continue;
            }
            let (sx, sy) = (x - half + px as i32, y - half + py as i32);
            if sx >= 0 && sy >= 0 && (sx as u32) < image.width() && (sy as u32) < image.height() {
                let p = image.get_pixel(sx as u32, sy as u32).0;
                piece.put_pixel(px, py, Rgba([p[0], p[1], p[2], 255]));
            }
        }
    }
    piece
}

pub fn download_icon(folder: &Path, name: &str) -> Option<RgbaImage> {
    let path = folder.join(format!("{name}.webp"));
    if !path.exists() {
        let _ = fs::create_dir_all(folder);
        let url = format!("{SOURCE}{name}.webp");
        let agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(30))).build().new_agent();
        let resp = agent.get(&url).header("User-Agent", "Mozilla/5.0").call().ok()?;
        let mut bytes = vec![];
        resp.into_body().into_reader().take(2_000_000).read_to_end(&mut bytes).ok()?;
        fs::write(&path, &bytes).ok()?;
    }
    image::open(&path).ok().map(|i| i.to_rgba8())
}

pub fn templates(folder: &Path) -> HashMap<String, Vec<RgbaImage>> {
    let mut out = HashMap::new();
    for (kind, name) in ICON_NAMES {
        let mut list = vec![];
        if let Some(name) = name
            && let Some(base) = download_icon(folder, name)
        {
            let sizes = if kind == "explosive" { PLACED } else { ICONS };
            for size in sizes {
                list.push(imageops::resize(&base, size, size, imageops::FilterType::Lanczos3));
            }
        }
        let learned = folder.join(format!("learned {kind}.png"));
        if learned.exists()
            && let Ok(img) = image::open(&learned)
        {
            list.push(img.to_rgba8());
        }
        out.insert(kind.to_owned(), list);
    }
    out
}

pub struct Picture {
    pub height: usize,
    pub width: usize,
    pad_h: usize,
    pad_w: usize,
    colours: [Vec<Complex<f32>>; 3],
    squares: Vec<Complex<f32>>,
}

impl Picture {
    pub fn new(image: &RgbImage) -> Self {
        let (w, h) = (image.width() as usize, image.height() as usize);
        let pad_h = fast_len(h + 64);
        let pad_w = fast_len(w + 64);
        let n = (w * h).max(1);
        let mut sum = 0.0f64;
        for p in image.pixels() {
            sum += (p[0] as f64 + p[1] as f64 + p[2] as f64) / 255.0;
        }
        let mean = (sum / (n * 3) as f64) as f32;
        let mut ch = [vec![0.0f32; w * h], vec![0.0f32; w * h], vec![0.0f32; w * h]];
        let mut sq = vec![0.0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                let p = image.get_pixel(x as u32, y as u32).0;
                let idx = y * w + x;
                let mut s2 = 0.0f32;
                for c in 0..3 {
                    let v = p[c] as f32 / 255.0 - mean;
                    ch[c][idx] = v;
                    s2 += v * v;
                }
                sq[idx] = s2;
            }
        }
        let colours = [rfft2(&ch[0], h, w, pad_h, pad_w), rfft2(&ch[1], h, w, pad_h, pad_w), rfft2(&ch[2], h, w, pad_h, pad_w)];
        let squares = rfft2(&sq, h, w, pad_h, pad_w);
        Picture { height: h, width: w, pad_h, pad_w, colours, squares }
    }

    pub fn correlation(&self, template: &RgbaImage) -> Vec<f32> {
        let (tw, th) = (template.width() as usize, template.height() as usize);
        let size = th;
        let mut weight = vec![0.0f32; th * tw];
        let mut total = 0.0f32;
        let mut means = [0.0f32; 3];
        for y in 0..th {
            for x in 0..tw {
                let p = template.get_pixel(x as u32, y as u32).0;
                let a = p[3] as f32 / 255.0;
                let w = if a > 0.5 { a } else { 0.0 };
                weight[y * tw + x] = w;
                total += w;
                for c in 0..3 {
                    means[c] += (p[c] as f32 / 255.0) * w;
                }
            }
        }
        if total <= 0.0 {
            return vec![0.0; self.height * self.width];
        }
        for m in &mut means {
            *m /= total;
        }
        let mut norm = 0.0f32;
        let mut cw = [vec![0.0f32; th * tw], vec![0.0f32; th * tw], vec![0.0f32; th * tw]];
        for y in 0..th {
            for x in 0..tw {
                let p = template.get_pixel(x as u32, y as u32).0;
                let idx = y * tw + x;
                let w = weight[idx];
                for c in 0..3 {
                    let v = p[c] as f32 / 255.0 - means[c];
                    norm += v * v * w;
                    cw[c][idx] = v * w;
                }
            }
        }
        if norm <= 0.0 {
            return vec![0.0; self.height * self.width];
        }
        let mask_spec = rfft2(&weight, th, tw, self.pad_h, self.pad_w);
        let mut cross_spec = vec![Complex::new(0.0f32, 0.0f32); self.pad_h * self.pad_w];
        for c in 0..3 {
            let t_spec = rfft2(&cw[c], th, tw, self.pad_h, self.pad_w);
            for (dst, (&s, &t)) in cross_spec.iter_mut().zip(self.colours[c].iter().zip(&t_spec)) {
                *dst += s * t.conj();
            }
        }
        let roll = size / 2;
        let cross = irfft2_roll(&cross_spec, self.pad_h, self.pad_w, roll, roll, self.height, self.width);
        let sq_spec: Vec<Complex<f32>> = self.squares.iter().zip(&mask_spec).map(|(&s, &m)| s * m.conj()).collect();
        let mut spread = irfft2_roll(&sq_spec, self.pad_h, self.pad_w, roll, roll, self.height, self.width);
        for c in 0..3 {
            let c_spec: Vec<Complex<f32>> = self.colours[c].iter().zip(&mask_spec).map(|(&s, &m)| s * m.conj()).collect();
            let cm = irfft2_roll(&c_spec, self.pad_h, self.pad_w, roll, roll, self.height, self.width);
            for (sp, v) in spread.iter_mut().zip(cm) {
                *sp -= v * v / total;
            }
        }
        let floor = total * 3e-3;
        cross.into_iter().zip(spread).map(|(c, s)| c / (s.max(floor) * norm).sqrt()).collect()
    }
}

pub struct Search {
    half: Picture,
    pub height: usize,
    pub width: usize,
    pad_w: usize,
    pixels: Vec<[f32; 3]>,
}

impl Search {
    pub fn new(image: &RgbImage) -> Self {
        let half = Picture::new(&reduce2_rgb_image(image));
        let (w, h) = (image.width() as usize, image.height() as usize);
        let mut sum = 0.0f64;
        for p in image.pixels() {
            sum += (p[0] as f64 + p[1] as f64 + p[2] as f64) / 255.0;
        }
        let mean = (sum / ((w * h).max(1) * 3) as f64) as f32;
        let pad_w = w + 2 * PAD;
        let pad_h = h + 2 * PAD;
        let mut pixels = vec![[0.0f32; 3]; pad_h * pad_w];
        for y in 0..h {
            for x in 0..w {
                let p = image.get_pixel(x as u32, y as u32).0;
                pixels[(y + PAD) * pad_w + (x + PAD)] = [p[0] as f32 / 255.0 - mean, p[1] as f32 / 255.0 - mean, p[2] as f32 / 255.0 - mean];
            }
        }
        Search { half, height: h, width: w, pad_w, pixels }
    }

    pub fn fit(&self, template: &RgbaImage, points: &[(usize, usize)]) -> Vec<f32> {
        let (tw, th) = (template.width() as usize, template.height() as usize);
        let mut entries: Vec<(isize, isize, f32, [f32; 3])> = Vec::new();
        let mut total = 0.0f32;
        let mut means = [0.0f32; 3];
        for y in 0..th {
            for x in 0..tw {
                let p = template.get_pixel(x as u32, y as u32).0;
                let a = p[3] as f32 / 255.0;
                if a > 0.5 {
                    total += a;
                    for c in 0..3 {
                        means[c] += (p[c] as f32 / 255.0) * a;
                    }
                }
            }
        }
        if total <= 0.0 {
            return vec![0.0; points.len()];
        }
        for m in &mut means {
            *m /= total;
        }
        let mut norm = 0.0f32;
        let half_y = (th / 2) as isize;
        let half_x = (tw / 2) as isize;
        for y in 0..th {
            for x in 0..tw {
                let p = template.get_pixel(x as u32, y as u32).0;
                let a = p[3] as f32 / 255.0;
                if a > 0.5 {
                    let mut col = [0.0f32; 3];
                    for c in 0..3 {
                        let v = p[c] as f32 / 255.0 - means[c];
                        norm += v * v * a;
                        col[c] = v * a;
                    }
                    entries.push((y as isize - half_y, x as isize - half_x, a, col));
                }
            }
        }
        if norm <= 0.0 {
            return vec![0.0; points.len()];
        }
        let floor = total * 3e-3;
        points
            .iter()
            .map(|&(x, y)| {
                let cx = (x + PAD) as isize;
                let cy = (y + PAD) as isize;
                let (mut cross, mut sq, mut sum_c) = (0.0f32, 0.0f32, [0.0f32; 3]);
                for &(dy, dx, w, col) in &entries {
                    let p = self.pixels[(cy + dy) as usize * self.pad_w + (cx + dx) as usize];
                    cross += p[0] * col[0] + p[1] * col[1] + p[2] * col[2];
                    sq += (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]) * w;
                    sum_c[0] += p[0] * w;
                    sum_c[1] += p[1] * w;
                    sum_c[2] += p[2] * w;
                }
                let spread = sq - (sum_c[0] * sum_c[0] + sum_c[1] * sum_c[1] + sum_c[2] * sum_c[2]) / total;
                cross / (spread.max(floor) * norm).sqrt()
            })
            .collect()
    }

    pub fn promising(&self, template: &RgbaImage, least: f64, most: usize) -> Vec<(usize, usize)> {
        let side = ((template.width() as f64 / 2.0).round() as u32).max(1);
        let small = imageops::resize(template, side, side, imageops::FilterType::Triangle);
        let fit = self.half.correlation(&small);
        let (hw, hh) = (self.half.width, self.half.height);
        let mut peaks = vec![];
        for y in 0..hh {
            for x in 0..hw {
                let v = fit[y * hw + x];
                if (v as f64) < least {
                    continue;
                }
                let mut is_max = true;
                for dy in -1i32..=1 {
                    let ny = y as i32 + dy;
                    if ny < 0 || ny >= hh as i32 {
                        continue;
                    }
                    for dx in -1i32..=1 {
                        let nx = x as i32 + dx;
                        if nx >= 0 && nx < hw as i32 && fit[ny as usize * hw + nx as usize] > v {
                            is_max = false;
                            break;
                        }
                    }
                    if !is_max {
                        break;
                    }
                }
                if is_max {
                    peaks.push((v, x * 2, y * 2));
                }
            }
        }
        peaks.sort_by(|a, b| b.0.total_cmp(&a.0));
        peaks.truncate(most);
        let inside: Vec<(usize, usize)> = peaks.into_iter().filter(|&(_, x, y)| x < self.width && y < self.height).map(|(_, x, y)| (x, y)).collect();
        if inside.is_empty() {
            return vec![];
        }
        let mut close = vec![f32::NEG_INFINITY; inside.len()];
        for i in 0..3 {
            let shifted: Vec<(usize, usize)> = inside.iter().map(|&(x, y)| ((x + i).min(self.width - 1), (y + i).min(self.height - 1))).collect();
            for (c, v) in close.iter_mut().zip(self.fit(template, &shifted)) {
                *c = c.max(v);
            }
        }
        let mut places = BTreeSet::new();
        for (&(x, y), &c) in inside.iter().zip(&close) {
            if (c as f64) < least - 0.2 {
                continue;
            }
            for dy in -2i32..=3 {
                let ny = y as i32 + dy;
                if ny < 0 || ny >= self.height as i32 {
                    continue;
                }
                for dx in -2i32..=3 {
                    let nx = x as i32 + dx;
                    if nx >= 0 && nx < self.width as i32 {
                        places.insert((nx as usize, ny as usize));
                    }
                }
            }
        }
        places.into_iter().collect()
    }
}

/// [(kind, x, y, fit)]: the best fitting kind at each place, one icon per place.
pub fn find_icons(image: &RgbImage, looks: &HashMap<String, Vec<RgbaImage>>, threshold: f64) -> Vec<(String, i32, i32, f64)> {
    let search = Search::new(image);
    let mut all: Vec<(f64, String, i32, i32)> = vec![];
    for (kind, pictures) in looks {
        let least = if kind == "cave" { 0.85 } else { threshold };
        for look in pictures {
            let pts = search.promising(look, least - LOWER, 150);
            let fits = search.fit(look, &pts);
            for (&(x, y), &f) in pts.iter().zip(&fits) {
                if (f as f64) >= least {
                    all.push((f as f64, kind.clone(), x as i32, y as i32));
                }
            }
        }
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut kept: Vec<(String, i32, i32, f64)> = vec![];
    for (fit, kind, x, y) in all {
        if kept.iter().all(|(_, kx, ky, _)| (x - kx) * (x - kx) + (y - ky) * (y - ky) > 100) {
            kept.push((kind, x, y, fit));
        }
    }
    kept
}

pub fn read(image: &RgbImage, looks: &HashMap<String, Vec<RgbaImage>>) -> Vec<(String, i32, i32, f64)> {
    let crop_h = ((HEIGHT as f64 * 0.83) as u32).min(image.height());
    let cropped = imageops::crop_imm(image, 0, 0, image.width(), crop_h).to_image();
    find_icons(&cropped, looks, THRESHOLD).into_iter().filter(|(_, x, y, _)| !in_portraits(*x, *y)).collect()
}

pub fn detonator(image: &RgbImage, found: &[(String, i32, i32, f64)], looks: &[RgbaImage]) -> (Option<(i32, i32)>, bool) {
    if let Some((_, x, y, _)) = found.iter().find(|(k, ..)| k == "detonator") {
        return (Some((*x, *y)), true);
    }
    let crop_h = ((HEIGHT as f64 * 0.83) as u32).min(image.height());
    let search = Search::new(&imageops::crop_imm(image, 0, 0, image.width(), crop_h).to_image());
    let parts_bounds = [(0.35, 1.0, 0.0, 1.0), (0.0, 0.65, 0.0, 1.0), (0.0, 1.0, 0.0, 0.65), (0.0, 1.0, 0.35, 1.0)];
    let mut places: Vec<(f64, i32, i32)> = vec![];
    for look in looks {
        let size = look.width();
        let mut parts = vec![];
        let mut cand_set = BTreeSet::new();
        for (l, r, t, b) in parts_bounds {
            let mut img = look.clone();
            let (x0, x1) = ((l * size as f64) as u32, (r * size as f64).round() as u32);
            let (y0, y1) = ((t * size as f64) as u32, (b * size as f64).round() as u32);
            for y in 0..img.height() {
                for x in 0..img.width() {
                    if !(x >= x0 && x < x1 && y >= y0 && y < y1) {
                        img.get_pixel_mut(x, y).0[3] = 0;
                    }
                }
            }
            for pt in search.promising(&img, COVERED - LOWER, 150) {
                cand_set.insert(pt);
            }
            parts.push(img);
        }
        let cands: Vec<(usize, usize)> = cand_set.into_iter().collect();
        if cands.is_empty() {
            continue;
        }
        let fits: Vec<Vec<f32>> = parts.iter().map(|p| search.fit(p, &cands)).collect();
        for (i, &(x, y)) in cands.iter().enumerate() {
            let mut vals = [fits[0][i], fits[1][i], fits[2][i], fits[3][i]];
            vals.sort_by(f32::total_cmp);
            let mean_top2 = ((vals[2] + vals[3]) * 0.5) as f64;
            places.push((mean_top2, x as i32, y as i32));
        }
    }
    places.retain(|&(_, x, y)| !in_portraits(x, y) && found.iter().all(|(_, fx, fy, _)| (x - fx).abs() > 10 || (y - fy).abs() > 10));
    places.sort_by(|a, b| b.0.total_cmp(&a.0));
    let Some(&(fit, x, y)) = places.first() else { return (None, false) };
    let other = places.iter().find(|&&(_, ox, oy)| (ox - x).abs() > 12 || (oy - y).abs() > 12).map_or(0.0, |p| p.0);
    if fit >= COVERED && fit - other >= AHEAD { (Some((x, y)), false) } else { (None, false) }
}
