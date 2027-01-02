// SPDX-License-Identifier: AGPL-3.0-only
//! Expedition overlay over the game's map + background `Watch` tracker.
use crate::{
    canvas2d::{Canvas2D, measure_text},
    overlay::{self, LayeredWindow, ScreenBox},
};
use exilekit::expedition::{
    Point, SQUASH, Spot, apart, counter,
    follow::{self, Finder, Follow, Rect},
    vision,
};
use image::{RgbImage, RgbaImage};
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
/// Looks in a row without the map before the marks are hidden.
pub const BLINKS: u32 = 2;
/// Seconds that they stay when some icons are still seen: an effect covers the others while the map stays open.
pub const BLINK: f64 = 1.2;
/// So many icons are seen by chance where there is no map: 0 to 2 of 12 at a hundred places of a picture without one.
const CHANCE: usize = 2;
/// Seconds after the map was closed in which it is looked for more often.
const SOON: f64 = 10.0;
/// The map shows other walls after it moved this far.
const WALKED: i32 = 40;
/// Times that explosives are looked for after the counter changed: the newest one can be covered at first.
const RECOUNT: u32 = 3;
/// Seconds after which all icons are read although no detonator was seen.
const SELDOM: f64 = 60.0;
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
    /// The plan drawn for a game of this height, and its corner on the map.
    picture: Option<(i32, (i32, i32), RgbaImage)>,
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
            picture: None,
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
        self.picture = None;
        self.drawn = None; // the next look draws the new plan, also when the map has not moved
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
                if !self.visible || self.drawn != Some((box_, None)) {
                    self.visible = true;
                    self.drawn = Some((box_, None));
                    self.repaint(box_, None);
                }
            } else {
                self.hide();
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

    /// The whole overlay: what `repaint` shows, in the window of the game.
    pub fn paint(&mut self, box_: ScreenBox, shift: Option<(i32, i32)>) -> RgbaImage {
        let (w, h) = (box_.w.max(1) as u32, box_.h.max(1) as u32);
        let mut c = Canvas2D::new(w, h);
        let scale = (f64::from(box_.h) / f64::from(vision::HEIGHT)) as f32;
        if !self.words.is_empty() {
            let font_sz = (20.0 * scale).round().max(11.0);
            let (tw, _) = measure_text(&self.words, font_sz, false);
            let bw = tw + (40.0 * scale).round();
            let bh = (44.0 * scale).round();
            let x0 = (w as f32 - bw) / 2.0;
            let y0 = (90.0 * scale).round();
            c.fill_rect(x0, y0, bw, bh, [16, 14, 12, 220]);
            c.draw_text(&self.words, x0 + bw / 2.0, y0 + bh / 2.0, font_sz, [0xff, 0xd0, 0x50, 255], None, true, false);
        }
        let mut out = c.into_rgba();
        if let Some((part, plan)) = shift.and_then(|shift| self.plan_part(box_, shift)) {
            image::imageops::overlay(&mut out, &plan, i64::from(part.x), i64::from(part.y));
        }
        out
    }

    /// The part of the plan that is inside the window of the game, and where it is there. The plan is drawn once and then only moved.
    fn plan_part(&mut self, box_: ScreenBox, shift: (i32, i32)) -> Option<(ScreenBox, RgbaImage)> {
        if self.places.len() < 2 {
            return None;
        }
        if self.picture.as_ref().is_none_or(|(high, ..)| *high != box_.h) {
            let (corner, picture) = self.paint_plan(f64::from(box_.h) / f64::from(vision::HEIGHT));
            self.picture = Some((box_.h, corner, picture));
        }
        let (_, corner, picture) = self.picture.as_ref()?;
        let moved = self.on_game((0.0, 0.0), box_, shift);
        let (x, y) = (moved.0.round() as i32 + corner.0, moved.1.round() as i32 + corner.1);
        let (left, top) = (x.max(0), y.max(0));
        let (right, bottom) = ((x + picture.width() as i32).min(box_.w), (y + picture.height() as i32).min(box_.h));
        if right <= left || bottom <= top {
            return None;
        }
        let part = ScreenBox::new(left, top, right - left, bottom - top);
        let cut = image::imageops::crop_imm(picture, (left - x) as u32, (top - y) as u32, part.w as u32, part.h as u32).to_image();
        Some((part, cut))
    }

    /// The plan at this scale, and where its top left corner is on the map.
    fn paint_plan(&self, scale: f64) -> ((i32, i32), RgbaImage) {
        let room = (self.radius.max(40.0) * scale).ceil() + 4.0;
        let edge = |of: fn(&Point) -> f64, pick: fn(f64, f64) -> f64| self.places.iter().map(of).reduce(pick).unwrap_or(0.0) * scale;
        let (left, top) = (edge(|p| p.0, f64::min).floor() - room, edge(|p| p.1, f64::min).floor() - room);
        let (right, bottom) = (edge(|p| p.0, f64::max).ceil() + room, edge(|p| p.1, f64::max).ceil() + room);
        let points: Vec<(f32, f32)> = self.places.iter().map(|p| ((p.0 * scale - left) as f32, (p.1 * scale - top) as f32)).collect();
        let mut c = Canvas2D::new((right - left) as u32, (bottom - top) as u32);
        let scale = scale as f32;
        let lie = self.first.saturating_sub(1 + self.unseen).min(points.len().saturating_sub(1));

        // Planned polyline (#00ff60 alpha 120, width 2*scale)
        if points.len() > lie + 1 {
            c.stroke_polyline(&points[lie..], (2.0 * scale).max(1.0), [0x00, 0xff, 0x60, 120], None);
        }
        // Placed polyline (#c8c8c8 alpha 210, dashed, width 2*scale)
        if lie >= 1 {
            let dash = [8.0 * scale, 5.0 * scale];
            c.stroke_polyline(&points[..=lie], (2.0 * scale).max(1.0), [0xc8, 0xc8, 0xc8, 210], Some(&dash));
        }

        let rx = (self.radius as f32) * scale;
        let ry = (self.radius as f32) * (SQUASH as f32) * scale;
        let font_sz = (17.0 * scale).round().max(9.0);
        let arm = 6.0 * scale;

        for (idx, &(ax, ay)) in points[1..].iter().enumerate() {
            let raw_n = idx + 1;
            let known = raw_n > lie || self.unseen == 0;
            let n = raw_n + if raw_n > lie { self.unseen } else { 0 };
            let rgb = if n < self.first {
                [0xc8, 0xc8, 0xc8] // LAID
            } else if n == self.first {
                [0xff, 0xd0, 0x50] // FIRST
            } else {
                [0x00, 0xff, 0x60] // NEXT
            };
            // Blast ellipse (alpha 90, 1px)
            c.stroke_ellipse(ax, ay, rx, ry, 1.0, [rgb[0], rgb[1], rgb[2], 90]);
            // Center cross: 4*scale black outline underneath 2*scale colored cross
            c.stroke_line(ax - arm, ay, ax + arm, ay, (4.0 * scale).max(2.0), [0, 0, 0, 200], None);
            c.stroke_line(ax, ay - arm, ax, ay + arm, (4.0 * scale).max(2.0), [0, 0, 0, 200], None);
            c.stroke_line(ax - arm, ay, ax + arm, ay, (2.0 * scale).max(1.0), [rgb[0], rgb[1], rgb[2], 255], None);
            c.stroke_line(ax, ay - arm, ax, ay + arm, (2.0 * scale).max(1.0), [rgb[0], rgb[1], rgb[2], 255], None);
            if known {
                c.draw_text(
                    &n.to_string(),
                    ax + 7.0 * scale,
                    ay - 6.0 * scale,
                    font_sz,
                    [rgb[0], rgb[1], rgb[2], 255],
                    Some(([0, 0, 0, 220], (2.0 * scale).max(1.5))),
                    false,
                    false,
                );
            }
        }
        ((left as i32, top as i32), c.into_rgba())
    }

    fn repaint(&mut self, box_: ScreenBox, shift: Option<(i32, i32)>) {
        if self.window.is_none() {
            return;
        }
        let shown = match shift {
            Some(shift) if self.words.is_empty() => {
                self.plan_part(box_, shift).map(|(part, cut)| (ScreenBox::new(box_.x + part.x, box_.y + part.y, part.w, part.h), cut))
            }
            _ => Some((box_, self.paint(box_, shift))),
        };
        if let Some(window) = &self.window {
            match shown {
                Some((place, picture)) => window.show(place, picture, true),
                None => window.hide(),
            }
        }
    }
}

