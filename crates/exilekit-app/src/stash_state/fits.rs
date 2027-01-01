// SPDX-License-Identifier: AGPL-3.0-only
//! Measures on the character what the items of the stash and the one of the price panel would do. Path of Building runs on a thread of
//! its own, in small portions, so that an item asked for in the game does not wait for a whole tab.
use super::{StashEvent, StashState, mpsc};
use crate::{look::pob_install_dir, overlay};
use exilekit::{
    builds,
    character::fits::{self, Fit, Kept},
    config::Settings,
    items::{bare, parse},
    pob_engine::{Engine, Runner, installed},
};
use std::{
    collections::{HashSet, VecDeque},
    sync::{Arc, mpsc::Sender},
    time::Duration,
};

/// Items measured at once. Each portion reads the build again, which takes about half a second for every skill.
const PORTION: usize = 12;
/// How long Path of Building stays in memory (up to 550 MB) after the last item.
const IDLE: Duration = Duration::from_secs(120);

pub type OpenEngine = fn(&Settings) -> Result<Box<dyn Runner>, String>;

pub struct Ask {
    settings: Settings,
    xml: Arc<Vec<u8>>,
    build: String,
    what: What,
}

enum What {
    Items { texts: Vec<String>, now: bool },
    Skills,
}

/// What an item does on the character, as far as it is known.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum OnYou {
    /// Nothing to say: no build, or nothing that is worn.
    #[default]
    Unknown,
    Measuring,
    Known(Fit),
    Failed(String),
}

pub struct Fits {
    pub(super) kept: Kept,
    xml: Option<Arc<Vec<u8>>>,
    asked: HashSet<String>,
    problem: String,
    /// The skills of the build that deal damage, for the Settings.
    pub skills: Vec<(String, f64)>,
    skills_of: String,
    tx: Option<Sender<Ask>>,
    pub open_build: fn(&Settings) -> Result<Vec<u8>, String>,
    pub open_engine: OpenEngine,
}

impl Default for Fits {
    fn default() -> Self {
        Fits {
            kept: Kept::default(),
            xml: None,
            asked: HashSet::new(),
            problem: String::new(),
            skills: vec![],
            skills_of: String::new(),
            tx: None,
            open_build: |settings| {
                // without Path of Building there is nothing to say, so nothing to complain about either
                if installed(&pob_install_dir(&settings.home)) { builds::chosen(settings) } else { Err("Path of Building is not installed".into()) }
            },
            open_engine: |settings| {
                let data = settings.home.join("data");
                Ok(Box::new(Engine::open(&pob_install_dir(&settings.home), &settings.home.join("lua"), &data.join("pob_cache"))?))
            },
        }
    }
}

fn work(asks: &mpsc::Receiver<Ask>, tx: &Sender<StashEvent>, open: OpenEngine) {
    overlay::calm_thread();
    let mut waiting: VecDeque<Ask> = VecDeque::new();
    let mut engine: Option<Box<dyn Runner>> = None;
    loop {
        if waiting.is_empty() {
            let next = match asks.recv_timeout(IDLE) {
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    engine = None;
                    asks.recv().ok()
                }
                next => next.ok(),
            };
            let Some(next) = next else { return };
            waiting.push_back(next);
        }
        for ask in asks.try_iter() {
            // what was asked about an older build is of no use any more
            waiting.retain(|old| old.build == ask.build);
            waiting.push_back(ask);
        }
        let first = waiting.iter().position(|ask| !matches!(ask.what, What::Items { now: false, .. })).unwrap_or(0);
        let Some(ask) = waiting.remove(first) else { continue };
        let Ask { settings, xml, build, what } = ask;
        let mut run = |work: &mut dyn FnMut(&mut dyn Runner) -> Result<StashEvent, String>| -> Result<StashEvent, String> {
            if engine.is_none() {
                engine = Some(open(&settings)?);
            }
            work(engine.as_mut().expect("opened just now").as_mut())
        };
        let said = match what {
            What::Skills => run(&mut |engine| Ok(StashEvent::DamageSkills { build: build.clone(), skills: fits::damage_skills(engine, &xml, &settings)? })),
            What::Items { mut texts, now } => {
                let rest = texts.split_off(texts.len().min(PORTION));
                let said = run(&mut |engine| {
                    let found = fits::of(engine, &xml, &texts, &settings)?;
                    Ok(StashEvent::Fits { build: build.clone(), found: texts.iter().cloned().zip(found).collect() })
                });
                if !rest.is_empty() && said.is_ok() {
                    waiting.push_front(Ask { settings: settings.clone(), xml: xml.clone(), build: build.clone(), what: What::Items { texts: rest, now } });
                }
                said
            }
        };
        if tx.send(said.unwrap_or_else(|why| StashEvent::FitsFailed { build, why })).is_err() {
            return;
        }
    }
}

