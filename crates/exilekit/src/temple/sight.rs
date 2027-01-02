// SPDX-License-Identifier: AGPL-3.0-only
//! Reads the Temple Console from a picture of the game: where the grid is, what stands on it, and the cards.
//! It only looks at pictures. Nothing here can act in the game.
use super::{
    ALL_SIDES, Board, CELLS, ENTRY, KINDS, Room, SIDE, Tile,
    medal::{MEDALLIONS, Medallion},
    parallel,
};
use image::{RgbImage, RgbaImage, imageops};
use std::{collections::BTreeMap, fs, io::Read, path::Path, time::Duration};

const SOURCE: &str = "https://cdn.poe2db.tw/image/Art/Textures/Interface/2D/2DArt/UIImages/InGame/Incursion2/";
const ATZIRI: &str = "Atziri";
/// A cell is this much lower than it is wide.
const FLAT: f32 = 6.0 / 7.0;
/// The size of a room's picture beside half the width of its cell, as the console draws it.
const ICON: [f32; 5] = [0.76, 0.81, 0.86, 0.91, 0.96];
const SURE: f32 = 0.62;
const AHEAD: f32 = 0.05;

/// The game's pictures of the rooms, by their name in the game's files.
pub type Icons = BTreeMap<&'static str, RgbaImage>;

pub fn icon_names() -> impl Iterator<Item = &'static str> {
    KINDS.iter().map(|k| k.icon).filter(|n| !n.is_empty()).chain([ATZIRI]).chain(MEDALLIONS.iter().map(|m| m.3))
}

fn address(name: &str) -> String {
    format!("{SOURCE}{}{name}.webp", if name.starts_with("Medallion") { "" } else { "RoomIcons/Icon" })
}

/// The pictures kept in `folder`. Those that are missing are fetched once; what cannot be had is left out.
pub fn icons(folder: &Path, get: &dyn Fn(&str) -> Option<Vec<u8>>) -> Icons {
    let _ = fs::create_dir_all(folder);
    icon_names()
        .filter_map(|name| {
            let path = folder.join(format!("{name}.png"));
            if let Ok(known) = image::open(&path) {
                return Some((name, known.to_rgba8()));
            }
            let picture = image::load_from_memory(&get(&address(name))?).ok()?.to_rgba8();
            let _ = picture.save(&path);
            Some((name, picture))
        })
        .collect()
}

pub fn download(address: &str) -> Option<Vec<u8>> {
    if !address.starts_with(SOURCE) {
        return None;
    }
    let agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(20))).build().new_agent();
    let response = agent.get(address).header("User-Agent", "Mozilla/5.0").call().ok()?;
    let mut data = vec![];
    response.into_body().into_reader().take(500_000).read_to_end(&mut data).ok()?;
    Some(data)
}

/// Where the grid lies in a picture: the middle of A1, and half the width of a cell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub x: f32,
    pub y: f32,
    pub half: f32,
}

impl Grid {
    pub fn middle(&self, cell: usize) -> (f32, f32) {
        self.at((cell / SIDE) as f32, (cell % SIDE) as f32)
    }

    fn at(&self, row: f32, column: f32) -> (f32, f32) {
        (self.x + (column - row) * self.half, self.y + (column + row) * self.half * FLAT)
    }

    /// The grid of which Atziri's picture stands at this place, one row above E1.
    fn from_atziri(x: f32, y: f32, half: f32) -> Grid {
        Grid { x: x - 5.0 * half, y: y - 3.0 * half * FLAT, half }
    }
}

/// What one look at the console told.
#[derive(Debug, Clone)]
pub struct Seen {
    pub grid: Grid,
    pub board: Board,
    /// Cells that show something which could not be told.
    pub unsure: Vec<usize>,
    /// The cards beside the grid from top to bottom; nothing for one that could not be told.
    pub hand: Vec<Option<Tile>>,
    /// The middle of each of those cards in the picture.
    pub cards: Vec<(f32, f32)>,
    /// The medallions and the middle of each in the picture.
    pub medals: Vec<(Medallion, (f32, f32))>,
}

