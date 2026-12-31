// SPDX-License-Identifier: AGPL-3.0-only
//! Where the items are in a picture of a stash tab: the grid, the occupied cells and one box per item.
use image::{RgbImage, imageops};
use regex::Regex;
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs::File,
    io::{self, BufReader, BufWriter},
    path::{Path, PathBuf},
    sync::LazyLock,
};

pub const GRID: &str = "23,170,70.17,12,12";
pub const CLOSE_BUTTON: (u32, u32, u32, u32) = (826, 78, 850, 102);
pub const HEIGHT: f64 = 1440.0;
const CLEAR: f64 = 60.0;
pub const TINTS: [[u8; 3]; 2] = [[42, 1, 1], [0, 0, 28]];
const SHAPES: [(usize, usize); 8] = [(1, 1), (1, 2), (2, 1), (2, 2), (3, 1), (3, 2), (4, 1), (4, 2)];

static ITEM_CLASS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^Item Class: (.+)$").unwrap());

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub x: f64,
    pub y: f64,
    pub cell: f64,
    pub columns: usize,
    pub rows: usize,
}

pub fn scale_of(image: &RgbImage) -> f64 {
    image.height() as f64 / HEIGHT
}

pub fn stash_is_open(image: &RgbImage) -> bool {
    let scale = scale_of(image);
    let x0 = (CLOSE_BUTTON.0 as f64 * scale).round() as u32;
    let y0 = (CLOSE_BUTTON.1 as f64 * scale).round() as u32;
    let x1 = ((CLOSE_BUTTON.2 as f64 * scale).round() as u32).min(image.width());
    let y1 = ((CLOSE_BUTTON.3 as f64 * scale).round() as u32).min(image.height());
    let mut red = 0usize;
    for y in y0..y1 {
        for x in x0..x1 {
            let [r, g, b] = image.get_pixel(x, y).0;
            if r > 70 && r as u16 > 2 * g as u16 && r as u16 > 2 * b as u16 {
                red += 1;
            }
        }
    }
    red as f64 >= 60.0 * scale * scale
}

pub fn parse_grid(text: &str) -> Option<Grid> {
    let parts: Vec<f64> = text.split(',').filter_map(|v| v.trim().parse().ok()).collect();
    if parts.len() != 5 {
        return None;
    }
    Some(Grid { x: parts[0], y: parts[1], cell: parts[2], columns: parts[3] as usize, rows: parts[4] as usize })
}

fn median_f64(mut vals: Vec<f64>) -> f64 {
    if vals.is_empty() {
        return 0.0;
    }
    vals.sort_by(f64::total_cmp);
    let mid = vals.len() / 2;
    if vals.len() % 2 == 1 { vals[mid] } else { (vals[mid - 1] + vals[mid]) / 2.0 }
}

pub fn is_quad(image: &RgbImage, grid: Grid) -> bool {
    let (w, h) = (image.width() as i32, image.height() as i32);
    let y0 = (grid.y.round() as i32).clamp(0, h);
    let y1 = ((grid.y + grid.cell * grid.rows as f64).round() as i32).clamp(y0, h);
    let away = ((grid.cell * 0.09).round() as i32).max(4);
    let line = |at_cell: f64| -> f64 {
        let at = (grid.x + grid.cell * at_cell).round() as i32;
        let mut diffs = Vec::with_capacity((y1 - y0) as usize);
        for y in y0..y1 {
            let mut best = 0i32;
            for dx in -2..=2 {
                let px = (at + dx).clamp(0, w - 1) as u32;
                best = best.max(image.get_pixel(px, y as u32).0[1] as i32);
            }
            let left = image.get_pixel((at - away).clamp(0, w - 1) as u32, y as u32).0[1] as f64;
            let right = image.get_pixel((at + away).clamp(0, w - 1) as u32, y as u32).0[1] as f64;
            diffs.push(best as f64 - (left + right) / 2.0);
        }
        median_f64(diffs)
    };
    let full = median_f64((1..grid.columns).map(|n| line(n as f64)).collect());
    let half = median_f64((0..grid.columns).map(|n| line(n as f64 + 0.5)).collect());
    half > full / 2.0
}