impl StashState {
    /// Reads the build again; a changed one is measured anew.
    pub(super) fn read_build(&mut self) {
        match (self.fits.open_build)(&self.settings) {
            Ok(xml) => {
                let kept = Kept::load(&self.data_dir, &xml, &self.settings);
                if kept.build() != self.fits.kept.build() {
                    self.fits.asked.clear();
                    self.fits.problem.clear();
                    self.fits.kept = kept;
                    self.fits.xml = Some(Arc::new(xml));
                }
            }
            Err(_) => {
                self.fits.kept = Kept::default();
                self.fits.xml = None;
            }
        }
    }

    fn ask_fits(&mut self, what: What) {
        let Some(xml) = self.fits.xml.clone() else { return };
        let ask = Ask { settings: self.settings.clone(), xml, build: self.fits.kept.build().to_owned(), what };
        let tx = self.fits.tx.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel();
            let (events, open) = (self.ev_tx.clone(), self.fits.open_engine);
            let _ = std::thread::Builder::new().name("fits".into()).spawn(move || work(&rx, &events, open));
            tx
        });
        let _ = tx.send(ask);
    }

    /// Shows what is known of the open items and has the others measured.
    pub(super) fn fit_items(&mut self) {
        self.read_build();
        self.show_fits();
        let missing: Vec<String> = self
            .items
            .iter()
            .map(|d| &d.item.text)
            .filter(|text| self.fits.kept.get(text).is_none() && !self.fits.asked.contains(&bare(text)) && fits::measurable(&parse(text)))
            .cloned()
            .collect();
        if self.fits.xml.is_none() || missing.is_empty() || !self.fits.problem.is_empty() {
            return;
        }
        let mut missing: Vec<(String, String)> = missing.into_iter().map(|text| (parse(&text).class, text)).collect();
        missing.sort(); // items of one kind are measured together
        self.fits.asked.extend(missing.iter().map(|(_, text)| bare(text)));
        self.ask_fits(What::Items { texts: missing.into_iter().map(|(_, text)| text).collect(), now: false });
    }

    /// An item that is better than what is worn is "For you"; its price stays. The saved verdict never says so: it does not know the build.
    fn show_fits(&mut self) {
        let min_sell = exilekit::stash_jobs::options(&self.data_dir).min_sell;
        for d in &mut self.items {
            d.fit = self.fits.kept.get(&d.item.text).flatten().cloned();
            if d.fit.as_ref().is_some_and(Fit::better) {
                d.item.verdict = Some("EQUIP".into());
            } else if d.item.verdict.as_deref() == Some("EQUIP") {
                let verdict = d.item.worth.map_or("CHECK", |worth| if worth >= min_sell { "SELL" } else { "KEEP" });
                d.item.verdict = Some(verdict.into());
            }
        }
    }

    /// What the item of the price panel does on the character; asks for it when that is not known.
    pub(super) fn fit_one(&mut self, text: &str) -> OnYou {
        if !fits::measurable(&parse(text)) {
            return OnYou::Unknown;
        }
        self.read_build();
        match self.fits.kept.get(text) {
            Some(known) => known.cloned().map_or(OnYou::Unknown, OnYou::Known),
            None if self.fits.xml.is_none() => OnYou::Unknown,
            None => {
                self.ask_fits(What::Items { texts: vec![text.to_owned()], now: true });
                OnYou::Measuring
            }
        }
    }

    pub(super) fn take_fits(&mut self, build: &str, found: Vec<(String, Option<Fit>)>) {
        if build != self.fits.kept.build() {
            return;
        }
        {
            let mut panel = self.panel.lock().unwrap();
            if let Some((_, fit)) = found.iter().find(|(text, _)| panel.shows(text)) {
                panel.on_you = fit.clone().map_or(OnYou::Unknown, OnYou::Known);
                self.panel_open_requested = true;
            }
        }
        self.fits.problem.clear();
        let _ = self.fits.kept.add(found);
        let before: Vec<_> = self.items.iter().map(|d| d.item.verdict.clone()).collect();
        self.show_fits();
        if before.iter().zip(&self.items).any(|(old, d)| *old != d.item.verdict) {
            self.frames = None;
            self.rebuild_tab_picture();
        }
    }

    pub(super) fn fits_failed(&mut self, build: &str, why: String) {
        if build != self.fits.kept.build() {
            return;
        }
        let mut panel = self.panel.lock().unwrap();
        if panel.on_you == OnYou::Measuring {
            panel.on_you = OnYou::Failed(why.clone());
            self.panel_open_requested = panel.visible;
        }
        drop(panel);
        self.fits.asked.clear();
        self.fits.problem = why;
    }

    /// For the line above the stash: how many are still measured, or why none is.
    pub(super) fn fits_note(&self) -> String {
        if !self.fits.problem.is_empty() {
            return format!("not measured on your character: {}", self.fits.problem);
        }
        match self.items.iter().filter(|d| self.fits.asked.contains(&bare(&d.item.text)) && self.fits.kept.get(&d.item.text).is_none()).count() {
            0 => String::new(),
            left => format!("measuring {left} on your character"),
        }
    }

    /// Asks Path of Building for the skills of the build, for the Settings.
    pub fn ask_skills(&mut self) {
        self.read_build();
        if self.fits.xml.is_some() && self.fits.skills_of != self.fits.kept.build() {
            self.fits.skills_of = self.fits.kept.build().to_owned();
            self.ask_fits(What::Skills);
        }
    }

    /// The settings were saved or the character was imported.
    pub fn settings_changed(&mut self) {
        if let Ok(settings) = Settings::of(&self.settings.home) {
            self.settings = settings;
        }
        self.fits.problem.clear();
        self.read_items();
        self.ask_skills();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use exilekit::{config, measure::FIELDS, stash_jobs};
    use serde_json::json;
    use std::collections::BTreeMap;

    const RING: &str = "Item Class: Rings\nRarity: Rare\nDire Loop\nRuby Ring\n--------\nItem Level: 80\n--------\n+30 to maximum Life";

    struct Better;

    impl Runner for Better {
        fn run(&mut self, script: &str, _: &[u8], _: &BTreeMap<String, String>) -> Result<String, String> {
            if script == "skills.lua" {
                return Ok("skill\t1\t1\tSpark\tx\t90\t0".into());
            }
            let row = |n: usize, dps: i32| {
                let mut all = vec![dps, 100, 75, 75, 75];
                all.resize(FIELDS.len(), 0);
                format!("item\t{n}\tRing 1\t{}", all.iter().map(i32::to_string).collect::<Vec<_>>().join("\t"))
            };
            Ok([row(0, 100), row(1, 120)].join("\n"))
        }
    }

    fn stash(home: &std::path::Path, engine: OpenEngine) -> StashState {
        std::fs::create_dir_all(home.join("data")).unwrap();
        let config = json!({"league": "Test", "build": "Mine", "skills": ["Spark"]});
        config::write(&home.join("config.json"), config.as_object().unwrap()).unwrap();
        std::fs::write(home.join("data/stash_open.txt"), format!("===== tab 0,0 1x1 =====\n{RING}\n")).unwrap();
        let mut st = StashState::open(Settings::of(home).unwrap());
        st.checking = false;
        st.fits.open_build = |_| Ok(b"<Build level=\"90\"/>".to_vec());
        st.fits.open_engine = engine;
        st.tab = stash_jobs::tabs(&st.base_scan)[0].0.clone();
        st
    }

    fn until(st: &mut StashState, done: impl Fn(&StashState) -> bool) {
        // by time and not by rounds: a busy computer can stand still for seconds
        let begun = std::time::Instant::now();
        while begun.elapsed() < Duration::from_secs(60) {
            st.tick();
            if done(st) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("it did not happen");
    }

    #[test]
    fn the_stash_shows_what_is_better_and_forgets_what_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let mut st = stash(dir.path(), |_| Ok(Box::new(Better)));
        st.read_items();
        assert!(st.idle_bar_text().contains("measuring 1 on your character"));
        until(&mut st, |st| st.items[0].fit.is_some());
        assert_eq!(st.items[0].item.verdict.as_deref(), Some("EQUIP"));
        assert!(!st.idle_bar_text().contains("measuring"));

        // known from now on, without Path of Building
        let mut again = stash(dir.path(), |_| Err("not needed".into()));
        again.read_items();
        assert_eq!(again.items[0].item.verdict.as_deref(), Some("EQUIP"));

        // a verdict that was saved for another build does not stay
        again.fits.kept = Kept::default();
        again.show_fits();
        assert_eq!(again.items[0].item.verdict.as_deref(), Some("CHECK"));
    }

    #[test]
    fn the_panel_gets_only_the_answer_about_its_own_item() {
        let dir = tempfile::tempdir().unwrap();
        let mut st = stash(dir.path(), |_| Ok(Box::new(Better)));
        let on_you = st.fit_one(RING);
        assert_eq!(on_you, OnYou::Measuring);
        {
            let mut panel = st.panel.lock().unwrap();
            panel.show_item("another item", vec![]);
            panel.on_you = OnYou::Measuring;
        }
        until(&mut st, |st| st.fits.kept.get(RING).is_some());
        assert_eq!(st.panel.lock().unwrap().on_you, OnYou::Measuring);
        assert!(matches!(st.fit_one(RING), OnYou::Known(fit) if fit.better()));
        assert_eq!(st.fit_one("Item Class: Waystones\nRarity: Rare\nX\nWaystone (Tier 15)"), OnYou::Unknown);
    }

    #[test]
    fn a_failure_is_told_and_tried_again_after_a_change() {
        let dir = tempfile::tempdir().unwrap();
        let mut st = stash(dir.path(), |_| Err("no engine".into()));
        st.read_items();
        until(&mut st, |st| st.idle_bar_text().contains("no engine"));
        st.read_items();
        assert!(st.fits.asked.is_empty(), "it is not asked again and again");
        st.settings_changed();
        assert!(!st.fits.asked.is_empty());
    }

    #[test]
    fn the_settings_get_the_skills_of_the_build() {
        let dir = tempfile::tempdir().unwrap();
        let mut st = stash(dir.path(), |_| Ok(Box::new(Better)));
        st.ask_skills();
        until(&mut st, |st| !st.fits.skills.is_empty());
        assert_eq!(st.fits.skills, [("Spark".to_owned(), 90.0)]);
        use crate::pages::toggled_skill;
        assert_eq!(toggled_skill("Spark, Arc", "Spark"), "Arc");
        assert_eq!(toggled_skill("Arc", "Spark"), "Arc, Spark");
    }
}