struct Look {
    size: usize,
    /// Place from the middle, and the three colours less their mean.
    points: Vec<(i32, i32, [f32; 3])>,
    length: f32,
    /// Every 5th of the points, for a first look, and their length.
    few: Vec<(i32, i32, [f32; 3])>,
    few_length: f32,
}

impl Look {
    fn new(icon: &RgbaImage, size: usize) -> Look {
        let small = imageops::resize(icon, size as u32, size as u32, imageops::FilterType::Triangle);
        let half = size as i32 / 2;
        let mut points: Vec<(i32, i32, [f32; 3])> =
            small.enumerate_pixels().filter(|(_, _, p)| p.0[3] > 200).map(|(x, y, p)| (x as i32 - half, y as i32 - half, [0, 1, 2].map(|c| f32::from(p.0[c])))).collect();
        let level = |points: &mut Vec<(i32, i32, [f32; 3])>| {
            let mean = points.iter().flat_map(|p| p.2).sum::<f32>() / (points.len() * 3).max(1) as f32;
            points.iter_mut().for_each(|p| p.2 = p.2.map(|v| v - mean));
            points.iter().flat_map(|p| p.2).map(|v| v * v).sum::<f32>().sqrt().max(1e-3)
        };
        let mut few: Vec<_> = points.iter().step_by(5).copied().collect();
        let (few_length, length) = (level(&mut few), level(&mut points));
        Look { size, points, length, few, few_length }
    }
}

struct Picture {
    w: i32,
    h: i32,
    px: Vec<[f32; 3]>,
}

fn light(p: [f32; 3]) -> f32 {
    0.3 * p[0] + 0.59 * p[1] + 0.11 * p[2]
}

/// The colour of walls and rails: bright, and yellow rather than the red of power lines.
fn golden(p: [f32; 3]) -> bool {
    p[0] > 62.0 && p[1] > 0.74 * p[0] && p[2] < 0.78 * p[0]
}

impl Picture {
    fn new(image: &RgbImage) -> Picture {
        Picture { w: image.width() as i32, h: image.height() as i32, px: image.pixels().map(|p| p.0.map(f32::from)).collect() }
    }

    fn get(&self, x: i32, y: i32) -> [f32; 3] {
        if x < 0 || y < 0 || x >= self.w || y >= self.h { [0.0; 3] } else { self.px[(y * self.w + x) as usize] }
    }

    fn near(&self, x: f32, y: f32) -> [f32; 3] {
        self.get(x.round() as i32, y.round() as i32)
    }

    /// How well a picture fits at a place, from -1 to 1.
    fn fit(&self, look: &Look, x: i32, y: i32) -> f32 {
        self.fit_points(look, &look.points, look.length, x, y)
    }

    fn fit_points(&self, look: &Look, points: &[(i32, i32, [f32; 3])], length: f32, x: i32, y: i32) -> f32 {
        let reach = look.size as i32 / 2 + 1;
        if x < reach || y < reach || x + reach >= self.w || y + reach >= self.h {
            return -1.0;
        }
        let (mut sum, mut squares, mut both) = (0.0f32, 0.0f32, 0.0f32);
        for (dx, dy, colour) in points {
            let p = self.px[((y + dy) * self.w + x + dx) as usize];
            for c in 0..3 {
                sum += p[c];
                squares += p[c] * p[c];
                both += p[c] * colour[c];
            }
        }
        let n = (points.len() * 3) as f32;
        let spread = (squares - sum * sum / n).max(0.0);
        if spread < n * 60.0 { -1.0 } else { both / (spread.sqrt() * length) }
    }