/// The size of a picture of the game at the height that the icons are known for.
fn fitted_size(box_: ScreenBox) -> (u32, u32) {
    ((f64::from(box_.w) * f64::from(vision::HEIGHT) / f64::from(box_.h.max(1))).round() as u32, vision::HEIGHT)
}

/// A part of the game at that size.
fn piece_of(box_: ScreenBox, (x, y, w, h): Rect) -> Option<RgbImage> {
    if box_.h == vision::HEIGHT as i32 {
        return overlay::picture(ScreenBox::new(box_.x + x as i32, box_.y + y as i32, w as i32, h as i32));
    }
    let by = f64::from(box_.h) / f64::from(vision::HEIGHT);
    let on = |v: u32| (f64::from(v) * by).round() as i32;
    let piece = overlay::picture(ScreenBox::new(box_.x + on(x), box_.y + on(y), on(w).max(1), on(h).max(1)))?;
    Some(image::imageops::resize(&piece, w, h, image::imageops::FilterType::Triangle))
}

/// Background map-tracking state machine (the app).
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
    last_look: Instant,
    last_peek: Instant,
    last_read: Instant,
    /// Where the map was when its walls were last looked at.
    viewed: Option<(i32, i32)>,
    recount: u32,
    finder: Finder,
    pub misses: u32,
    pub blinks: u32,
    pub sent_new: bool,
    pub looks: HashMap<String, Vec<RgbaImage>>,
    tx: Sender<WatchNews>,
}

