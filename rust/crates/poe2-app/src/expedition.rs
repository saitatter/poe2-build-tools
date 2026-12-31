//! Expedition page state, reach learning, map canvas math, and live game overlay control matching `poe2/app/expedition.py`.
use crate::{
    look::{BAD, BUSY, GOLD, GOOD, ProgressBar, to_render_image},
    map_marks::{MapMarks, SeenMap, Watch, WatchNews},
    overlay,
};
use gpui::RenderImage;
use image::{RgbImage, Rgba, RgbaImage};
use poe2::{
    expedition::{
        self, Chain, Ground, Marks, Point, SQUASH, Spot, Target, Values, apart, counter,
        follow::Follow,
        vision,
        walls::{self, Sight},
    },
    store,
};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, Sender},
};

pub const DRAG: f64 = 8.0;
pub const REACH: &str = "reach";
pub const FARTHEST: f64 = 1.8;
pub const HINT: &str = "Click or drag a circle: important  |  Right click an icon: never blast it  |  Right drag: no explosive there  |  Shift+click: detonator  |  Wheel: zoom  |  Middle button: move  |  Hold Space: hide everything";

pub const EXPEDITION_BUTTONS: &[(&str, &str)] = &[
    ("Copied screenshot", "Uses the picture you copied last: take it with the map overlay open."),
    ("Open file", "Chooses a screenshot from a file."),
    ("Plan", "Looks for the chain of explosives that uncovers the most, around your marks."),
    ("Undo", "Takes back the last mark."),
    ("Clear marks", "Removes every mark you made. Undo brings them back."),
    ("On the game's map", "Draws the planned explosives over the map in the game. Follows the map as you walk and lets every click through."),
];

#[derive(Debug, Clone)]
pub struct ShownSliders {
    pub lines: u8,
    pub numbers: u8,
    pub frames: u8,
}

impl Default for ShownSliders {
    fn default() -> Self {
        ShownSliders { lines: 90, numbers: 100, frames: 80 }
    }
}

#[allow(clippy::large_enum_variant)]
pub enum ExpReply {
    Read { loaded: u64, marks: Marks, guessed: bool, sight: Option<Sight>, lines: Option<Ground>, err: Option<String> },
    Planned { run: u64, chain: Chain, score: f64, done: Option<f64>, err: Option<String> },
    Walls { loaded: u64, ground: Option<Ground>, broken: bool },
}

pub struct ExpeditionState {
    pub folder: PathBuf,
    pub reach: f64,
    pub usual: f64,
    pub radius: f64,
    pub values: Values,
    pub measured: bool,
    pub count: usize,
    pub most_remnants: Option<usize>,
    pub use_walls: bool,
    pub image: Option<RgbImage>,
    pub marks: Option<Marks>,
    pub saved_key: Option<PathBuf>,
    pub guessed: bool,
    pub sight: Option<Sight>,
    pub lines: Option<Ground>,
    pub chain: Chain,
    pub score: f64,
    pub run_id: u64,
    pub loaded_id: u64,
    pub shown: ShownSliders,
    pub hidden: bool,
    pub centre: Point,
    pub zoomed: f64,
    pub viewport: (f64, f64),
    pub status: String,
    pub bar: ProgressBar,
    pub rendered: Option<Arc<RenderImage>>,
    pub over_on: bool,
    pub over: MapMarks,
    pub watch_flag: Option<Arc<AtomicBool>>,
    pub watch_seen: Option<Arc<Mutex<Option<SeenMap>>>>,
    pub watch_rx: Option<Receiver<WatchNews>>,
    pub reply_tx: Sender<ExpReply>,
    pub reply_rx: Receiver<ExpReply>,
    pub looking_walls: bool,
}