pub fn tab_grid(image: &RgbImage, custom: Option<&str>) -> Grid {
    let base = parse_grid(custom.unwrap_or(GRID)).unwrap_or(Grid { x: 23.0, y: 170.0, cell: 70.17, columns: 12, rows: 12 });
    let scale = scale_of(image);
    let found = Grid { x: base.x * scale, y: base.y * scale, cell: base.cell * scale, columns: base.columns, rows: base.rows };
    if custom.is_none() && is_quad(image, found) {
        Grid { x: found.x, y: found.y, cell: found.cell / 2.0, columns: found.columns * 2, rows: found.rows * 2 }
    } else {
        found
    }
}

pub fn occupied_cells(image: &RgbImage, grid: Grid) -> HashSet<(usize, usize)> {
    let spots = [0.08, 0.2, 0.5, 0.8, 0.92];
    let mut found = HashSet::new();
    let (w, h) = (image.width() as i32, image.height() as i32);
    for row in 0..grid.rows {
        for col in 0..grid.columns {
            let mut score = 0usize;
            for fx in spots {
                for fy in spots {
                    let px = ((grid.x + grid.cell * (col as f64 + fx)) as i32).clamp(0, w - 1) as u32;
                    let py = ((grid.y + grid.cell * (row as f64 + fy)) as i32).clamp(0, h - 1) as u32;
                    let [r, g, b] = image.get_pixel(px, py).0;
                    if (b > r.saturating_add(8) && b > g.saturating_add(6)) || (r > g.saturating_add(8) && r > b.saturating_add(6)) || r.max(g).max(b) > 60 {
                        score += 1;
                    }
                }
            }
            if score >= 5 {
                found.insert((row, col));
            }
        }
    }
    found
}

type CellPos = (usize, usize);
type CellSet = BTreeSet<CellPos>;
type Piece = (CellSet, (f64, f64, f64, f64));
type Joints = HashMap<(CellPos, CellPos), usize>;
type CostFn<'a> = &'a dyn Fn(&CellSet, usize, usize, usize, usize) -> Option<f64>;