impl Watch {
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
            last_look: now - Duration::from_secs(60),
            last_peek: now - Duration::from_secs(60),
            last_read: now,
            viewed: None,
            recount: RECOUNT,
            finder: Finder::new(looks.get("detonator").cloned().unwrap_or_default()),
            misses: 0,
            blinks: 0,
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
            if self.track_existing(box_) {
                self.last_found = Instant::now();
                self.missing_since = None;
                self.blinks = 0;
                return;
            }
            self.blinks = self.blinks.saturating_add(1);
            let shown = self.seen.lock().is_ok_and(|g| g.is_some());
            let covered = self.follow.as_ref().is_some_and(|f| f.seen > CHANCE) && self.last_found.elapsed().as_secs_f64() < BLINK;
            if shown && (self.blinks < BLINKS || covered) {
                return;
            }
            if let Ok(mut g) = self.seen.lock() {
                *g = None;
            }
            if self.missing_since.is_none() {
                self.missing_since = Some(Instant::now());
                self.last_look = Instant::now() - Duration::from_secs(60); // it may only have moved far: look everywhere next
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
        let shown = self.seen.lock().is_ok_and(|g| g.is_some());
        if !shown && self.missing_since.is_some_and(|since| self.last_look.elapsed().as_secs_f64() < if since.elapsed().as_secs_f64() < SOON { 0.5 } else { 1.2 }) {
            return false;
        }
        let Some(follow) = self.follow.as_mut() else { return false };
        // Most looks need only a few signs of the map, which are a small part of the screen.
        let moved = |from: Option<(i32, i32)>, to: (i32, i32)| from.is_none_or(|from| (from.0 - to.0).abs().max((from.1 - to.1).abs()) >= WALKED);
        let count = self.last_count.elapsed().as_secs_f64() >= COUNT;
        let view = self.last_view.elapsed().as_secs_f64() >= VIEW && self.shift.is_none_or(|shift| moved(self.viewed, shift));
        if let (true, false, false, Some(before)) = (shown, count, view, self.shift)
            && let Some((signs, part)) = follow.part(before, fitted_size(box_), follow::NEAR)
            && let Some(piece) = piece_of(box_, part)
            && let Some((shift, ..)) = follow.near(&piece, before, follow::NEAR, Some(&signs), (part.0 as i32, part.1 as i32))
        {
            self.put(box_, shift);
            return true;
        }
        let Some(frame) = overlay::picture(box_) else { return false };
        let fitted = vision::fit_height(&frame);
        self.last_look = Instant::now();
        let near = self.shift.and_then(|before| follow.near(&fitted, before, 40, None, (0, 0)));
        // Looking everywhere takes long: the marks must not stay that long over a closed map.
        let Some((shift, ..)) = near.or_else(|| if shown { None } else { follow.anywhere(&fitted) }) else {
            return false;
        };
        self.put(box_, shift);
        if count {
            self.last_count = Instant::now();
            self.count_step(&fitted, shift);
        }
        if view {
            self.last_view = Instant::now();
            self.viewed = Some(shift);
            let _ = self.tx.send(WatchNews::View { frame: fitted, shift });
        }
        true
    }