    fn best_near(&self, looks: &[Look], x: f32, y: f32, reach: i32) -> (f32, i32, i32, usize) {
        let (x, y) = (x.round() as i32, y.round() as i32);
        // Every other place with a part of the points, then all of them around the best ones.
        let mut first: Vec<(f32, i32, i32, usize)> = vec![];
        for (i, look) in looks.iter().enumerate() {
            let places = (-reach..=reach).step_by(2).flat_map(|dy| (-reach..=reach).step_by(2).map(move |dx| (dx, dy)));
            first.extend(places.map(|(dx, dy)| (self.fit_points(look, &look.few, look.few_length, x + dx, y + dy), x + dx, y + dy, i)));
        }
        first.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut best = (-1.0, x, y, 0);
        for (rough, x, y, i) in first.into_iter().take(3) {
            if rough < 0.3 {
                break; // nothing alike: the exact number does not matter
            }
            for (dx, dy) in (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy))) {
                let score = self.fit(&looks[i], x + dx, y + dy);
                if score > best.0 {
                    best = (score, x + dx, y + dy, i);
                }
            }
        }
        best
    }
}

/// Where the game draws the grid in a window of this size, as measured at 2560x1440.
pub fn usual(w: u32, h: u32) -> Grid {
    let high = h as f32 / 1440.0;
    Grid { x: w as f32 / 2.0 - 0.4 * high, y: 217.86 * high, half: 69.28 * high }
}

/// Whether the console is open with its grid at this place. Looks only at Atziri's picture, so it takes no time.
pub fn there(image: &RgbImage, icons: &Icons, grid: Grid) -> bool {
    let Some(atziri) = icons.get(ATZIRI) else { return false };
    let (x, y) = grid.at(-1.0, 4.0);
    let (left, top, side) = ((x - grid.half).max(0.0), (y - grid.half).max(0.0), (grid.half * 2.0) as u32);
    let part = Picture::new(&imageops::crop_imm(image, left as u32, top as u32, side, side).to_image());
    let looks: Vec<Look> = (-2..=2).map(|n| Look::new(atziri, (grid.half * 0.86 * (1.0 + n as f32 * 0.03)).round() as usize)).collect();
    part.best_near(&looks, x - left.floor(), y - top.floor(), 2).0 > SURE
}

/// Looks for Atziri's picture, which every temple shows at the same cell, and lays the grid from there.
fn find_grid(image: &RgbImage, atziri: &RgbaImage) -> Option<Grid> {
    const COARSE: f32 = 20.0;
    let short = image.width().min(image.height()) as f32;
    let halves: Vec<f32> = std::iter::successors(Some(short * 0.028), |h| Some(h * 1.07)).take_while(|h| *h < short * 0.1).filter(|h| *h >= 14.0).collect();
    let mut found: Vec<(f32, f32, f32, f32)> = std::thread::scope(|scope| {
        let tasks: Vec<_> = halves
            .iter()
            .map(|half| {
                scope.spawn(move || {
                    let size = (half * 0.86).min(COARSE);
                    let shrink = size / (half * 0.86);
                    let (w, h) = ((image.width() as f32 * shrink) as u32, (image.height() as f32 * shrink) as u32);
                    let small = Picture::new(&imageops::resize(image, w.max(1), h.max(1), imageops::FilterType::Triangle));
                    let look = Look::new(atziri, size.round() as usize);
                    let mut best = vec![];
                    for y in 0..small.h {
                        for x in 0..small.w {
                            // The middle of the picture is light grey: most of the console is dark.
                            if light(small.px[(y * small.w + x) as usize]) < 45.0 {
                                continue;
                            }
                            let score = small.fit(&look, x, y);
                            if score > 0.55 {
                                best.push((score, (x as f32 + 0.5) / shrink, (y as f32 + 0.5) / shrink, *half));
                            }
                        }
                    }
                    best.sort_by(|a, b| b.0.total_cmp(&a.0));
                    best.truncate(4);
                    best
                })
            })
            .collect();
        tasks.into_iter().flat_map(|t| t.join().unwrap_or_default()).collect()
    });
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let full = Picture::new(image);
    let mut best: Option<(f32, Grid)> = None;
    for (_, x, y, half) in found.into_iter().take(6) {
        let looks: Vec<Look> = (-4..=4).map(|n| Look::new(atziri, (half * 0.86 * (1.0 + n as f32 * 0.02)).round() as usize)).collect();
        let (score, x, y, _) = full.best_near(&looks, x, y, (half * 0.08).ceil() as i32 + 1);
        if score < 0.62 {
            continue;
        }
        let (lines, grid) = lay(&full, x as f32, y as f32, half);
        if lines > 2.0 && best.is_none_or(|(b, _)| lines > b) {
            best = Some((lines, grid));
        }
    }
    best.map(|(_, grid)| grid)
}