fn pieces(image: &RgbImage, grid: Grid, occupied: &HashSet<(usize, usize)>) -> (Vec<Piece>, HashMap<(usize, usize), usize>) {
    let (w, h) = (image.width() as usize, image.height() as usize);
    let mut away0 = vec![0u8; w * h];
    let mut away1 = vec![0u8; w * h];
    let mut is_art = vec![false; w * h];
    let mut is_plain = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            let [r, g, b] = image.get_pixel(x as u32, y as u32).0;
            let d0 = r.abs_diff(TINTS[0][0]).max(g.abs_diff(TINTS[0][1])).max(b.abs_diff(TINTS[0][2]));
            let d1 = r.abs_diff(TINTS[1][0]).max(g.abs_diff(TINTS[1][1])).max(b.abs_diff(TINTS[1][2]));
            let idx = y * w + x;
            away0[idx] = d0;
            away1[idx] = d1;
            let dmin = d0.min(d1);
            is_art[idx] = dmin > 20;
            is_plain[idx] = dmin <= 5;
        }
    }
    let edge = ((grid.cell * 0.07).round() as usize).max(2);
    let reach = ((grid.cell * 0.13).round() as usize).max(4);
    let cell_i = grid.cell as usize;
    let mut tints = HashMap::new();
    let mut spans: HashMap<(usize, usize), [f64; 4]> = HashMap::new();

    for &(row, col) in occupied {
        let left = (grid.x + grid.cell * col as f64).round().max(0.0) as usize;
        let top = (grid.y + grid.cell * row as f64).round().max(0.0) as usize;
        let y0 = (top + edge).min(h);
        let y1 = (top + cell_i).saturating_sub(edge).min(h);
        let x0 = (left + edge).min(w);
        let x1 = (left + cell_i).saturating_sub(edge).min(w);
        let (mut c0, mut c1, mut art_count) = (0usize, 0usize, 0usize);
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (usize::MAX, usize::MAX, 0usize, 0usize);
        for y in y0..y1 {
            for x in x0..x1 {
                let idx = y * w + x;
                if away0[idx] <= 5 {
                    c0 += 1;
                }
                if away1[idx] <= 5 {
                    c1 += 1;
                }
                if is_art[idx] {
                    art_count += 1;
                    min_x = min_x.min(x - x0);
                    max_x = max_x.max(x - x0);
                    min_y = min_y.min(y - y0);
                    max_y = max_y.max(y - y0);
                }
            }
        }
        tints.insert((row, col), usize::from(c1 > c0));
        if art_count as f64 >= 0.005 * grid.cell * grid.cell {
            spans.insert(
                (row, col),
                [
                    (min_x + edge) as f64 / grid.cell + col as f64,
                    (min_y + edge) as f64 / grid.cell + row as f64,
                    (max_x + edge) as f64 / grid.cell + col as f64,
                    (max_y + edge) as f64 / grid.cell + row as f64,
                ],
            );
        }
    }

    let mut joints: Joints = HashMap::new();
    for &(row, col) in spans.keys() {
        let x0 = ((grid.x + grid.cell * col as f64).round().max(0.0) as usize + edge).min(w);
        let x1 = ((grid.x + grid.cell * (col + 1) as f64).round().max(0.0) as usize).saturating_sub(edge).min(w);
        let y0 = ((grid.y + grid.cell * row as f64).round().max(0.0) as usize + edge).min(h);
        let y1 = ((grid.y + grid.cell * (row + 1) as f64).round().max(0.0) as usize).saturating_sub(edge).min(h);
        let right = (grid.x + grid.cell * (col + 1) as f64).round().max(0.0) as usize;
        let below = (grid.y + grid.cell * (row + 1) as f64).round().max(0.0) as usize;

        if spans.contains_key(&(row, col + 1)) {
            let sx0 = right.saturating_sub(reach);
            let sx1 = (right + reach + 1).min(w);
            let crossed = (y0..y1).filter(|&y| !(sx0..sx1).any(|x| is_plain[y * w + x])).count();
            if crossed > 0 {
                joints.insert(((row, col), (row, col + 1)), crossed);
            }
        }
        if spans.contains_key(&(row + 1, col)) {
            let sy0 = below.saturating_sub(reach);
            let sy1 = (below + reach + 1).min(h);
            let crossed = (x0..x1).filter(|&x| !(sy0..sy1).any(|y| is_plain[y * w + x])).count();
            if crossed > 0 {
                joints.insert(((row, col), (row + 1, col)), crossed);
            }
        }
    }

    fn split_groups(cells: &CellSet, least: usize, joints: &Joints, tints: &HashMap<(usize, usize), usize>) -> Vec<CellSet> {
        let mut left = cells.clone();
        let mut found = vec![];
        while let Some(first) = left.pop_first() {
            let mut group = CellSet::new();
            let mut stack = vec![first];
            while let Some(cell) = stack.pop() {
                group.insert(cell);
                let mut near = vec![];
                for (&(a, b), &crossed) in joints {
                    if crossed >= least {
                        let other = if a == cell {
                            b
                        } else if b == cell {
                            a
                        } else {
                            continue;
                        };
                        if left.remove(&other) {
                            near.push(other);
                        }
                    }
                }
                stack.extend(near);
            }
            let min_r = group.iter().map(|c| c.0).min().unwrap();
            let max_r = group.iter().map(|c| c.0).max().unwrap();
            let min_c = group.iter().map(|c| c.1).min().unwrap();
            let max_c = group.iter().map(|c| c.1).max().unwrap();
            let first_tint = tints[group.first().unwrap()];
            let one_tint = group.iter().all(|c| tints[c] == first_tint);
            if (max_r - min_r < 4 && max_c - min_c < 2 && one_tint) || group.len() == 1 {
                found.push(group);
            } else {
                found.extend(split_groups(&group, least + 1, joints, tints));
            }
        }
        found
    }

    let all: CellSet = spans.keys().copied().collect();
    let grouped = split_groups(&all, 1, &joints, &tints);
    let result = grouped
        .into_iter()
        .map(|cells| {
            let l = cells.iter().map(|c| spans[c][0]).fold(f64::INFINITY, f64::min);
            let t = cells.iter().map(|c| spans[c][1]).fold(f64::INFINITY, f64::min);
            let r = cells.iter().map(|c| spans[c][2]).fold(f64::NEG_INFINITY, f64::max);
            let b = cells.iter().map(|c| spans[c][3]).fold(f64::NEG_INFINITY, f64::max);
            (cells, (l, t, r, b))
        })
        .collect();
    (result, tints)
}