impl ExpeditionState {
    pub fn new(folder: PathBuf, count: usize, most_remnants: Option<usize>, reach: f64, radius: f64, values: Values, measured: bool) -> Self {
        let (reply_tx, reply_rx) = mpsc::channel();
        let saved_view = store::load(folder.join("view")).ok();
        let mut shown = ShownSliders::default();
        if let Some(v) = saved_view {
            if let Some(n) = v["lines"].as_u64() {
                shown.lines = n.min(100) as u8;
            }
            if let Some(n) = v["numbers"].as_u64() {
                shown.numbers = n.min(100) as u8;
            }
            if let Some(n) = v["frames"].as_u64() {
                shown.frames = n.min(100) as u8;
            }
        }
        ExpeditionState {
            folder,
            reach,
            usual: reach,
            radius,
            values,
            measured,
            count,
            most_remnants,
            use_walls: true,
            image: None,
            marks: None,
            saved_key: None,
            guessed: false,
            sight: None,
            lines: None,
            chain: vec![],
            score: 0.0,
            run_id: 0,
            loaded_id: 0,
            shown,
            hidden: false,
            centre: (0.0, 0.0),
            zoomed: 0.0,
            viewport: (900.0, 620.0),
            status: String::new(),
            bar: ProgressBar::default(),
            rendered: None,
            over_on: false,
            over: MapMarks::default(),
            watch_flag: None,
            watch_seen: None,
            watch_rx: None,
            reply_tx,
            reply_rx,
            looking_walls: false,
        }
    }

    pub fn say(&mut self, text: impl Into<String>, tone: &str, done: Option<f64>) {
        let s = text.into();
        self.status = s.clone();
        self.bar.show(s, done.map_or(0.0, |d| d.max(0.02)), if done.is_some() { 1.0 } else { 0.0 });
        self.bar.set_color(match tone {
            "ask" => BAD,
            "busy" => BUSY,
            "done" => GOOD,
            _ => GOLD,
        });
    }

    pub fn show_map(&mut self, image: RgbImage, marks: Option<Marks>, saved: PathBuf) {
        self.centre = (f64::from(image.width()) / 2.0, f64::from(image.height()) / 2.0);
        self.zoomed = 0.0;
        self.image = Some(image);
        self.marks = marks;
        self.saved_key = Some(saved);
        self.chain.clear();
        self.rebuild_preview();
    }

    pub fn paste_clipboard(&mut self) {
        if let Some(img) = overlay::clipboard_image() {
            self.take_image(img);
        } else {
            self.say("No picture is copied: press PrintScreen in the game with the map overlay open.", "ask", None);
        }
    }

    pub fn open_file(&mut self, path: &std::path::Path) {
        match vision::open_rgb(path) {
            Ok(img) => self.take_image(img),
            Err(err) => self.say(format!("That picture cannot be opened: {err}"), "ask", None),
        }
    }

    pub fn take_image(&mut self, image: RgbImage) {
        self.run_id += 1;
        self.loaded_id += 1;
        let fitted = vision::fit_height(&image);
        let loaded = self.loaded_id;
        let _ = std::fs::create_dir_all(&self.folder);
        self.stand_by();
        let hash = simple_hash(fitted.as_raw());
        let saved = self.folder.join(format!("marks {hash:012x}"));
        self.show_map(fitted.clone(), None, saved.clone());
        self.say("Reading the map...", "busy", Some(0.1));
        let tx = self.reply_tx.clone();
        let icons_dir = self.folder.join("icons");
        let _ = std::thread::Builder::new().name("expedition-read".into()).spawn(move || {
            let looks = vision::templates(&icons_dir);
            let ev = walls::evidence(&fitted, (0, 0));
            let sight = Sight::new(ev);
            let outline = sight.outlines();
            let found = vision::read(&fitted, &looks);
            let det_looks = looks.get("detonator").map(Vec::as_slice).unwrap_or(&[]);
            let (det, sure) = vision::detonator(&fitted, &found, det_looks);
            let targets: Vec<Target> =
                found.iter().filter(|(k, ..)| k != "detonator" && k != "explosive").map(|(k, x, y, _)| Target::new(k, f64::from(*x), f64::from(*y))).collect();
            let ground = walls::ground(&outline, &targets);
            let mut marks = Marks::new(targets, det.map(|(x, y)| (f64::from(x), f64::from(y))));
            marks.ground = ground.clone();
            if let Ok(state_val) = store::load(&saved) {
                restore_marks_json(&mut marks, &state_val);
            }
            if let Some(st) = marks.start {
                let exp_pts: Vec<Point> = found
                    .iter()
                    .filter(|(k, ..)| k == "explosive")
                    .map(|(_, x, y, _)| (f64::from(*x), f64::from(*y)))
                    .filter(|&p| apart(p, st) > crate::map_marks::START)
                    .collect();
                marks.placed = expedition::in_order(st, &exp_pts);
            }
            marks.left = counter::on_screen(&fitted).map(|(n, p)| (n as usize, p));
            let guessed = marks.start.is_some() && !sure;
            let _ = tx.send(ExpReply::Read { loaded, marks, guessed, sight: Some(sight), lines: ground, err: None });
        });
    }

