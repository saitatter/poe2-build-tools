// SPDX-License-Identifier: AGPL-3.0-only
//! Reads a Temple Console that the test draws itself, so no picture of the game is needed.
use exilekit::temple::{
    Board, Room, Tile, cell_by_name,
    medal::Medallion,
    sight::{Icons, icon_names, read, read_again, there, usual},
};
use image::{Rgb, RgbImage, Rgba, RgbaImage, imageops};
use serde_json::json;

const GOLD: [u8; 3] = [125, 108, 62];
const FLOOR: [u8; 3] = [36, 29, 20];
const STONE: [u8; 3] = [9, 10, 10];
const INK: [u8; 3] = [190, 205, 150];

/// A blotchy picture of its own for every name.
fn icons() -> Icons {
    icon_names()
        .enumerate()
        .map(|(n, name)| {
            let mut seed = n as u32 * 7919 + 17;
            let mut small = RgbaImage::new(6, 6);
            for p in small.pixels_mut() {
                let mut next = || {
                    seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    (60 + (seed >> 16) % 190) as u8
                };
                *p = Rgba([next(), next(), next(), 255]);
            }
            let mut icon = imageops::resize(&small, 60, 60, imageops::FilterType::Triangle);
            for (x, y, p) in icon.enumerate_pixels_mut() {
                let (dx, dy) = (x as f32 - 29.5, y as f32 - 29.5);
                p.0[3] = if dx * dx + dy * dy < 27.0 * 27.0 { 255 } else { 0 };
            }
            (name, icon)
        })
        .collect()
}

struct Canvas {
    image: RgbImage,
    half: f32,
    /// The size of a room's picture beside `half`.
    icon: f32,
}

impl Canvas {
    fn fill(&mut self, middle: (f32, f32), radius: f32, colour: [u8; 3]) {
        let (rx, ry) = (radius * self.half, radius * self.half * 6.0 / 7.0);
        for y in (middle.1 - ry) as i32..=(middle.1 + ry) as i32 {
            for x in (middle.0 - rx) as i32..=(middle.0 + rx) as i32 {
                if (x as f32 - middle.0).abs() / rx + (y as f32 - middle.1).abs() / ry <= 1.0 {
                    self.put(x, y, colour);
                }
            }
        }
    }

    fn put(&mut self, x: i32, y: i32, colour: [u8; 3]) {
        if x >= 0 && y >= 0 && (x as u32) < self.image.width() && (y as u32) < self.image.height() {
            self.image.put_pixel(x as u32, y as u32, Rgb(colour));
        }
    }

    fn tile(&mut self, middle: (f32, f32), tile: Tile, icons: &Icons) {
        self.fill(middle, 0.89, GOLD);
        self.fill(middle, 0.8, FLOOR);
        if tile.room == Room::Path {
            // A smaller square with walls, opened towards every exit.
            self.fill(middle, 0.89, STONE);
            self.fill(middle, 0.7, GOLD);
            self.fill(middle, 0.6, FLOOR);
            for (bit, sx, sy) in [(1, 1.0, -1.0), (2, 1.0, 1.0), (4, -1.0, 1.0), (8, -1.0, -1.0)] {
                if tile.exits & bit != 0 {
                    for n in 20..33 {
                        let d = n as f32 * 0.01 * self.half;
                        self.fill((middle.0 + sx * d, middle.1 + sy * d * 6.0 / 7.0), 0.24, FLOOR);
                    }
                }
            }
            return;
        }
        let icon = &icons[tile.room.kind().icon];
        let size = (self.half * self.icon).round() as u32;
        let icon = imageops::resize(icon, size, size, imageops::FilterType::Triangle);
        for (x, y, p) in icon.enumerate_pixels().filter(|(_, _, p)| p.0[3] > 128) {
            self.put((middle.0 - size as f32 / 2.0) as i32 + x as i32, (middle.1 - size as f32 / 2.0) as i32 + y as i32, [p.0[0], p.0[1], p.0[2]]);
        }
        for n in 0..if tile.tier > 1 { i32::from(tile.tier) } else { 0 } {
            for y in (0.18 * self.half) as i32..(0.37 * self.half) as i32 {
                for x in 0..(0.045 * self.half).ceil() as i32 {
                    self.put((middle.0 + (0.19 + 0.1 * n as f32) * self.half) as i32 + x, middle.1 as i32 + y, INK);
                }
            }
        }
    }
}

fn console(half: f32, size: (u32, u32), board: &Board, hand: &[Tile], icons: &Icons) -> RgbImage {
    let mut canvas = Canvas { image: RgbImage::from_pixel(size.0, size.1, Rgb([4, 4, 4])), half, icon: 0.86 };
    let (left, top) = (size.0 as f32 * 0.55, half * 2.0);
    let at = |row: f32, column: f32| (left + (column - row) * half, top + (column + row) * half * 6.0 / 7.0);
    for cell in 0..81 {
        let middle = at((cell / 9) as f32, (cell % 9) as f32);
        match board[cell] {
            Some(tile) => canvas.tile(middle, tile, icons),
            None => {
                canvas.fill(middle, 0.89, [20, 27, 27]);
                canvas.fill(middle, 0.86, STONE);
            }
        }
    }
    let atziri = at(-1.0, 4.0);
    canvas.fill(atziri, 0.89, GOLD);
    canvas.fill(atziri, 0.8, FLOOR);
    let icon = imageops::resize(&icons["Atziri"], (half * 0.86) as u32, (half * 0.86) as u32, imageops::FilterType::Triangle);
    for (x, y, p) in icon.enumerate_pixels().filter(|(_, _, p)| p.0[3] > 128) {
        canvas.put((atziri.0 - icon.width() as f32 / 2.0) as i32 + x as i32, (atziri.1 - icon.height() as f32 / 2.0) as i32 + y as i32, [p.0[0], p.0[1], p.0[2]]);
    }
    canvas.icon = 0.78; // the game draws some cards smaller than the same room on the grid
    for (n, card) in hand.iter().enumerate() {
        let y = at(4.0, 4.0).1 + ((2.0 * n as f32 - hand.len() as f32 + 1.0) * 1.0386 + 0.08) * half;
        let middle = (left - 11.0 * half, y);
        canvas.fill(middle, 1.12, GOLD);
        canvas.fill(middle, 1.02, FLOOR);
        canvas.tile(middle, *card, icons);
    }
    canvas.image
}

