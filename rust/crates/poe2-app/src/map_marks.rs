//! Expedition overlay over the game's map + background `Watch` tracker matching `poe2/app/map_marks.py`.
use crate::{
    overlay::{self, LayeredWindow, ScreenBox},
    price_tags::draw_bitmap_text,
};
use image::{RgbImage, Rgba, RgbaImage};
use poe2::expedition::{Point, SQUASH, Spot, apart, counter, follow::Follow, vision};
use std::collections::HashMap;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, Sender},
};
use std::time::{Duration, Instant};

/// Distance from the detonator inside which a marker is not counted as a placed explosive.
pub const START: f64 = 18.0;
/// Seconds between extra wall-view captures while walking.
pub const VIEW: f64 = 2.5;
/// Seconds between checking for newly placed explosives.
pub const COUNT: f64 = 1.5;
/// Seconds without seeing the map before auto-planning a new map.
pub const LATER: f64 = 4.0;
/// Seconds without seeing the game at all before turning off the overlay.
pub const TIRED: f64 = 1800.0;

#[derive(Debug, Clone)]
pub enum WatchNews {
    Found,
    Lost,
    NewMap(RgbImage),
    Placed { placed: Vec<Point>, left: Option<(usize, bool)>, latest: Vec<Point> },
    View { frame: RgbImage, shift: (i32, i32) },
    Blown,
    Tired,
}

#[derive(Debug, Clone)]
pub struct SeenMap {
    pub game_box: ScreenBox,
    pub shift: (i32, i32),
}

pub struct MapMarks {
    pub visible: bool,
    pub start: Point,
    pub chain: Vec<Spot>,
    pub radius: f64,
    pub placed: Vec<Point>,
    pub unseen: usize,
    pub first: usize,
    pub places: Vec<Point>,
    pub words: String,
    pub drawn: Option<(ScreenBox, Option<(i32, i32)>)>,
    pub window: Option<LayeredWindow>,
}

impl Default for MapMarks {
    fn default() -> Self {
        MapMarks {
            visible: false,
            start: (0.0, 0.0),
            chain: vec![],
            radius: 0.0,
            placed: vec![],
            unseen: 0,
            first: 1,
            places: vec![],
            words: String::new(),
            drawn: None,
            window: None,
        }
    }
}

impl MapMarks {
    pub fn with_overlay() -> Self {
        MapMarks { window: Some(LayeredWindow::new("map_marks")), ..Self::default() }
    }

    pub fn plan(&mut self, start: Point, chain: Vec<Spot>, radius: f64, placed: Vec<Point>, unseen: usize) {
        self.start = start;
        self.chain = chain;
        self.radius = radius;
        self.placed = placed;
        self.unseen = unseen;
        self.first = self.placed.len() + self.unseen + 1;
        let mut pts = Vec::with_capacity(1 + self.placed.len() + self.chain.len());
        if !self.chain.is_empty() || !self.placed.is_empty() {
            pts.push(self.start);
            pts.extend(self.placed.iter().copied());
            pts.extend(self.chain.iter().map(|s| s.at));
        }
        self.places = pts;
        self.words.clear();
        if self.places.is_empty() {
            self.hide();
        }
    }

    pub fn tell(&mut self, words: &str) {
        self.words = words.to_owned();
        if let Some(box_) = overlay::game() {
            self.visible = true;
            self.drawn = Some((box_, None));
            self.repaint(box_, None);
        }
    }

    pub fn hide(&mut self) {
        self.visible = false;
        self.drawn = None;
        if let Some(w) = &self.window {
            w.hide();
        }
    }

    pub fn follow(&mut self, seen: Option<SeenMap>) {
        let Some(seen) = seen else {
            if self.words.is_empty() {
                self.hide();
            } else if let Some(box_) = overlay::game() {
                self.visible = true;
                self.drawn = Some((box_, None));
                self.repaint(box_, None);
            }
            return;
        };
        if self.places.is_empty() && self.words.is_empty() {
            self.hide();
            return;
        }
        let next = Some((seen.game_box, Some(seen.shift)));
        if self.drawn == next && self.visible {
            return;
        }
        self.visible = true;
        self.drawn = next;
        self.repaint(seen.game_box, Some(seen.shift));
    }