/// The grid around Atziri's place whose lines fit the picture best, and how clearly they stand out from the gaps.
fn lay(picture: &Picture, x: f32, y: f32, half: f32) -> (f32, Grid) {
    let lines = |grid: Grid| {
        let (mut sum, mut n) = (0.0, 0.0f32);
        for cell in 0..CELLS {
            let (cx, cy) = grid.middle(cell);
            for (sx, sy) in [(1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                for i in 1..8 {
                    let (u, v) = (sx * i as f32 / 8.0 * grid.half, sy * (8 - i) as f32 / 8.0 * grid.half * FLAT);
                    let of = |r: f32| light(picture.near(cx + u * r, cy + v * r)).min(40.0);
                    sum += of(0.89) - of(1.0);
                    n += 1.0;
                }
            }
        }
        sum / n
    };
    let mut best = (f32::MIN, Grid::from_atziri(x, y, half));
    for part in -24..=24 {
        let half = half * (1.0 + part as f32 * 0.0025);
        for dy in -3..=3 {
            for dx in -3..=3 {
                let grid = Grid::from_atziri(x + dx as f32, y + dy as f32, half);
                let score = lines(grid);
                if score > best.0 {
                    best = (score, grid);
                }
            }
        }
    }
    best
}

enum Ground {
    Empty,
    Path(u8),
    Other,
}

/// What lies on a cell without a picture: dark stone, or a path with some of its sides open.
fn ground(picture: &Picture, (x, y): (f32, f32), half: f32) -> Ground {
    let mut sum = [0.0; 3];
    let mut n = 0.0;
    let reach = (half * 0.24) as i32;
    for dy in -reach..=reach {
        for dx in -reach..=reach {
            let p = picture.near(x + dx as f32, y + dy as f32);
            (0..3).for_each(|c| sum[c] += p[c]);
            n += 1.0;
        }
    }
    let mean = sum.map(|v| v / n);
    if light(mean) > 75.0 {
        return Ground::Other;
    }
    if light(mean) < 24.0 && mean[0] < mean[2] + 7.0 {
        return Ground::Empty;
    }
    // A closed side has a golden wall across it, an open one only rails along the way.
    let (mut exits, mut rails) = (0u8, 0);
    for (bit, sx, sy) in [(1, 1.0, -1.0), (2, 1.0, 1.0), (4, -1.0, 1.0), (8, -1.0, -1.0)] {
        let mut wall = 0;
        for step in 0..26 {
            let d = 0.2 + step as f32 * 0.011;
            let across = (-4..=4).filter(|t| golden(picture.near(x + sx * (d + *t as f32 * 0.02) * half, y + sy * (d - *t as f32 * 0.02) * half * FLAT))).count();
            wall = wall.max(across);
        }
        if wall < 6 {
            exits |= bit;
            // Golden rails run along both sides of an open way, or end at the corner before it.
            for side in [-1.0, 1.0] {
                rails += u32::from(
                    (8..30).any(|t| golden(picture.near(x + sx * (0.3 + side * t as f32 * 0.01) * half, y + sy * (0.3 - side * t as f32 * 0.01) * half * FLAT))),
                );
            }
        }
    }
    if exits != 0 && rails >= exits.count_ones().max(2) { Ground::Path(exits) } else { Ground::Other }
}

/// The Roman number beside a room's picture, yellow-green or, when a medallion raised the room, blue-green: nothing for tier 1.
fn tier(picture: &Picture, (x, y): (f32, f32), half: f32) -> u8 {
    let across = |part: i32| x + part as f32 * 0.01 * half;
    // How bright each column is between two heights, 0 where the colour is not that of a number.
    let peaks = |from: f32, to: f32| {
        let rows: Vec<f32> = (0..6).map(|n| y + half * (from + (to - from) * n as f32 / 5.0)).collect();
        let bright: Vec<f32> = (13..=48)
            .map(|part| {
                let p = rows.iter().map(|row| picture.near(across(part), *row)).fold([0.0; 3], |a, b| [a[0] + b[0] / 6.0, a[1] + b[1] / 6.0, a[2] + b[2] / 6.0]);
                if p[1] > 0.88 * p[0] && p[1] > 0.97 * p[2] { p[1] } else { 0.0 }
            })
            .collect();
        let top = bright.iter().copied().fold(0.0, f32::max);
        if top < 88.0 {
            return 0;
        }
        // A stroke begins where it gets bright and ends where the gap after it is clearly darker.
        let (mut count, mut high, mut low) = (0, 0.0f32, 0.0f32);
        let mut inside = false;
        for value in bright {
            if inside {
                high = high.max(value);
                if value < high * 0.74 {
                    inside = false;
                    low = value;
                }
            } else {
                low = low.min(value);
                if value > top * 0.62 && value > low * 1.3 {
                    inside = true;
                    high = value;
                    count += 1;
                }
            }
        }
        count
    };
    match (peaks(0.2, 0.26), peaks(0.24, 0.32), peaks(0.3, 0.35)) {
        (3.., _, 2) => 4,
        (_, 3, _) => 3,
        (_, 2, _) => 2,
        _ => 1,
    }
}

/// Reads a picture of the game with the Temple Console open. The whole picture is searched only when the console is not at its usual place.
pub fn read(image: &RgbImage, icons: &Icons) -> Result<Seen, String> {
    read_again(image, icons, Some(usual(image.width(), image.height())))
}

/// The same, much faster while the grid is still where it was. Atziri's picture tells that.
pub fn read_again(image: &RgbImage, icons: &Icons, before: Option<Grid>) -> Result<Seen, String> {
    let atziri = icons.get(ATZIRI).ok_or("The pictures of the rooms are missing. They are fetched once, which needs the internet.")?;
    let same = before.filter(|grid| there(image, icons, *grid));
    let grid =
        same.or_else(|| find_grid(image, atziri)).ok_or("There is no Temple Console in this picture. Open it in the game, with Atziri's corner of the grid in view.")?;
    let picture = Picture::new(image);
    let looks: Vec<(Room, Vec<Look>)> = KINDS
        .iter()
        .filter_map(|k| Some((k.room, ICON.iter().map(|f| Look::new(icons.get(k.icon)?, (grid.half * f).round() as usize).into()).collect::<Option<Vec<_>>>()?)))
        .collect();
    let room_at = |x: f32, y: f32, reach: i32| {
        let mut fits: Vec<(f32, Room)> = looks.iter().map(|(room, looks)| (picture.best_near(looks, x, y, reach).0, *room)).collect();
        fits.sort_by(|a, b| b.0.total_cmp(&a.0));
        fits
    };
    let reach = (grid.half * 0.06).ceil() as i32;
    let cells: Vec<Option<Result<Tile, ()>>> = parallel(CELLS, |cell| {
        let (x, y) = grid.middle(cell);
        let ground = ground(&picture, (x, y), grid.half);
        if matches!(ground, Ground::Empty) {
            return None;
        }
        let fits = room_at(x, y, reach);
        if fits.first().is_some_and(|best| best.0 > SURE) && fits[0].0 - fits.get(1).map_or(0.0, |f| f.0) > AHEAD {
            let mut tile = Tile::new(fits[0].1);
            tile.tier = tier(&picture, (x, y), grid.half).clamp(tile.room.lowest(), tile.room.kind().tiers.len() as u8);
            return Some(Ok(tile));
        }
        Some(match ground {
            Ground::Path(exits) => Ok(Tile::path(exits)),
            _ => Err(()),
        })
    });
    let mut board = Board([None; CELLS]);
    let mut unsure = vec![];
    for (cell, seen) in cells.into_iter().enumerate() {
        match seen {
            Some(Ok(tile)) => board.0[cell] = Some(tile),
            Some(Err(())) => unsure.push(cell),
            None => {}
        }
    }
    if unsure.len() > CELLS / 3 {
        return Err("Most of the grid could not be read. Move the mouse and other windows off it and try again.".into());
    }
    if board.0[ENTRY].is_none() {
        board.0[ENTRY] = Some(Tile::path(ALL_SIDES));
        unsure.retain(|c| *c != ENTRY);
    }
    let (hand, cards) = hand(&picture, grid, &looks).into_iter().unzip();
    let medals = medals(&picture, grid, icons);
    Ok(Seen { grid, board, unsure, hand, cards, medals })
}

/// The medallions at the right edge of the game: two columns of three, filled from the right one.
/// Measured on two pictures of the game at 2560x1440, in halves of a cell.
fn medals(picture: &Picture, grid: Grid, icons: &Icons) -> Vec<(Medallion, (f32, f32))> {
    const SIZES: [f32; 5] = [1.66, 1.72, 1.78, 1.84, 1.9];
    let sized = |name: &str, sizes: &[f32]| sizes.iter().map(|f| Look::new(icons.get(name)?, (grid.half * f).round() as usize).into()).collect::<Option<Vec<_>>>();
    let looks: Vec<(Medallion, Vec<Look>)> = MEDALLIONS.iter().filter_map(|m| Some((m.0, sized(m.3, &SIZES)?))).collect();
    let rooms: Vec<(Room, Vec<Look>)> = KINDS.iter().filter(|k| !k.icon.is_empty()).filter_map(|k| Some((k.room, sized(k.icon, &ICON)?))).collect();
    let reach = (grid.half * 0.1).ceil() as i32;
    let best = |looks: &[Look], x: f32, y: f32| picture.best_near(looks, x, y, reach).0;
    let found = parallel(6, |n| {
        let (row, column) = ((n % 3) as f32, (n / 3) as f32);
        let (x, y) = (picture.w as f32 - (1.155 + 2.093 * column) * grid.half, grid.y + (7.566 + 2.0786 * row) * grid.half);
        let mut fits: Vec<(f32, Medallion)> = looks.iter().map(|(medal, looks)| (best(looks, x, y), *medal)).collect();
        fits.sort_by(|a, b| b.0.total_cmp(&a.0));
        let (score, medal) = *fits.first()?;
        if score < SURE {
            return None;
        }
        let Medallion::Add(_) = medal else { return Some((medal, (x, y))) };
        // The room is drawn inside the frame, above the foot.
        let mut inside: Vec<(f32, Room)> = rooms.iter().map(|(room, looks)| (best(looks, x, y - 0.27 * grid.half), *room)).collect();
        inside.sort_by(|a, b| b.0.total_cmp(&a.0));
        inside.first().filter(|r| r.0 > 0.5).map(|r| (Medallion::Add(r.1), (x, y)))
    });
    found.into_iter().flatten().collect()
}

/// The cards stand in a column left of the grid, a little below the height of its middle, drawn as large as the rooms.
/// Measured on a picture of the game with six cards: 144 pixels apart where a cell is 138.5 wide.
fn hand(picture: &Picture, grid: Grid, looks: &[(Room, Vec<Look>)]) -> Vec<(Option<Tile>, (f32, f32))> {
    let middle = grid.y + (8.0 * FLAT + 0.08) * grid.half;
    let right = grid.x - 9.75 * grid.half;
    let (from, step, reach) = (grid.half * 0.55, grid.half * 0.06, (grid.half * 0.1).ceil() as i32);
    if right < from {
        return vec![];
    }
    let height = |i: i32| middle + i as f32 * 1.0386 * grid.half;
    // The frame shows where a card is, also when nothing but paths is left. It fits at a few places side by side: the card is in the middle of them.
    let found = parallel(23, |n| {
        let i = n as i32 - 11;
        let mut frames: Vec<(f32, f32)> = vec![];
        for x in (0..=((right - from) / step) as i32).map(|n| from + n as f32 * step).filter(|x| framed(picture, *x, height(i), grid.half)) {
            match frames.last_mut() {
                Some(last) if x - last.1 < step * 1.5 => last.1 = x,
                _ => frames.push((x, x)),
            }
        }
        let cards = frames.into_iter().filter(|(a, b)| b - a < grid.half).filter_map(|(a, b)| {
            let x = (a + b) / 2.0;
            let fits = looks.iter().map(|(_, looks)| picture.best_near(looks, x, height(i), reach));
            let best = fits.max_by(|a, b| a.0.total_cmp(&b.0))?;
            if best.0 > SURE {
                return Some((best.0, best.1, i));
            }
            // Less than any room, so that a room tells the column when there is one. The edges of the game's panels look like a part of a frame, never like all of it.
            (frame(picture, x, height(i), grid.half) == FRAME && matches!(ground(picture, (x, height(i)), grid.half), Ground::Path(_))).then_some((
                0.0,
                x.round() as i32,
                i,
            ))
        });
        cards.max_by(|a, b| a.0.total_cmp(&b.0))
    });
    let Some(best) = found.into_iter().flatten().max_by(|a, b| a.0.total_cmp(&b.0)) else { return vec![] };
    // Cards stand two steps apart and in one column.
    (-11..=11)
        .filter(|i| (i - best.2) % 2 == 0)
        .filter_map(|i| {
            let again = looks.iter().map(|(room, looks)| (picture.best_near(looks, best.1 as f32, height(i), reach).0, *room)).max_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, room)) = again.filter(|a| a.0 > SURE) {
                return Some((Some(Tile::new(room)), i));
            }
            match ground(picture, (best.1 as f32, height(i)), grid.half) {
                Ground::Path(exits) if framed(picture, best.1 as f32, height(i), grid.half) => Some((Some(Tile::path(exits)), i)),
                Ground::Other => framed(picture, best.1 as f32, height(i), grid.half).then_some((None, i)),
                _ => None,
            }
        })
        .map(|(tile, i)| (tile, (best.1 as f32, height(i))))
        .collect()
}

/// Places of a card's golden frame that are looked at.
const FRAME: usize = 20;

/// Whether the golden frame of a card is around this place, as far as the mouse and effects let it be seen.
fn framed(picture: &Picture, x: f32, y: f32, half: f32) -> bool {
    frame(picture, x, y, half) >= 12
}

/// How much of a card's golden frame is around this place, at most `FRAME`.
fn frame(picture: &Picture, x: f32, y: f32, half: f32) -> usize {
    let mut golds = 0;
    for (sx, sy) in [(1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)] {
        for i in 2..7 {
            let (u, v) = (sx * i as f32 / 8.0, sy * (8 - i) as f32 / 8.0 * FLAT);
            golds += usize::from((16..26).any(|r| golden(picture.near(x + u * half * r as f32 * 0.05, y + v * half * r as f32 * 0.05))));
        }
    }
    golds
}