fn temple() -> Board {
    Board::from_json(&json!({
        "E9": "path", "E8": "path 13", "E7": "path 15", "D7": {"room": "smithy", "tier": 2}, "F7": {"room": "alchemy", "tier": 3},
        "E6": "path 5", "E5": "garrison", "D9": "generator", "A1": "currency", "G2": "architect", "G7": "thaumaturge",
    }))
    .unwrap()
}

#[test]
fn the_console_is_read_at_several_sizes() {
    let icons = icons();
    let hand = [Tile::new(Room::Vault), Tile::path(5), Tile::new(Room::Smithy), Tile::path(11), Tile::new(Room::Golem), Tile::new(Room::Garrison)];
    for (half, size) in [(50.0, (1280, 1000)), (67.0, (1920, 1200))] {
        let seen = read(&console(half, size, &temple(), &hand, &icons), &icons).unwrap();
        assert!((seen.grid.half - half).abs() < 0.3, "{:?}", seen.grid);
        assert_eq!(seen.unsure, Vec::<usize>::new());
        assert_eq!(seen.board.to_json(), temple().to_json());
        assert_eq!(seen.hand, hand.map(Some), "at {half}");
    }
}

#[test]
fn the_last_cards_are_read_and_none_is_made_up() {
    let icons = icons();
    for hand in [vec![Tile::new(Room::Generator), Tile::path(14)], vec![Tile::path(14)], vec![Tile::path(5), Tile::path(11)], vec![]] {
        let seen = read(&console(67.0, (1920, 1200), &temple(), &hand, &icons), &icons).unwrap();
        assert_eq!(seen.hand.into_iter().flatten().collect::<Vec<_>>(), hand);
    }
}

#[test]
fn a_covered_cell_is_named_instead_of_guessed() {
    let icons = icons();
    let mut picture = console(50.0, (1280, 1000), &temple(), &[], &icons);
    let cell = cell_by_name("D7").unwrap();
    let (x, y) = read(&picture, &icons).unwrap().grid.middle(cell);
    for dy in -30..30 {
        for dx in -40..40 {
            picture.put_pixel((x as i32 + dx) as u32, (y as i32 + dy) as u32, Rgb([220, 220, 220]));
        }
    }
    let seen = read(&picture, &icons).unwrap();
    assert!(seen.unsure.contains(&cell));
    assert_eq!(seen.board[cell], None);
}

#[test]
fn a_picture_without_the_console_says_so() {
    let icons = icons();
    assert!(read(&RgbImage::from_pixel(800, 600, Rgb([30, 30, 30])), &icons).unwrap_err().contains("no Temple Console"));
    assert!(read(&RgbImage::new(800, 600), &Icons::new()).unwrap_err().contains("missing"));
}

#[test]
fn the_medallions_at_the_right_edge_are_read() {
    let icons = icons();
    let half = 67.0;
    let mut picture = console(half, (1920, 1200), &temple(), &[Tile::new(Room::Vault)], &icons);
    let grid = read(&picture, &icons).unwrap().grid;
    let medals = [Medallion::Add(Room::Golem), Medallion::Tier, Medallion::Keep];
    for (n, medal) in medals.iter().enumerate() {
        let (x, y) = (1920.0 - 1.155 * half, grid.y + (7.566 + 2.0786 * n as f32) * half);
        let mut draw = |name: &str, size: f32, y: f32| {
            let size = (size * half).round() as u32;
            for (dx, dy, p) in imageops::resize(&icons[name], size, size, imageops::FilterType::Triangle).enumerate_pixels().filter(|(_, _, p)| p.0[3] > 128) {
                picture.put_pixel((x - size as f32 / 2.0) as u32 + dx, (y - size as f32 / 2.0) as u32 + dy, Rgb([p.0[0], p.0[1], p.0[2]]));
            }
        };
        draw(medal.icon(), 1.78, y);
        if let Medallion::Add(room) = medal {
            draw(room.kind().icon, 0.86, y - 0.27 * half);
        }
    }
    let seen = read(&picture, &icons).unwrap();
    assert_eq!(seen.medals.iter().map(|m| m.0).collect::<Vec<_>>(), medals);
    // looked at again where the grid was, it says the same
    assert!(there(&picture, &icons, seen.grid) && !there(&picture, &icons, usual(1920, 1200)));
    let again = read_again(&picture, &icons, Some(seen.grid)).unwrap();
    assert_eq!((again.board, again.hand, again.medals, again.cards), (seen.board, seen.hand, seen.medals, seen.cards));
}