    /// Map screenshot coordinates `(x, y)` into game-window pixel coordinates.
    pub fn on_game(&self, pt: Point, box_: ScreenBox, shift: (i32, i32)) -> (f64, f64) {
        let scale = f64::from(box_.h) / f64::from(vision::HEIGHT);
        ((pt.0 + f64::from(shift.0)) * scale, (pt.1 + f64::from(shift.1)) * scale)
    }

    /// Paint transparent RGBA Expedition overlay (placed grey chain, planned green chain, blast ellipses, numbered crosses, banner).
    pub fn paint(&self, box_: ScreenBox, shift: Option<(i32, i32)>) -> RgbaImage {
        let (w, h) = (box_.w.max(1) as u32, box_.h.max(1) as u32);
        let mut img = RgbaImage::from_pixel(w, h, Rgba([0, 0, 0, 0]));
        if let Some(shift) = shift
            && !self.places.is_empty()
        {
            let scale = f64::from(box_.h) / f64::from(vision::HEIGHT);
            let rx = (self.radius * scale).round() as i32;
            let ry = (self.radius * SQUASH * scale).round() as i32;
            let grey = Rgba([180, 185, 195, 200]);
            let green = Rgba([80, 235, 120, 225]);
            let gold = Rgba([217, 164, 65, 240]);

            // Placed chain (grey)
            let mut prev = self.on_game(self.start, box_, shift);
            for (idx, &p) in self.placed.iter().enumerate() {
                let cur = self.on_game(p, box_, shift);
                draw_line(&mut img, prev.0 as i32, prev.1 as i32, cur.0 as i32, cur.1 as i32, grey, true);
                draw_ellipse(&mut img, cur.0 as i32, cur.1 as i32, rx, ry, Rgba([180, 185, 195, 120]));
                draw_cross(&mut img, cur.0 as i32, cur.1 as i32, 6, grey);
                draw_bitmap_text(&mut img, cur.0 as i32 + 8, cur.1 as i32 - 8, &(idx + 1).to_string(), grey);
                prev = cur;
            }
            // Planned chain (green)
            for (idx, spot) in self.chain.iter().enumerate() {
                let cur = self.on_game(spot.at, box_, shift);
                draw_line(&mut img, prev.0 as i32, prev.1 as i32, cur.0 as i32, cur.1 as i32, green, false);
                draw_ellipse(&mut img, cur.0 as i32, cur.1 as i32, rx, ry, Rgba([80, 235, 120, 150]));
                draw_cross(&mut img, cur.0 as i32, cur.1 as i32, 7, green);
                draw_bitmap_text(&mut img, cur.0 as i32 + 8, cur.1 as i32 - 8, &(self.first + idx).to_string(), gold);
                prev = cur;
            }
        }
        if !self.words.is_empty() {
            let bw = (self.words.len() as i32 * 6 + 24).min(box_.w - 20).max(80);
            let x0 = (box_.w - bw) / 2;
            let y0 = 18;
            for py in y0..(y0 + 26).min(box_.h) {
                for px in x0..(x0 + bw).min(box_.w) {
                    img.put_pixel(px as u32, py as u32, Rgba([16, 18, 22, 230]));
                }
            }
            draw_bitmap_text(&mut img, x0 + 12, y0 + 9, &self.words, Rgba([217, 164, 65, 255]));
        }
        img
    }

    fn repaint(&self, box_: ScreenBox, shift: Option<(i32, i32)>) {
        if let Some(w) = &self.window {
            w.show(box_, self.paint(box_, shift), true);
        }
    }
}

/// Background map-tracking state machine (`poe2/app/map_marks.py::Watch`).
pub struct Watch {
    pub on: Arc<AtomicBool>,
    pub seen: Arc<Mutex<Option<SeenMap>>>,
    pub follow: Option<Follow>,
    pub asked: bool,
    pub auto_replace: bool,
    pub placed: Vec<Point>,
    pub start: Option<Point>,
    pub left: Option<(usize, bool)>,
    pub shift: Option<(i32, i32)>,
    pub missing_since: Option<Instant>,
    pub last_found: Instant,
    pub last_count: Instant,
    pub last_view: Instant,
    pub last_search: Instant,
    pub misses: u32,
    pub sent_new: bool,
    pub looks: HashMap<String, Vec<RgbaImage>>,
    tx: Sender<WatchNews>,
}