    pub fn ready(&mut self, mut marks: Marks, guessed: bool, sight: Option<Sight>, lines: Option<Ground>) {
        self.guessed = guessed;
        self.lines = lines.or_else(|| marks.ground.clone());
        self.sight = sight;
        self.reach = self.learned_reach();
        marks.ground = if self.use_walls { self.lines.clone() } else { None };
        self.count = marks.tally(self.count);
        let mut pts: Vec<Point> = marks.targets().into_iter().map(|t| t.at()).collect();
        if let Some(st) = marks.start {
            pts.push(st);
        }
        if !pts.is_empty() {
            let (mut min_x, mut max_x, mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
            for (x, y) in pts {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
            self.centre = ((min_x + max_x) / 2.0, (min_y + max_y) / 2.0);
            let (vw, vh) = self.viewport;
            self.zoomed = (vw / (max_x - min_x + 160.0)).min(vh / (max_y - min_y + 160.0));
        }
        let has_start = marks.start.is_some();
        self.marks = Some(marks);
        self.rebuild_preview();
        if has_start {
            self.start_plan(vec![]);
        } else {
            self.say("The detonator was not found: Shift+click on it, the plan then starts by itself.", "ask", None);
            if self.over_on {
                self.over.tell("The detonator was not found: Shift+click it in PoE2 Tools");
            }
        }
    }

    pub fn scale(&self) -> f64 {
        let Some(img) = &self.image else { return 1.0 };
        let (vw, vh) = self.viewport;
        let min_fit = (vw / f64::from(img.width())).min(vh / f64::from(img.height()));
        self.zoomed.max(min_fit).min(8.0)
    }

    pub fn corner(&self) -> (f64, f64) {
        let Some(img) = &self.image else { return (0.0, 0.0) };
        let sc = self.scale();
        let axis = |mid: f64, view: f64, whole: f64| {
            let seen = view / sc;
            if seen >= whole { (whole - seen) / 2.0 } else { (mid - seen / 2.0).clamp(0.0, whole - seen) }
        };
        (axis(self.centre.0, self.viewport.0, f64::from(img.width())), axis(self.centre.1, self.viewport.1, f64::from(img.height())))
    }

    pub fn on_map(&self, x: f64, y: f64) -> Point {
        let (l, t) = self.corner();
        let sc = self.scale();
        (l + x / sc, t + y / sc)
    }

    pub fn on_canvas(&self, x: f64, y: f64) -> Point {
        let (l, t) = self.corner();
        let sc = self.scale();
        ((x - l) * sc, (y - t) * sc)
    }

    pub fn pulled(&self, start: Point, x: f64, y: f64) -> f64 {
        apart(start, self.on_map(x, y))
    }

    pub fn move_view(&mut self, dx: f64, dy: f64) {
        let (l, t) = self.corner();
        let sc = self.scale();
        self.centre = (l + self.viewport.0 / sc / 2.0 + dx, t + self.viewport.1 / sc / 2.0 + dy);
        self.rebuild_preview();
    }

    pub fn zoom(&mut self, x: f64, y: f64, closer: bool) {
        if self.image.is_none() {
            return;
        }
        let at = self.on_map(x, y);
        self.zoomed = self.scale() * if closer { 1.25 } else { 0.8 };
        self.zoomed = self.scale();
        self.centre = (at.0 + (self.viewport.0 / 2.0 - x) / self.zoomed, at.1 + (self.viewport.1 / 2.0 - y) / self.zoomed);
        self.rebuild_preview();
    }

    pub fn fade(&mut self, which: &str, value: u8) {
        let v = value.min(100);
        match which {
            "lines" => self.shown.lines = v,
            "numbers" => self.shown.numbers = v,
            "frames" => self.shown.frames = v,
            _ => return,
        }
        let _ = store::save(self.folder.join("view"), &json!({"lines": self.shown.lines, "numbers": self.shown.numbers, "frames": self.shown.frames}));
        self.rebuild_preview();
    }

    pub fn hide_marks(&mut self, hidden: bool) {
        if self.hidden != hidden {
            self.hidden = hidden;
            self.rebuild_preview();
        }
    }

    pub fn mark(&mut self, x: f64, y: f64, r: f64, left: bool, shift: bool) {
        let Some(marks) = self.marks.as_mut() else { return };
        if left && shift {
            marks.start = Some((x.round(), y.round()));
            self.guessed = false;
            self.marks_changed();
            self.start_plan(vec![]);
            return;
        }
        if left {
            marks.important(x, y, r);
        } else {
            marks.keep_off(x, y, r);
        }
        self.marks_changed();
    }

    pub fn toggle_walls(&mut self, on: bool) {
        self.use_walls = on;
        if let Some(marks) = self.marks.as_mut() {
            marks.ground = if on { self.lines.clone() } else { None };
            self.marks_changed();
            self.start_plan(vec![]);
        }
    }

    pub fn undo(&mut self) {
        if let Some(marks) = self.marks.as_mut() {
            marks.undo();
            self.marks_changed();
        }
    }

    pub fn clear_marks(&mut self) {
        if let Some(marks) = self.marks.as_mut() {
            marks.clear();
            self.marks_changed();
        }
    }

    pub fn marks_changed(&mut self) {
        self.run_id += 1;
        self.chain.clear();
        self.stand_by();
        self.rebuild_preview();
        let has_start = self.marks.as_ref().is_some_and(|m| m.start.is_some());
        self.say(if has_start { "Marks changed: press Enter to plan." } else { "Shift+click on the detonator." }, "note", None);
        if let (Some(saved), Some(marks)) = (&self.saved_key, &self.marks) {
            let _ = store::save(saved, &marks_to_json(marks));
        }
    }

    pub fn start_plan(&mut self, keep: Chain) {
        let Some(marks) = self.marks.clone() else { return };
        if marks.start.is_none() {
            self.say("No plan yet: Shift+click on the detonator first.", "ask", None);
            return;
        }
        self.run_id += 1;
        let run = self.run_id;
        let count = self.count;
        let reach = self.reach;
        let radius = self.radius;
        let values = self.values.clone();
        let most = self.most_remnants;
        self.say("Planning...", "busy", Some(0.05));
        let tx = self.reply_tx.clone();
        let _ = std::thread::Builder::new().name("expedition-plan".into()).spawn(move || {
            let (chain, score) = marks.plan(count, reach, radius, &values, most, &keep);
            let _ = tx.send(ExpReply::Planned { run, chain, score, done: None, err: None });
        });
    }

    /// Synchronous planning helper (convenient for tests).
    pub fn plan_now(&mut self, keep: &[Spot]) {
        let Some(marks) = self.marks.clone() else { return };
        if marks.start.is_none() {
            self.say("No plan yet: Shift+click on the detonator first.", "ask", None);
            return;
        }
        let (chain, score) = marks.plan(self.count, self.reach, self.radius, &self.values, self.most_remnants, keep);
        self.apply_planned(chain, score);
    }

    pub fn apply_planned(&mut self, chain: Chain, score: f64) {
        self.chain = chain;
        self.score = score;
        self.rebuild_preview();
        let mut text = self.told();
        if self.guessed {
            text = format!("START is a guess, Shift+click if it is wrong.   {text}");
        }
        if !self.measured {
            text.push_str("   (distances are estimated)");
        }
        self.say(text, "done", None);
        if self.over_on
            && let Some(m) = &self.marks
            && let Some(st) = m.start
        {
            self.over.plan(st, self.chain.clone(), self.radius, m.placed.clone(), m.unseen);
        }
    }

    pub fn told(&self) -> String {
        let Some(m) = &self.marks else { return String::new() };
        let targets = m.targets();
        let mut uncovered = 0usize;
        let mut must_hit = 0usize;
        let mut all_idx = std::collections::BTreeSet::new();
        for spot in &self.chain {
            for &i in &spot.uncovers {
                all_idx.insert(i);
            }
        }
        uncovered += all_idx.len();
        let must_idx = m.indexes(&m.must);
        for i in &must_idx {
            if all_idx.contains(i) {
                must_hit += 1;
            }
        }
        let mut summary = format!("Uncovers {uncovered} of {} (score {:.1})", targets.len(), self.score);
        if !must_idx.is_empty() {
            summary.push_str(&format!(", important: {must_hit} of {}", must_idx.len()));
        }
        let placed = m.placed.len() + m.unseen;
        if placed == 0 {
            summary
        } else {
            let hint = if m.unseen > 0 { format!(", {} of them not seen yet: walk past them with the map open", m.unseen) } else { String::new() };
            let tail = if self.chain.is_empty() { ", nothing more to place" } else { "" };
            format!("{placed} of {} placed{hint}{tail}.   {summary}", self.count)
        }
    }

    pub fn learned_reach(&self) -> f64 {
        let path = self.folder.join(REACH);
        let saved = store::load(&path).unwrap_or_else(|_| json!({}));
        let vals: Vec<f64> = saved.as_object().into_iter().flatten().filter_map(|(_, v)| v.as_f64()).collect();
        let tail = if vals.len() > 5 { &vals[vals.len() - 5..] } else { &vals[..] };
        if tail.len() >= 2 {
            let min_seen = tail.iter().copied().fold(f64::INFINITY, f64::min);
            self.usual.max(min_seen)
        } else {
            self.usual
        }
    }

    pub fn learn_reach(&mut self, far: f64) {
        if !(far > self.usual * 1.02 && far <= self.usual * FARTHEST) {
            return;
        }
        let path = self.folder.join(REACH);
        let mut map = store::load(&path).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
        let key = self.saved_key.as_ref().and_then(|p| p.file_name()).and_then(|s| s.to_str()).unwrap_or("map").to_owned();
        if far > map.get(&key).and_then(Value::as_f64).unwrap_or(0.0) {
            map.insert(key, json!((far * 10.0).round() / 10.0));
            while map.len() > 20 {
                if let Some(first) = map.keys().next().cloned() {
                    map.remove(&first);
                }
            }
            let _ = store::save(&path, &Value::Object(map));
        }
        self.reach = self.reach.max(far);
    }

    pub fn toggle_on_game(&mut self) {
        if self.over_on {
            self.end_over();
            self.say("The marks over the game are off.", "note", None);
            return;
        }
        self.over_on = true;
        if self.over.window.is_none() {
            self.over = MapMarks::with_overlay();
        }
        self.begin_over(true);
        self.say(
            if !self.chain.is_empty() {
                "Go back to the game and open the map: the plan is drawn on it."
            } else {
                "Go back to the game and open the map: it is read and planned there."
            },
            "ask",
            None,
        );
    }

    pub fn begin_over(&mut self, asked: bool) {
        self.stand_by();
        let follow = if let (Some(img), Some(m)) = (&self.image, &self.marks)
            && (!self.chain.is_empty() || !m.placed.is_empty())
        {
            if let Some(st) = m.start {
                self.over.plan(st, self.chain.clone(), self.radius, m.placed.clone(), m.unseen);
            }
            let pts: Vec<(i32, i32)> = m.found.iter().map(|t| (t.x as i32, t.y as i32)).collect();
            Some(Follow::new(img, &pts))
        } else {
            None
        };
        let auto_replace = self.marks.as_ref().is_none_or(|m| m.added.is_empty() && m.must.is_empty() && m.forbid.is_empty() && m.avoid.is_empty());
        let placed = self.marks.as_ref().map_or_else(Vec::new, |m| m.placed.clone());
        let start = self.marks.as_ref().and_then(|m| m.start);
        let left = self.marks.as_ref().and_then(|m| m.left);
        let looks = vision::templates(&self.folder.join("icons"));
        let (watch, rx) = Watch::new(follow, asked, auto_replace, placed, start, left, looks);
        self.watch_seen = Some(watch.seen.clone());
        self.watch_flag = Some(watch.spawn());
        self.watch_rx = Some(rx);
    }

    pub fn stand_by(&mut self) {
        if let Some(flag) = self.watch_flag.take() {
            flag.store(false, Ordering::Release);
        }
        self.watch_seen = None;
        self.watch_rx = None;
        self.over.plan((0.0, 0.0), vec![], 0.0, vec![], 0);
    }

    pub fn end_over(&mut self) {
        self.stand_by();
        self.over_on = false;
        self.over.words.clear();
        self.over.hide();
    }

    pub fn poll(&mut self) -> bool {
        let mut dirty = false;
        while let Ok(reply) = self.reply_rx.try_recv() {
            dirty = true;
            match reply {
                ExpReply::Read { loaded, marks, guessed, sight, lines, err } if loaded == self.loaded_id => {
                    if let Some(e) = err {
                        self.say(format!("The map could not be read: {e}"), "ask", None);
                    } else {
                        self.ready(marks, guessed, sight, lines);
                    }
                }
                ExpReply::Planned { run, chain, score, done, err } if run == self.run_id => {
                    if let Some(e) = err {
                        self.say(format!("Planning failed: {e}"), "ask", None);
                    } else if let Some(share) = done {
                        self.chain = chain;
                        self.score = score;
                        self.rebuild_preview();
                        self.say(format!("{}   (looking for a better one)", self.told()), "busy", Some(share));
                    } else {
                        self.apply_planned(chain, score);
                    }
                }
                ExpReply::Walls { loaded, ground, broken } if loaded == self.loaded_id => {
                    self.looking_walls = false;
                    self.lines = ground.clone();
                    if self.use_walls
                        && let Some(m) = self.marks.as_mut()
                    {
                        m.ground = ground;
                        self.rebuild_preview();
                        if broken {
                            self.start_plan(self.chain.clone());
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some(seen_arc) = &self.watch_seen
            && let Ok(g) = seen_arc.lock()
        {
            self.over.follow(g.clone());
        }
        let mut events = vec![];
        if let Some(rx) = &self.watch_rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        for ev in events {
            dirty = true;
            match ev {
                WatchNews::NewMap(img) => {
                    if self.over_on {
                        self.over.tell("Reading the map and planning...");
                    }
                    self.take_image(img);
                }
                WatchNews::Placed { placed, left, latest } => {
                    if let Some(m) = self.marks.as_mut() {
                        m.lie(&placed, &latest);
                        if left.is_some() {
                            m.left = left;
                        }
                        self.count = m.tally(self.count);
                        self.start_plan(self.chain.clone());
                    }
                }
                WatchNews::View { frame, shift } => {
                    if !self.looking_walls
                        && let Some(sight) = self.sight.as_mut()
                    {
                        self.looking_walls = true;
                        sight.add(&walls::evidence(&frame, shift));
                        let outline = sight.outlines();
                        let targets = self.marks.as_ref().map_or_else(Vec::new, Marks::targets);
                        let ground = walls::ground(&outline, &targets);
                        let _ = self.reply_tx.send(ExpReply::Walls { loaded: self.loaded_id, ground, broken: false });
                    }
                }
                WatchNews::Blown => {
                    self.over.plan((0.0, 0.0), vec![], 0.0, vec![], 0);
                    self.say("The explosives went off. The next map is planned when you open it.", "done", None);
                }
                WatchNews::Tired => {
                    self.end_over();
                    self.say("No map was seen in the game for a long time: the marks over it are off.", "note", None);
                }
                WatchNews::Found => self.say("The plan is on the map in the game.", "done", None),
                WatchNews::Lost => self.say("The map of this plan is not on the screen: open it, at the same zoom.", "note", None),
            }
        }
        dirty
    }

    /// Paint the screenshot + red wall shading + marks + planned chain matching `poe2/items/expedition_marks.py::marks_layer` 1:1.
    pub fn paint_preview(&self) -> Option<RgbaImage> {
        let img = self.image.as_ref()?;
        let mut rgba = RgbaImage::from_fn(img.width(), img.height(), |x, y| {
            let p = img.get_pixel(x, y).0;
            Rgba([p[0], p[1], p[2], 255])
        });
        if !self.hidden
            && let Some(m) = &self.marks
        {
            let mut c = crate::canvas2d::Canvas2D::from_rgba(&rgba);
            paint_marks_onto(&mut c, m, &self.chain, self.radius, &self.shown, self.use_walls, self.reach);
            rgba = c.into_rgba();
        }
        Some(rgba)
    }

    pub fn rebuild_preview(&mut self) {
        self.rendered = self.paint_preview().map(to_render_image);
    }
}

/// Exact icon-kind border colors from `poe2/items/expedition.py::KINDS`.
pub fn kind_color(kind: &str) -> &'static str {
    match kind {
        "golden chest" => "#ffe600",
        "currency" => "#e8b430",
        "unique" => "#ff5030",
        "maps" | "marked place" | "detonator" | "explosive" => "#ffffff",
        "generic" => "#cccccc",
        "runes" => "#50a0ff",
        "expedition" => "#90a0ff",
        "fragments" => "#c04040",
        "gems" => "#40d080",
        "trinkets" => "#a060ff",
        "essence" => "#5050ff",
        "armour" | "weapons" => "#a0b0c0",
        "boss" => "#ff00ff",
        "point of interest" => "#a0e8ff",
        "cave" => "#00e0ff",
        "remnant" => "#4090ff",
        _ => "#cccccc",
    }
}

/// Paint `poe2/items/expedition_marks.py::marks_layer` onto `canvas` in map-pixel coordinates.
pub fn paint_marks_onto(c: &mut crate::canvas2d::Canvas2D, m: &Marks, chain: &[Spot], radius: f64, shown: &ShownSliders, use_walls: bool, reach: f64) {
    use crate::canvas2d::parse_hex_rgba;

    let frames_a = (f32::from(shown.frames) * 2.55).round() as u8;
    let lines_a = (f32::from(shown.lines) * 2.55).round() as u8;
    let nums_a = (f32::from(shown.numbers) * 2.55).round() as u8;

    // Wall shading: red at 30% of frames opacity
    if use_walls
        && shown.frames > 0
        && let Some(g) = &m.ground
    {
        let wall_a = (f32::from(shown.frames) * 0.30 * 2.55).round() as u8;
        let targets = m.targets();
        let (shaded, (ox, oy)) = walls::shade(g, &targets, reach.round() as usize);
        let cell = walls::CELL as f32;
        for sy in 0..shaded.height() {
            for sx in 0..shaded.width() {
                if shaded.get_pixel(sx, sy).0[3] > 127 {
                    c.fill_rect(ox as f32 + sx as f32 * cell, oy as f32 + sy as f32 * cell, cell, cell, [255, 40, 40, wall_a]);
                }
            }
        }
    }

    // Icon frames in each kind's exact color (r = 13, 1px)
    if shown.frames > 0 {
        for t in m.targets() {
            let col = parse_hex_rgba(kind_color(&t.kind), frames_a);
            c.stroke_rect(t.x as f32 - 13.0, t.y as f32 - 13.0, 26.0, 26.0, 1.0, col);
        }
    }

    // User marks stay at 100% opacity: avoid (red ellipse+cross), must (magenta 3px circle r=19), forbid (red 3px cross r=14)
    let red_full = [255, 48, 48, 255];
    let mag_full = [255, 64, 255, 255];
    for &(ax, ay, ar) in &m.avoid {
        let (x, y, rx, ry) = (ax as f32, ay as f32, ar as f32, (ar * SQUASH) as f32);
        c.stroke_ellipse(x, y, rx, ry, 2.0, red_full);
        let (cx, cy) = (rx * 0.7, ry * 0.7);
        c.stroke_line(x - cx, y - cy, x + cx, y + cy, 2.0, red_full, None);
        c.stroke_line(x - cx, y + cy, x + cx, y - cy, 2.0, red_full, None);
    }
    for &(mx, my) in &m.must {
        c.stroke_ellipse(mx as f32, my as f32, 19.0, 19.0, 3.0, mag_full);
    }
    for &(fx, fy) in &m.forbid {
        let (x, y) = (fx as f32, fy as f32);
        c.stroke_line(x - 14.0, y - 14.0, x + 14.0, y + 14.0, 3.0, red_full, None);
        c.stroke_line(x - 14.0, y + 14.0, x + 14.0, y - 14.0, 3.0, red_full, None);
    }

    // Placed & planned lines and blast ellipses
    if shown.lines > 0
        && let Some(start) = m.start
    {
        let grey = [0xb0, 0xb0, 0xb0, lines_a];
        let green = [0x00, 0xff, 0x60, lines_a];
        let (rx, ry) = (radius as f32, (radius * SQUASH) as f32);

        for &(px, py) in &m.placed {
            c.stroke_ellipse(px as f32, py as f32, rx, ry, 1.0, grey);
        }
        if !m.placed.is_empty() {
            let mut laid = Vec::with_capacity(1 + m.placed.len());
            laid.push((start.0 as f32, start.1 as f32));
            laid.extend(m.placed.iter().map(|&(x, y)| (x as f32, y as f32)));
            c.stroke_polyline(&laid, 1.0, grey, None);
        }
        if !chain.is_empty() {
            let origin = m.placed.last().copied().unwrap_or(start);
            let mut route = Vec::with_capacity(1 + chain.len());
            route.push((origin.0 as f32, origin.1 as f32));
            route.extend(chain.iter().map(|s| (s.at.0 as f32, s.at.1 as f32)));
            c.stroke_polyline(&route, 2.0, green, None);
            for spot in chain {
                c.stroke_ellipse(spot.at.0 as f32, spot.at.1 as f32, rx, ry, 1.0, green);
            }
        }
    }

    // Numbers & START label centered at each point with 2px black outline stroke
    if shown.numbers > 0 {
        let black = [0, 0, 0, nums_a];
        let white = [255, 255, 255, nums_a];
        let laid_col = [0xa0, 0xa0, 0xa0, nums_a];
        if let Some((sx, sy)) = m.start {
            c.draw_text("START", sx as f32, sy as f32, 14.0, white, Some((black, 2.0)), true, false);
        }
        if m.unseen == 0 {
            for (i, &(px, py)) in m.placed.iter().enumerate() {
                c.draw_text(&(i + 1).to_string(), px as f32, py as f32, 14.0, laid_col, Some((black, 2.0)), true, false);
            }
        }
        for (i, spot) in chain.iter().enumerate() {
            let n = m.placed.len() + m.unseen + i + 1;
            c.draw_text(&n.to_string(), spot.at.0 as f32, spot.at.1 as f32, 14.0, white, Some((black, 2.0)), true, false);
        }
    }
}

fn simple_hash(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes.iter().step_by(64) {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn marks_to_json(m: &Marks) -> Value {
    let s = m.state();
    json!({
        "start": s.start.map(|(x, y)| json!([x, y])),
        "added": s.added.iter().map(|t| json!([t.kind, t.x, t.y])).collect::<Vec<_>>(),
        "must": s.must.iter().map(|(x, y)| json!([x, y])).collect::<Vec<_>>(),
        "forbid": s.forbid.iter().map(|(x, y)| json!([x, y])).collect::<Vec<_>>(),
        "avoid": s.avoid.iter().map(|(x, y, r)| json!([x, y, r])).collect::<Vec<_>>(),
    })
}

fn restore_marks_json(m: &mut Marks, v: &Value) {
    if !v.is_object() {
        return;
    }
    let pt = |a: &Value| Some((a[0].as_f64()?, a[1].as_f64()?));
    let st = expedition::State {
        start: pt(&v["start"]),
        added: v["added"].as_array().into_iter().flatten().filter_map(|x| Some(Target::new(x[0].as_str()?, x[1].as_f64()?, x[2].as_f64()?))).collect(),
        must: v["must"].as_array().into_iter().flatten().filter_map(pt).collect(),
        forbid: v["forbid"].as_array().into_iter().flatten().filter_map(pt).collect(),
        avoid: v["avoid"].as_array().into_iter().flatten().filter_map(|x| Some((x[0].as_f64()?, x[1].as_f64()?, x[2].as_f64()?))).collect(),
    };
    m.restore(&st);
}