pub type BoxFound = (usize, usize, usize, usize, bool);

pub fn boxes(image: &RgbImage, grid: Grid, occupied: &HashSet<(usize, usize)>) -> Vec<BoxFound> {
    let owned_img;
    let (img, grid) = if grid.cell < CLEAR {
        let times = 70.0 / grid.cell;
        let x0 = (grid.x.round() as i32 - 8).max(0) as u32;
        let y0 = (grid.y.round() as i32 - 8).max(0) as u32;
        let x1 = ((grid.x + grid.cell * grid.columns as f64).round() as u32 + 8).min(image.width());
        let y1 = ((grid.y + grid.cell * grid.rows as f64).round() as u32 + 8).min(image.height());
        let cropped = imageops::crop_imm(image, x0, y0, x1.saturating_sub(x0).max(1), y1.saturating_sub(y0).max(1)).to_image();
        let nw = ((cropped.width() as f64 * times).round() as u32).max(1);
        let nh = ((cropped.height() as f64 * times).round() as u32).max(1);
        owned_img = imageops::resize(&cropped, nw, nh, imageops::FilterType::Lanczos3);
        let new_grid = Grid { x: (grid.x - x0 as f64) * times, y: (grid.y - y0 as f64) * times, cell: grid.cell * times, columns: grid.columns, rows: grid.rows };
        (&owned_img, new_grid)
    } else {
        (image, grid)
    };
    let (groups, tints) = pieces(img, grid, occupied);
    let mut of: HashMap<(usize, usize), usize> = HashMap::new();
    for (n, (cells, _)) in groups.iter().enumerate() {
        for &cell in cells {
            of.insert(cell, n);
        }
    }

    let cost = |cells: &CellSet, row: usize, col: usize, height: usize, width: usize| -> Option<f64> {
        let inside: HashSet<usize> = cells.iter().filter_map(|c| of.get(c).copied()).collect();
        if inside.is_empty() {
            return None;
        }
        let first_tint = tints[cells.first().unwrap()];
        if cells.iter().any(|c| tints[c] != first_tint) || inside.iter().any(|&n| !groups[n].0.is_subset(cells)) {
            return None;
        }
        let l = inside.iter().map(|&n| groups[n].1.0).fold(f64::INFINITY, f64::min);
        let t = inside.iter().map(|&n| groups[n].1.1).fold(f64::INFINITY, f64::min);
        let r = inside.iter().map(|&n| groups[n].1.2).fold(f64::NEG_INFINITY, f64::max);
        let b = inside.iter().map(|&n| groups[n].1.3).fold(f64::NEG_INFINITY, f64::max);
        let off = ((l + r) / 2.0 - col as f64 - width as f64 / 2.0).abs() + ((t + b) / 2.0 - row as f64 - height as f64 / 2.0).abs();
        Some(off + 0.3 * (inside.len() - 1) as f64 + 0.02 * cells.len() as f64)
    };

    fn cover(left: &CellSet, known: &mut HashMap<CellSet, (f64, Vec<BoxFound>)>, cost: CostFn<'_>) -> (f64, Vec<BoxFound>) {
        if left.is_empty() {
            return (0.0, vec![]);
        }
        if let Some(cached) = known.get(left) {
            return cached.clone();
        }
        let &(row, col) = left.first().unwrap();
        let mut without_one = left.clone();
        without_one.remove(&(row, col));
        let (total, rest) = cover(&without_one, known, cost);
        let mut best_cost = total + 3.0;
        let mut best_boxes = vec![(row, col, 1, 1, false)];
        best_boxes.extend(rest);

        for (height, width) in SHAPES {
            let mut cells = CellSet::new();
            for r in 0..height {
                for c in 0..width {
                    cells.insert((row + r, col + c));
                }
            }
            if !cells.is_subset(left) {
                continue;
            }
            if let Some(price) = cost(&cells, row, col, height, width) {
                let remaining: CellSet = left.difference(&cells).copied().collect();
                let (t, rest) = cover(&remaining, known, cost);
                let cand_cost = t + price;
                let mut cand_boxes = vec![(row, col, height, width, true)];
                cand_boxes.extend(rest);
                if cand_cost < best_cost || ((cand_cost - best_cost).abs() < 1e-12 && cand_boxes < best_boxes) {
                    best_cost = cand_cost;
                    best_boxes = cand_boxes;
                }
            }
        }
        known.insert(left.clone(), (best_cost, best_boxes.clone()));
        (best_cost, best_boxes)
    }

    let mut known = HashMap::new();
    let mut found = vec![];
    let mut todo: BTreeSet<(usize, usize)> = occupied.iter().copied().collect();
    while let Some(first) = todo.pop_first() {
        let mut patch = CellSet::new();
        let mut stack = vec![first];
        while let Some((r, c)) = stack.pop() {
            patch.insert((r, c));
            let t = tints[&(r, c)];
            for (nr, nc) in [(r + 1, c), (r.wrapping_sub(1), c), (r, c + 1), (r, c.wrapping_sub(1))] {
                if todo.contains(&(nr, nc)) && tints[&(nr, nc)] == t {
                    todo.remove(&(nr, nc));
                    stack.push((nr, nc));
                }
            }
        }
        found.extend(cover(&patch, &mut known, &cost).1);
    }
    found.sort();
    found
}