impl Watch {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        follow: Option<Follow>,
        asked: bool,
        auto_replace: bool,
        placed: Vec<Point>,
        start: Option<Point>,
        left: Option<(usize, bool)>,
        looks: HashMap<String, Vec<RgbaImage>>,
    ) -> (Self, Receiver<WatchNews>) {
        let (tx, rx) = mpsc::channel();
        let now = Instant::now();
        let watch = Watch {
            on: Arc::new(AtomicBool::new(true)),
            seen: Arc::new(Mutex::new(None)),
            follow,
            asked,
            auto_replace,
            placed,
            start,
            left,
            shift: None,
            missing_since: None,
            last_found: now,
            last_count: now - Duration::from_secs(60),
            last_view: now - Duration::from_secs(60),
            last_search: now - Duration::from_secs(60),
            misses: 0,
            sent_new: false,
            looks,
            tx,
        };
        (watch, rx)
    }

    /// Perform one synchronous observation step (used both by the background thread and offline unit tests).
    pub fn step(&mut self) {
        let Some(box_) = overlay::game() else {
            if let Ok(mut g) = self.seen.lock() {
                *g = None;
            }
            if self.last_found.elapsed().as_secs_f64() > TIRED {
                self.on.store(false, Ordering::Release);
                let _ = self.tx.send(WatchNews::Tired);
            }
            return;
        };

        if self.follow.is_some() {
            let found = self.track_existing(box_);
            if found {
                self.last_found = Instant::now();
                self.missing_since = None;
                self.count_step(box_);
                return;
            }
            if let Ok(mut g) = self.seen.lock() {
                *g = None;
            }
            if self.missing_since.is_none() {
                self.missing_since = Some(Instant::now());
                let _ = self.tx.send(WatchNews::Lost);
            }
            if !self.auto_replace {
                return;
            }
            if self.missing_since.is_some_and(|t| t.elapsed().as_secs_f64() < LATER) {
                return;
            }
        }

        // No current plan or map disappeared and auto-replace is allowed: look for a new map.
        self.look_for_new(box_);
    }

    fn track_existing(&mut self, box_: ScreenBox) -> bool {
        let full_pic = overlay::picture(box_);
        let Some(frame) = full_pic else { return false };
        let fitted = vision::fit_height(&frame);
        let found_shift = {
            let Some(follow) = self.follow.as_mut() else { return false };
            if let Some(prev) = self.shift { follow.near(&fitted, prev, 40, None, (0, 0)).or_else(|| follow.anywhere(&fitted)) } else { follow.anywhere(&fitted) }
        };
        let Some((shift, _, _)) = found_shift else {
            self.shift = None;
            return false;
        };
        let was_none = self.shift.is_none();
        self.shift = Some(shift);
        if let Ok(mut g) = self.seen.lock() {
            *g = Some(SeenMap { game_box: box_, shift });
        }
        if was_none {
            let _ = self.tx.send(WatchNews::Found);
        }
        if self.last_view.elapsed().as_secs_f64() >= VIEW {
            self.last_view = Instant::now();
            let _ = self.tx.send(WatchNews::View { frame: fitted, shift });
        }
        true
    }

    pub fn count_step(&mut self, box_: ScreenBox) {
        if self.last_count.elapsed().as_secs_f64() < COUNT {
            return;
        }
        let Some(shift) = self.shift else { return };
        self.last_count = Instant::now();
        let Some(frame) = overlay::picture(box_) else { return };
        let fitted = vision::fit_height(&frame);
        let left_now = counter::on_screen(&fitted).map(|(n, p)| (n as usize, p));
        let exp_looks = self.looks.get("explosive").cloned().unwrap_or_default();
        let mut seen_exp: Vec<Point> = vec![];
        if !exp_looks.is_empty() {
            let mut only = HashMap::new();
            only.insert("explosive".to_owned(), exp_looks);
            for (_, x, y, _) in vision::read(&fitted, &only) {
                let pt = (f64::from(x - shift.0), f64::from(y - shift.1));
                if self.start.is_none_or(|st| apart(pt, st) > START) {
                    seen_exp.push(pt);
                }
            }
        }
        let mut merged = self.placed.clone();
        let mut latest = vec![];
        for p in seen_exp {
            if merged.iter().all(|&old| apart(old, p) > 12.0) {
                merged.push(p);
                latest.push(p);
            }
        }
        let changed_left = left_now.is_some() && left_now != self.left;
        if !latest.is_empty() || changed_left {
            if let Some((_, false)) = left_now {
                merged.clear();
                latest.clear();
            }
            self.placed = merged.clone();
            if left_now.is_some() {
                self.left = left_now;
            }
            let _ = self.tx.send(WatchNews::Placed { placed: merged, left: left_now, latest });
        }
    }

    fn look_for_new(&mut self, box_: ScreenBox) {
        if self.sent_new {
            return;
        }
        let wait_secs = (1.0 * 2.0_f64.powi(self.misses.min(4) as i32)).min(16.0);
        if self.last_search.elapsed().as_secs_f64() < wait_secs {
            return;
        }
        self.last_search = Instant::now();
        let Some(frame) = overlay::picture(box_) else { return };
        let fitted = vision::fit_height(&frame);
        let det_looks = self.looks.get("detonator").map(Vec::as_slice).unwrap_or(&[]);
        let found = vision::read(&fitted, &self.looks);
        let (det, _) = vision::detonator(&fitted, &found, det_looks);
        if det.is_some() && found.len() >= 2 {
            self.sent_new = true;
            let _ = self.tx.send(WatchNews::NewMap(fitted));
        } else {
            self.misses = self.misses.saturating_add(1);
        }
    }

    /// Spawn the background loop thread until `self.on` is cleared.
    pub fn spawn(mut self) -> Arc<AtomicBool> {
        let flag = self.on.clone();
        let _ = std::thread::Builder::new().name("expedition-watch".into()).spawn(move || {
            while self.on.load(Ordering::Acquire) {
                self.step();
                std::thread::sleep(Duration::from_millis(80));
            }
        });
        flag
    }
}