    fn put(&mut self, game_box: ScreenBox, shift: (i32, i32)) {
        self.shift = Some(shift);
        if self.seen.lock().is_ok_and(|mut g| g.replace(SeenMap { game_box, shift }).is_none()) {
            let _ = self.tx.send(WatchNews::Found);
        }
    }

    /// Looks for the explosives that the user placed. The counter of the game says when there is something new.
    fn count_step(&mut self, fitted: &RgbImage, shift: (i32, i32)) {
        let left_now = counter::on_screen(fitted).map(|(n, p)| (n as usize, p));
        if left_now.is_none() || left_now != self.left {
            self.recount = RECOUNT;
        } else if self.recount == 0 {
            return;
        }
        self.recount -= 1;
        let exp_looks = self.looks.get("explosive").cloned().unwrap_or_default();
        let mut seen_exp: Vec<Point> = vec![];
        if !exp_looks.is_empty() {
            let mut only = HashMap::new();
            only.insert("explosive".to_owned(), exp_looks);
            for (_, x, y, _) in vision::read(fitted, &only) {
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
        let since = self.last_search.elapsed().as_secs_f64();
        if since < 2.0_f64.powi(self.misses.min(4) as i32) || self.last_peek.elapsed().as_secs_f64() < 1.0 {
            return;
        }
        self.last_peek = Instant::now();
        let Some(frame) = overlay::picture(box_) else { return };
        let fitted = vision::fit_height(&frame);
        // Reading every icon takes seconds. The detonator is quick to see, but it can be covered; the counter says whether there is
        // anything to place.
        if self.last_read.elapsed().as_secs_f64() < SELDOM && counter::on_screen(&fitted).is_none_or(|(left, _)| left == 0) && !self.finder.sees(&fitted) {
            return;
        }
        self.last_search = Instant::now();
        self.last_read = self.last_search;
        let det_looks = self.looks.get("detonator").map(Vec::as_slice).unwrap_or(&[]);
        let found = vision::read(&fitted, &self.looks);
        let (det, _) = vision::detonator(&fitted, &found, det_looks);
        if det.is_some() && found.iter().any(|(kind, ..)| kind != "detonator" && kind != "explosive") {
            self.sent_new = true;
            let _ = self.tx.send(WatchNews::NewMap(fitted));
        } else {
            self.misses = self.misses.saturating_add(1);
        }
    }

    /// Spawn the background loop thread until `self.on` is cleared.
    pub fn spawn(mut self) -> Arc<AtomicBool> {
        let flag = self.on.clone();
        let backend = overlay::backend();
        let _ = std::thread::Builder::new().name("expedition-watch".into()).spawn(move || {
            overlay::set_backend(Some(backend)); // the one of the page, also in tests
            while self.on.load(Ordering::Acquire) {
                self.step();
                std::thread::sleep(Duration::from_millis(80));
            }
        });
        flag
    }
}