pub fn size_of(text: &str) -> Option<(usize, usize)> {
    if text.contains("Stack Size:") {
        return Some((1, 1));
    }
    let class = ITEM_CLASS.captures(text)?.get(1)?.as_str().trim();
    match class {
        "Belts" => Some((1, 2)),
        "Body Armours" => Some((3, 2)),
        "Rings" | "Amulets" | "Jewels" | "Charms" => Some((1, 1)),
        "Gloves" | "Boots" | "Helmets" => Some((2, 2)),
        _ => None,
    }
}

pub fn box_at(found: &[BoxFound], row: usize, col: usize, text: &str) -> (usize, usize, usize, usize) {
    let (mut top, mut left, mut height, mut width) =
        found.iter().find(|&&(r, c, h, w, _)| r <= row && row < r + h && c <= col && col < c + w).map_or((row, col, 1, 1), |&(r, c, h, w, _)| (r, c, h, w));
    if let Some((sh, sw)) = size_of(text)
        && (sh, sw) != (height, width)
    {
        top += ((row - top) / sh) * sh;
        left += ((col - left) / sw) * sw;
        height = sh;
        width = sw;
    }
    (top, left, height, width)
}

pub fn picture_beside(path: &Path) -> PathBuf {
    path.with_extension("png")
}

/// Saves the cropped tab picture with the grid coordinates in a PNG tEXt chunk ("grid").
pub fn save_picture(image: &RgbImage, grid: Grid, path: &Path) -> io::Result<()> {
    let edge = grid.cell * if grid.columns == 12 { 0.25 } else { 0.5 };
    let left = (grid.x - edge).round().max(0.0) as u32;
    let top = (grid.y - edge).round().max(0.0) as u32;
    let right = ((grid.x + grid.cell * grid.columns as f64 + edge).round() as u32).min(image.width());
    let bottom = ((grid.y + grid.cell * grid.rows as f64 + edge).round() as u32).min(image.height());
    let cropped = imageops::crop_imm(image, left, top, right.saturating_sub(left).max(1), bottom.saturating_sub(top).max(1)).to_image();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = File::create(path)?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), cropped.width(), cropped.height());
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let grid_text = format!("{:.2},{:.2},{:.4},{},{}", grid.x - left as f64, grid.y - top as f64, grid.cell, grid.columns, grid.rows);
    encoder.add_text_chunk("grid".into(), grid_text).map_err(|e| io::Error::other(e.to_string()))?;
    let mut writer = encoder.write_header().map_err(|e| io::Error::other(e.to_string()))?;
    writer.write_image_data(cropped.as_raw()).map_err(|e| io::Error::other(e.to_string()))
}

/// Reads the saved "grid" PNG tEXt chunk from a tab picture, if present.
pub fn read_picture_grid(path: &Path) -> Option<Grid> {
    let file = File::open(path).ok()?;
    let decoder = png::Decoder::new(BufReader::new(file));
    let reader = decoder.read_info().ok()?;
    let chunk = reader.info().uncompressed_latin1_text.iter().find(|c| c.keyword == "grid")?;
    parse_grid(&chunk.text)
}