fn draw_line(img: &mut RgbaImage, x0: i32, y0: i32, x1: i32, y1: i32, color: Rgba<u8>, dashed: bool) {
    let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
    for i in 0..=steps {
        if dashed && (i / 6) % 2 == 1 {
            continue;
        }
        let t = f64::from(i) / f64::from(steps);
        let x = (f64::from(x0) + f64::from(x1 - x0) * t).round() as i32;
        let y = (f64::from(y0) + f64::from(y1 - y0) * t).round() as i32;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (px, py) = (x + dx, y + dy);
                if px >= 0 && py >= 0 && (px as u32) < img.width() && (py as u32) < img.height() {
                    img.put_pixel(px as u32, py as u32, color);
                }
            }
        }
    }
}

fn draw_ellipse(img: &mut RgbaImage, cx: i32, cy: i32, rx: i32, ry: i32, color: Rgba<u8>) {
    if rx <= 1 || ry <= 1 {
        return;
    }
    let steps = ((rx + ry) * 4).max(32);
    for i in 0..steps {
        let a = std::f64::consts::TAU * f64::from(i) / f64::from(steps);
        let x = cx + (f64::from(rx) * a.cos()).round() as i32;
        let y = cy + (f64::from(ry) * a.sin()).round() as i32;
        if x >= 0 && y >= 0 && (x as u32) < img.width() && (y as u32) < img.height() {
            img.put_pixel(x as u32, y as u32, color);
        }
    }
}

fn draw_cross(img: &mut RgbaImage, cx: i32, cy: i32, size: i32, color: Rgba<u8>) {
    for d in -size..=size {
        for (px, py) in [(cx + d, cy), (cx, cy + d)] {
            if px >= 0 && py >= 0 && (px as u32) < img.width() && (py as u32) < img.height() {
                img.put_pixel(px as u32, py as u32, color);
            }
        }
    }
}
