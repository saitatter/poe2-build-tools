// SPDX-License-Identifier: AGPL-3.0-only
//! Collecting a tab by hand: the user copies, this only reads. Nothing is sent to the game.
use crate::{
    items::is_item,
    stash_grid::{self, BoxFound, Grid},
};
use image::RgbImage;
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
};

const SIZE: usize = 12;

pub struct Collector {
    pub path: PathBuf,
    pub screen: (u32, u32),
    pub picture_path: PathBuf,
    pub items: Vec<(usize, usize, usize, usize, String)>,
    pub grid: Option<Grid>,
    pub boxes: Vec<BoxFound>,
    points: HashMap<String, (usize, usize)>,
}

impl Collector {
    pub fn new(path: &Path, screen: (u32, u32)) -> io::Result<Self> {
        let picture_path = stash_grid::picture_beside(path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        for old in [path, picture_path.as_path()] {
            if old.exists() {
                let mut backup = old.as_os_str().to_os_string();
                backup.push(".old");
                fs::rename(old, PathBuf::from(backup))?;
            }
        }
        let collector = Collector { path: path.into(), screen, picture_path, items: vec![], grid: None, boxes: vec![], points: HashMap::new() };
        collector.write()?;
        Ok(collector)
    }

    pub fn take_image(&mut self, image: &RgbImage) -> Option<String> {
        if (image.width(), image.height()) != self.screen {
            return Some("that picture is not the whole screen: press PrintScreen, without cutting a part out".into());
        }
        if !stash_grid::stash_is_open(image) {
            return Some("the stash does not look open in that picture".into());
        }
        if !self.items.is_empty() {
            return Some("take the picture first: collect again to add one".into());
        }
        let grid = stash_grid::tab_grid(image, None);
        let occupied = stash_grid::occupied_cells(image, grid);
        self.boxes = stash_grid::boxes(image, grid, &occupied);
        self.grid = Some(grid);
        let _ = stash_grid::save_picture(image, grid, &self.picture_path);
        let _ = self.write();
        Some("picture taken: now hover each item and press Ctrl+C".into())
    }

    pub fn take_text(&mut self, raw: &str, at: (f64, f64)) -> Option<String> {
        let text = raw.replace("\r\n", "\n").trim().to_owned();
        if !is_item(&text) {
            return None;
        }
        match self.cell(at) {
            None => {
                if self.items.iter().any(|old| old.4 == text) {
                    return None;
                }
                let (r, c, h, w) = self.free(&text);
                self.items.push((r, c, h, w, text));
            }
            Some((row, col)) => {
                let mut bx = stash_grid::box_at(&self.boxes, row, col, &text);
                let mut covered = vec![];
                let mut kept_items = vec![];
                for item in self.items.drain(..) {
                    if item.0 <= row && row < item.0 + item.2 && item.1 <= col && col < item.1 + item.3 {
                        covered.push(item);
                    } else {
                        kept_items.push(item);
                    }
                }
                self.items = kept_items;
                for other in covered {
                    if other.4 != text {
                        if let Some(&(kr, kc)) = self.points.get(&other.4) {
                            self.items.push((kr, kc, 1, 1, other.4));
                        }
                        bx = (row, col, 1, 1);
                    }
                }
                self.points.insert(text.clone(), (row, col));
                self.items.push((bx.0, bx.1, bx.2, bx.3, text));
            }
        }
        let _ = self.write();
        Some(format!("{} items collected", self.items.len()))
    }

    pub fn cell(&self, at: (f64, f64)) -> Option<(usize, usize)> {
        let grid = self.grid?;
        let col = ((at.0 - grid.x) / grid.cell).floor() as i64;
        let row = ((at.1 - grid.y) / grid.cell).floor() as i64;
        if row >= 0 && (row as usize) < grid.rows && col >= 0 && (col as usize) < grid.columns { Some((row as usize, col as usize)) } else { None }
    }

    fn free(&self, text: &str) -> (usize, usize, usize, usize) {
        let (height, width) = stash_grid::size_of(text).unwrap_or((1, 1));
        let mut taken = HashSet::new();
        for &(r, c, h, w, _) in &self.items {
            for i in 0..h {
                for j in 0..w {
                    taken.insert((r + i, c + j));
                }
            }
        }
        let mut row = 0usize;
        loop {
            for col in 0..=(SIZE.saturating_sub(width)) {
                let clash = (0..height).any(|i| (0..width).any(|j| taken.contains(&(row + i, col + j))));
                if !clash {
                    return (row, col, height, width);
                }
            }
            row += 1;
        }
    }

    pub fn write(&self) -> io::Result<()> {
        let body: String = self.items.iter().map(|(r, c, h, w, t)| format!("===== hand {r},{c} {h}x{w} =====\n{t}\n")).collect();
        fs::write(&self.path, body)
    }

    pub fn finish(self) -> bool {
        if !self.items.is_empty() {
            return true;
        }
        for path in [&self.path, &self.picture_path] {
            let mut backup = path.as_os_str().to_os_string();
            backup.push(".old");
            let backup = PathBuf::from(backup);
            if backup.exists() {
                let _ = fs::rename(backup, path);
            } else if path.exists() {
                let _ = fs::remove_file(path);
            }
        }
        false
    }
}
