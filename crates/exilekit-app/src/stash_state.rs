// SPDX-License-Identifier: AGPL-3.0-only
//! Full Stash page state: tabs, items, filtering, sorting, picture painting, marks, undo,
//! Alt+E price check + remnant choice reader, background workers, and `Upkeep` integration.
mod fits;
mod remnants;
mod view;
use crate::{
    look::{IconBank, LocalRates, ProgressBar, Rates, pob_install_dir, to_render_image},
    overlay::{self, ScreenBox},
    price_panel::PricePanelState,
    price_tags::{self, ChoiceRow, PriceTagsState, StripImage},
    upkeep::{self, Upkeep, UpkeepAction},
};
use exilekit::{
    config::{self, Settings},
    items::is_item,
    one,
    stash_grid::Grid,
    stash_hand::Collector,
    stash_icons,
    stash_jobs::{self, ALL, Options},
    stash_paint,
    stash_run::{self, Job, Work},
    stash_tab::{self, GROUPS, StashItem, listed_price, money},
    store,
    trade::{self, Market, World, sales::Ledger},
};
pub use fits::OnYou;
use gpui::RenderImage;
use image::{DynamicImage, RgbImage};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc::{self, Receiver, Sender},
};
pub use view::StashContextMenu;
pub(crate) use view::StashView;

/// Who starts what the buttons start, on the board.
const WINDOW: &str = "the stash window";
/// Seconds between two looks whether the prices of poe.ninja are still fresh.
const WARM: f64 = 600.0;

pub const STASH_BUTTONS: &[(&str, &str)] = &[
    ("Import public tabs", "Reads every item in your public stash tabs from the trade site."),
    ("Collect a tab", "PrintScreen in the game, then Ctrl+C on each item in the open tab."),
    ("Price this tab", "Looks up every item in this tab on the trade site."),
    ("Price all tabs", "Prices every tab with unpriced items in the background."),
    ("Price on Alt+E", "While on, pressing the price key in the game prices the item under the mouse or shows remnant choice prices."),
    ("Stop", "Stops the running background job while keeping everything priced so far."),
    ("List / Picture", "Switches between the picture of the stash tab and the sortable list."),
    ("Legend", "Shows what each colour and verdict means."),
    ("+ New tab", "Creates a new empty stash tab for collecting items by hand."),
];

pub const LIST_COLUMNS: &[(&str, &str, f32)] = &[
    ("price", "Price", 110.0),
    ("listed", "Listed for", 100.0),
    ("item", "Item", 300.0),
    ("tab", "Tab", 110.0),
    ("class", "Class", 130.0),
    ("verdict", "What to do", 170.0),
];

#[derive(Debug, Clone)]
pub struct DisplayItem {
    pub item: StashItem,
    pub tab: String,
    pub scan_path: PathBuf,
    pub prices_path: PathBuf,
    /// What it would do on the character.
    pub fit: Option<exilekit::character::fits::Fit>,
}

#[derive(Debug, Clone)]
pub struct TakenOff {
    pub tab: String,
    pub scan_path: PathBuf,
    pub item: StashItem,
    pub how: String,
    pub sale_key: Option<String>,
}

pub enum StashEvent {
    Progress {
        done: usize,
        total: usize,
        words: String,
    },
    Finished {
        kind: String,
        message: String,
    },
    /// What is known of an item while it is searched.
    OneKnown {
        text: String,
        entry: Value,
    },
    OneResult {
        text: String,
        entry: Value,
        over: bool,
    },
    OneFailed {
        text: String,
        err: String,
        over: bool,
    },
    ChoicesRead {
        seq: u64,
        rows: Vec<ChoiceRow>,
        rates: Rates,
        err: Option<String>,
    },
    CraftPlan {
        text: String,
        plan: String,
    },
    TabsChanged,
    /// The pictures of orbs and pages were fetched.
    Icons,
    /// What items do on the character of this build.
    Fits {
        build: String,
        found: Vec<(String, Option<exilekit::character::fits::Fit>)>,
    },
    FitsFailed {
        build: String,
        why: String,
    },
    DamageSkills {
        build: String,
        skills: Vec<(String, f64)>,
    },
}

#[derive(PartialEq)]
struct FrameKey {
    group: String,
    search: String,
    pinned: Option<usize>,
    colors: stash_paint::ColorMap,
}

pub struct StashState {
    pub settings: Settings,
    pub data_dir: PathBuf,
    pub base_scan: PathBuf,
    pub icons_dir: PathBuf,
    pub wealth_file: PathBuf,
    pub board_path: PathBuf,
    pub cut_off_path: PathBuf,
    pub icons: IconBank,
    pub tab: String,
    pub tab_names: Vec<String>,
    pub items: Vec<DisplayItem>,
    pub rates: Rates,
    pub tab_notes: Vec<String>,
    pub group: String,
    pub search: String,
    pub listing_mode: bool,
    pub sort_by: String,
    pub sort_desc: bool,
    pub hovered: Option<usize>,
    pub pinned: Option<usize>,
    pub legend_open: bool,
    pub colors: stash_paint::ColorMap,
    grid_enabled: bool,
    background: Option<stash_paint::TabBackground>,
    frames: Option<FrameKey>,
    pub tab_grid: Option<Grid>,
    pub tab_render: Option<Arc<RenderImage>>,
    pub tab_scale: f64,
    pub tab_at: (i32, i32),
    pub plans: HashMap<String, String>,
    pub taken_off: Vec<TakenOff>,
    pub message: String,
    pub bar: ProgressBar,
    pub running_kind: Option<String>,
    pub cancel_flag: Arc<AtomicBool>,
    pub collector: Option<Collector>,
    pub checking: bool,
    pub checking_again: bool,
    pub key_label: String,
    pub key_vks: Vec<u16>,
    pub key_down: bool,
    pub key_wanted: Option<f64>,
    pub last_clip_seq: u32,
    pub sight_at: Option<f64>,
    pub panel: Arc<Mutex<PricePanelState>>,
    pub panel_game_hwnd: usize,
    pub panel_open_requested: bool,
    pub choices: PriceTagsState,
    pub follows_list: bool,
    pub strip_prev: Option<StripImage>,
    pub list_drift: i32,
    pub ocr_seq: u64,
    pub ocr_latest: Arc<AtomicU64>,
    pub ocr_tx: Option<Sender<remnants::Shot>>,
    choices_asked: remnants::Asked,
    /// Since when the list is shown and how often it was read again.
    reads_again: Option<(f64, usize)>,
    /// How far the list was scrolled when it was last read.
    read_at: i32,
    /// Why no list was read, until it is clear whether an item was meant.
    no_list: Option<String>,
    note_until: Option<f64>,
    pub fits: fits::Fits,
    pub upkeep: Upkeep,
    /// When to look next whether something is due; None until begin_upkeep().
    upkeep_at: Option<f64>,
    warmed: f64,
    /// An agent or the command line runs a job; looked at every two seconds.
    outside: bool,
    looked: f64,
    /// Makes the market; tests give one without a network.
    pub open_market: fn(&Settings) -> trade::Result<Market>,
    pub ev_tx: Sender<StashEvent>,
    pub ev_rx: Receiver<StashEvent>,
}

impl StashState {
    pub fn open(settings: Settings) -> Self {
        Self::load(settings, true)
    }

    fn load(settings: Settings, grid_enabled: bool) -> Self {
        let data_dir = settings.home.join("data");
        let base_scan = stash_run::open_file(&data_dir);
        let icons_dir = data_dir.join("icons");
        let wealth_file = data_dir.join("wealth");
        let board_path = stash_run::board_file(&data_dir);
        let cut_off_path = data_dir.join("cut_off");
        let icons = IconBank::load(&icons_dir);
        let opts = stash_jobs::options(&data_dir);
        let (key_label, _) = stash_jobs::price_key(&data_dir);
        let key_vks = overlay::parse_keys(&key_label);
        let (ev_tx, ev_rx) = mpsc::channel();

        let mut colors = stash_paint::ColorMap::new();
        if let Some(obj) = opts.extra.get("colors").and_then(Value::as_object) {
            for (k, v) in obj {
                if let Some(s) = v.as_str()
                    && s.starts_with('#')
                    && s.len() == 7
                {
                    colors.insert(k.clone(), s.to_owned());
                }
            }
        }
        let mut st = StashState {
            settings,
            data_dir: data_dir.clone(),
            base_scan,
            icons_dir,
            wealth_file,
            board_path,
            cut_off_path,
            icons,
            tab: ALL.to_owned(),
            tab_names: vec![ALL.to_owned()],
            items: vec![],
            rates: Rates::new(),
            tab_notes: vec![],
            group: "All".into(),
            search: String::new(),
            listing_mode: false,
            sort_by: "price".into(),
            sort_desc: true,
            hovered: None,
            pinned: None,
            legend_open: false,
            colors,
            grid_enabled,
            background: None,
            frames: None,
            tab_grid: None,
            tab_render: None,
            tab_scale: 1.0,
            tab_at: (0, 0),
            plans: HashMap::new(),
            taken_off: vec![],
            message: String::new(),
            bar: ProgressBar::default(),
            running_kind: None,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            collector: None,
            checking: true,
            checking_again: false,
            key_label,
            key_vks,
            key_down: false,
            key_wanted: None,
            last_clip_seq: overlay::clipboard_change(),
            sight_at: None,
            panel: Arc::new(Mutex::new(PricePanelState::load_with_options(&data_dir))),
            panel_game_hwnd: 0,
            panel_open_requested: false,
            choices: PriceTagsState::default(),
            follows_list: false,
            strip_prev: None,
            list_drift: 0,
            ocr_seq: 0,
            ocr_latest: Arc::new(AtomicU64::new(0)),
            ocr_tx: None,
            choices_asked: remnants::Asked::default(),
            reads_again: None,
            read_at: 0,
            no_list: None,
            note_until: None,
            fits: fits::Fits::default(),
            upkeep: Upkeep::new(),
            upkeep_at: None,
            warmed: 0.0,
            outside: false,
            looked: 0.0,
            open_market: Market::open,
            ev_tx,
            ev_rx,
        };
        st.reload_tabs();
        let saved_tab = opts.extra.get("tab").and_then(Value::as_str).map(str::to_owned);
        let initial = saved_tab.filter(|t| st.tab_names.contains(t)).or_else(|| st.tab_names.get(1).cloned()).unwrap_or_else(|| ALL.to_owned());
        st.open_tab(&initial);
        st
    }

    /// Open stash state with live Win32 click-through overlay for remnant choice price tags.
    pub fn open_with_overlay(settings: Settings) -> Self {
        let mut st = Self::load(settings, false);
        let mut tags = PriceTagsState::with_overlay();
        tags.orbs = st.icons.raw_orbs.clone();
        st.choices = tags;
        st
    }

    /// Fetches the pictures of orbs and pages that are not there yet, beside the window.
    pub(crate) fn fetch_icons(&self) {
        if stash_icons::missing(&self.icons_dir).is_empty() {
            return;
        }
        let (settings, folder, open, tx) = (self.settings.clone(), self.icons_dir.clone(), self.open_market, self.ev_tx.clone());
        std::thread::spawn(move || {
            let _ = open(&settings).and_then(|mut market| stash_icons::fetch(&folder, &mut market));
            let _ = tx.send(StashEvent::Icons);
        });
    }

    pub fn open_trade_page(&mut self, text: &str, chosen: Option<&[(String, Option<f64>)]>) {
        let parsed = exilekit::items::parse(text);
        match Market::open(&self.settings).and_then(|mut m| one::link(&mut m, &parsed, chosen)) {
            Ok(url) => {
                overlay::open_url(&url);
            }
            Err(err) => {
                self.message = err.to_string();
            }
        }
    }

    pub fn choices_for_text(&self, text: &str) -> Vec<(String, Option<f64>, bool)> {
        let parsed = exilekit::items::parse(text);
        Market::open(&self.settings).and_then(|mut m| one::choices(&mut m, &parsed)).unwrap_or_default()
    }

    pub fn start_craft_plan(&mut self, idx: usize) {
        if self.running_kind.is_some() {
            return;
        }
        let Some(d) = self.items.get(idx).cloned() else { return };
        let pob_dir = pob_install_dir(&self.settings.home);
        if !exilekit::pob_engine::installed(&pob_dir) {
            self.message = "Crafting plan needs Path of Building 2 installed.".into();
            return;
        }
        self.running_kind = Some("plan".into());
        self.cancel_flag = Arc::default();
        let stop = self.cancel_flag.clone();
        let tx = self.ev_tx.clone();
        let settings = self.settings.clone();
        let opts = stash_jobs::options(&self.data_dir);
        let text = d.item.text.clone();
        let worth = d.item.worth;
        self.bar.show("Planning crafting...", 0.05, 1.0);
        let _ = std::thread::Builder::new().name("craft-plan".into()).spawn(move || {
            let res = (|| -> Result<String, String> {
                let lua_dir = settings.home.join("lua");
                let cache_dir = settings.home.join("data").join("pob_cache");
                let mut eng = exilekit::pob_engine::Engine::open(&pob_dir, &lua_dir, &cache_dir)?;
                let xml = exilekit::builds::chosen(&settings)?;
                let mut market = Market::open(&settings).map_err(|e| e.to_string())?;
                market.site.stop = Some(stop);
                exilekit::crafting::sell_plan::value(&mut eng, &xml, &mut market, &text, opts.max_cost, worth, 4, &settings)
            })();
            match res {
                Ok(plan) => {
                    let _ = tx.send(StashEvent::CraftPlan { text, plan });
                    let _ = tx.send(StashEvent::Finished { kind: "plan".into(), message: "crafting plan ready".into() });
                }
                Err(err) => {
                    let _ = tx.send(StashEvent::CraftPlan { text, plan: format!("No plan: {err}") });
                    let _ = tx.send(StashEvent::Finished { kind: "plan".into(), message: format!("no plan: {err}") });
                }
            }
        });
    }

    pub fn reload_tabs(&mut self) {
        let mut names = vec![ALL.to_owned()];
        for (name, _) in stash_jobs::tabs(&self.base_scan) {
            names.push(name);
        }
        self.tab_names = names;
        if !self.tab_names.contains(&self.tab) {
            self.tab = self.tab_names.get(1).cloned().unwrap_or_else(|| ALL.to_owned());
        }
    }

    /// Puts a tab where another one is; the others move up. The order is kept.
    pub fn move_tab(&mut self, name: &str, target: &str) {
        let place = |names: &[String], name: &str| names.iter().position(|n| n == name);
        let (Some(from), Some(to)) = (place(&self.tab_names, name), place(&self.tab_names, target)) else { return };
        if from == to || name == ALL || target == ALL {
            return;
        }
        let moved = self.tab_names.remove(from);
        self.tab_names.insert(to, moved);
        if let Err(error) = stash_jobs::arrange(&self.base_scan, &self.tab_names) {
            self.message = format!("the order of the tabs was not saved: {error}");
        }
        self.reload_tabs();
    }

    pub fn open_tab(&mut self, name: &str) {
        self.reload_tabs();
        if !self.tab_names.iter().any(|n| n == name) {
            return;
        }
        self.tab = name.to_owned();
        self.hovered = None;
        self.pinned = None;
        if self.tab == ALL {
            self.listing_mode = true;
        }
        self.read_items();
        let mut m = Map::new();
        m.insert("tab".into(), json!(self.tab));
        let _ = stash_jobs::remember(&self.data_dir, &m);
    }

    pub fn read_items(&mut self) {
        // A tab reload can change positions, artwork and verdicts even when the name is unchanged.
        self.background = None;
        self.frames = None;
        self.tab_render = None;
        self.tab_grid = None;
        self.items.clear();
        self.rates.clear();
        self.tab_notes.clear();
        let tabs_list = stash_jobs::tabs(&self.base_scan);
        let default_prices = stash_run::details_file(&self.data_dir);
        let wanted: Vec<(String, PathBuf, PathBuf)> = if self.tab == ALL {
            tabs_list.into_iter().map(|(n, (s, p))| (n, s, p.unwrap_or_else(|| default_prices.clone()))).collect()
        } else if let Some((_, (s, p))) = tabs_list.into_iter().find(|(n, _)| n == &self.tab) {
            vec![(self.tab.clone(), s, p.unwrap_or_else(|| default_prices.clone()))]
        } else {
            vec![]
        };

        for (name, scan_path, prices_path) in wanted {
            let Ok((rows, rates, notes)) = stash_tab::load(&scan_path, &prices_path) else { continue };
            for (k, v) in rates {
                self.rates.entry(k).or_insert(v);
            }
            if self.tab != ALL {
                self.tab_notes.extend(notes);
            }
            for item in rows {
                self.items.push(DisplayItem { item, tab: name.clone(), scan_path: scan_path.clone(), prices_path: prices_path.clone(), fit: None });
            }
        }
        self.fit_items();
        self.rebuild_tab_picture();
    }

    pub fn idle_bar_text(&self) -> String {
        let priced = self.items.iter().filter(|d| d.item.state.is_empty() || d.item.state == "done").count();
        let count_part = if self.items.is_empty() { String::new() } else { format!("{priced} of {} priced", self.items.len()) };
        [count_part, self.fits_note(), self.message.clone()].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" | ")
    }

    pub fn tab_summary(&self) -> String {
        let mut parts = vec![];
        if !self.items.is_empty() {
            let raw: Vec<_> = self.items.iter().map(|d| d.item.clone()).collect();
            parts.push(stash_tab::total(&raw, &self.rates));
        }
        parts.extend(self.tab_notes.iter().cloned());
        parts.join(" | ")
    }

    pub(crate) fn enable_grid(&mut self) {
        self.grid_enabled = true;
        self.rebuild_tab_picture();
    }

    pub fn rebuild_tab_picture(&mut self) {
        if !self.grid_enabled {
            return;
        }
        if self.tab == ALL {
            self.background = None;
            self.frames = None;
            self.tab_render = None;
            self.tab_grid = None;
            return;
        }
        let key = FrameKey { group: self.group.clone(), search: self.search.clone(), pinned: self.pinned, colors: self.colors.clone() };
        if self.frames.as_ref() == Some(&key) {
            return;
        }
        if self.background.is_none() {
            let Some((_, (scan_path, _))) = stash_jobs::tabs(&self.base_scan).into_iter().find(|(n, _)| n == &self.tab) else { return };
            let raw_items: Vec<_> = self.items.iter().map(|d| d.item.clone()).collect();
            let Ok((pic, grid)) = stash_paint::tab_picture(&scan_path, &raw_items, None) else { return };
            let base = stash_paint::TabBackground::new(&pic, grid, (900, 900));
            self.tab_grid = Some(grid);
            self.tab_scale = base.scale;
            self.tab_at = base.at;
            self.background = Some(base);
        }
        let Some(base) = &self.background else { return };
        let shown = |item: &StashItem| stash_tab::in_group(item, &self.group) && stash_tab::matches(item, &self.search);
        let painted = base.frames(self.items.iter().map(|d| &d.item), shown, self.pinned, &self.colors);
        self.frames = Some(key);
        self.tab_render = Some(to_render_image(DynamicImage::ImageRgb8(painted).to_rgba8()));
    }

    pub fn color_hex_for(&self, verdict: Option<&str>) -> String {
        stash_paint::colour_hex_custom(verdict, &self.colors).to_owned()
    }

    pub fn color_u32_for(&self, verdict: Option<&str>) -> u32 {
        let hex_s = stash_paint::colour_hex_custom(verdict, &self.colors).trim_start_matches('#');
        u32::from_str_radix(hex_s, 16).unwrap_or(0x8d929c)
    }

    pub fn set_color(&mut self, key: &str, hex_col: &str) {
        if !hex_col.starts_with('#') || hex_col.len() != 7 {
            return;
        }
        self.colors.insert(key.to_owned(), hex_col.to_owned());
        let mut m = Map::new();
        m.insert("colors".into(), json!(self.colors));
        let _ = stash_jobs::remember(&self.data_dir, &m);
        self.rebuild_tab_picture();
    }

    pub fn reset_colors(&mut self) {
        self.colors.clear();
        let mut m = Map::new();
        m.insert("colors".into(), json!(self.colors));
        let _ = stash_jobs::remember(&self.data_dir, &m);
        self.rebuild_tab_picture();
    }

    pub fn shown_indices(&self) -> Vec<usize> {
        let mut out: Vec<usize> = self.items.iter().enumerate().filter(|(_, d)| self.item_matches(d)).map(|(i, _)| i).collect();
        let desc = self.sort_desc;
        match self.sort_by.as_str() {
            "listed" => out.sort_by(|&a, &b| {
                let (la, lb) = (listed_price(&self.items[a].item).unwrap_or(-1.0), listed_price(&self.items[b].item).unwrap_or(-1.0));
                if desc { lb.total_cmp(&la) } else { la.total_cmp(&lb) }
            }),
            "item" => out.sort_by(|&a, &b| {
                let (na, nb) = (self.items[a].item.title.to_ascii_lowercase(), self.items[b].item.title.to_ascii_lowercase());
                if desc { nb.cmp(&na) } else { na.cmp(&nb) }
            }),
            "tab" => out.sort_by(|&a, &b| if desc { self.items[b].tab.cmp(&self.items[a].tab) } else { self.items[a].tab.cmp(&self.items[b].tab) }),
            "class" => {
                out.sort_by(|&a, &b| if desc { self.items[b].item.class.cmp(&self.items[a].item.class) } else { self.items[a].item.class.cmp(&self.items[b].item.class) })
            }
            "verdict" => out.sort_by(|&a, &b| {
                let (va, vb) = (self.items[a].item.verdict.as_deref().unwrap_or(""), self.items[b].item.verdict.as_deref().unwrap_or(""));
                if desc { vb.cmp(va) } else { va.cmp(vb) }
            }),
            _ => out.sort_by(|&a, &b| {
                let (wa, wb) = (self.items[a].item.worth.unwrap_or(-1.0), self.items[b].item.worth.unwrap_or(-1.0));
                if desc { wb.total_cmp(&wa) } else { wa.total_cmp(&wb) }
            }),
        }
        out
    }

    pub fn item_matches(&self, d: &DisplayItem) -> bool {
        stash_tab::in_group(&d.item, &self.group) && stash_tab::matches(&d.item, &self.search)
    }

    pub fn group_counts(&self) -> Vec<(&'static str, usize)> {
        GROUPS.iter().map(|(name, _)| (*name, self.items.iter().filter(|d| stash_tab::in_group(&d.item, name)).count())).collect()
    }

    pub fn sort_list_by(&mut self, col: &str) {
        if self.sort_by == col {
            self.sort_desc = !self.sort_desc;
        } else {
            self.sort_by = col.to_owned();
            self.sort_desc = matches!(col, "price" | "listed");
        }
    }

    pub fn escape(&mut self) {
        if !self.search.is_empty() {
            self.search.clear();
            self.rebuild_tab_picture();
        } else if self.pinned.is_some() {
            self.pinned = None;
            self.rebuild_tab_picture();
        }
    }

    /// Arrow-key navigation between cells in the open stash tab.
    pub fn step_arrow(&mut self, dr: i32, dc: i32) {
        let Some(cur_idx) = self.pinned else {
            self.pinned = self.shown_indices().first().copied();
            self.rebuild_tab_picture();
            return;
        };
        let Some(cur_cell) = self.items.get(cur_idx).map(|d| d.item.cell) else { return };
        let (cr, cc) = (cur_cell.0 as i32, cur_cell.1 as i32);
        let mut best: Option<(i32, usize)> = None;
        for idx in self.shown_indices() {
            if idx == cur_idx {
                continue;
            }
            let cell = self.items[idx].item.cell;
            let (nr, nc) = (cell.0 as i32 - cr, cell.1 as i32 - cc);
            let along = nr * dr + nc * dc;
            if along <= 0 {
                continue;
            }
            let aside = (nr * dc - nc * dr).abs();
            let dist = along * 10 + aside * 30;
            if best.is_none_or(|(bd, _)| dist < bd) {
                best = Some((dist, idx));
            }
        }
        if let Some((_, idx)) = best {
            self.pinned = Some(idx);
            self.rebuild_tab_picture();
        }
    }

    pub fn next_tab(&mut self, delta: isize) {
        if self.tab_names.len() <= 1 {
            return;
        }
        let pos = self.tab_names.iter().position(|n| n == &self.tab).unwrap_or(0) as isize;
        let len = self.tab_names.len() as isize;
        let next = (pos + delta).rem_euclid(len) as usize;
        let target = self.tab_names[next].clone();
        self.open_tab(&target);
    }

    pub fn copy_price_note(&mut self, idx: usize) -> Option<String> {
        let d = self.items.get(idx)?;
        let val = d.item.learned.price.or(d.item.worth)?;
        let note = stash_jobs::price_note(val, &self.rates);
        overlay::set_clipboard_text(&note);
        self.message = format!("Copied {note}");
        Some(note)
    }

    pub fn mark_item(&mut self, idx: usize, state: &str, price_ex: Option<f64>, leaves: bool) {
        let Some(d) = self.items.get(idx).cloned() else { return };
        let pob_dir = pob_install_dir(&self.settings.home);
        let Ok(mut ledger) = Ledger::new(&self.data_dir, &self.settings.league, &pob_dir, Arc::new(World)) else {
            return;
        };
        let mut local_rates = LocalRates(self.rates.clone());
        let price_str = price_ex.map(|p| format!("{p} ex"));
        let _ = ledger.mark(&mut local_rates, &d.item.text, state, price_str.as_deref(), d.item.worth);
        if leaves {
            self.take_off_tab(idx, state);
        } else {
            self.read_items();
        }
    }

    pub fn take_off_tab(&mut self, idx: usize, how: &str) {
        let Some(d) = self.items.get(idx).cloned() else { return };
        if stash_tab::take_out(&d.scan_path, (d.item.cell.0, d.item.cell.1), how).unwrap_or(false) {
            self.taken_off.push(TakenOff { tab: d.tab.clone(), scan_path: d.scan_path.clone(), item: d.item.clone(), how: how.to_owned(), sale_key: None });
            self.pinned = None;
            self.read_items();
        }
    }

    pub fn bring_back(&mut self) -> bool {
        let Some(last) = self.taken_off.pop() else { return false };
        let _ = stash_tab::bring_back(&last.scan_path);
        if last.how == "sold" {
            let pob_dir = pob_install_dir(&self.settings.home);
            if let Ok(mut ledger) = Ledger::new(&self.data_dir, &self.settings.league, &pob_dir, Arc::new(World)) {
                let mut local_rates = LocalRates(self.rates.clone());
                let _ = ledger.mark(&mut local_rates, &last.item.text, "undo", None, None);
            }
        }
        self.read_items();
        true
    }

    pub fn create_tab(&mut self, name: &str) -> Result<String, String> {
        let created = stash_jobs::new_tab(&self.base_scan, name)?;
        self.reload_tabs();
        self.open_tab(&created);
        Ok(created)
    }

    pub fn remove_tab(&mut self, name: &str) -> bool {
        if name == ALL || self.running_kind.is_some() {
            return false;
        }
        if stash_jobs::remove_tab(&self.base_scan, name, None).is_ok() {
            self.reload_tabs();
            self.read_items();
            true
        } else {
            false
        }
    }

    pub fn restore_removed_tab(&mut self) -> bool {
        if let Ok(name) = stash_jobs::restore_tab(&self.base_scan) {
            self.reload_tabs();
            self.open_tab(&name);
            true
        } else {
            false
        }
    }

    pub fn toggle_collect(&mut self) {
        if self.running_kind.is_some() {
            return;
        }
        if let Some(hand) = self.collector.take() {
            if self.checking_again {
                self.checking = true;
                self.checking_again = false;
            }
            let collected_count = hand.items.len();
            if hand.finish() {
                self.message = format!("{collected_count} items collected");
                self.read_items();
                if stash_jobs::options(&self.data_dir).price_after_collecting && !self.items.is_empty() {
                    self.start_price_tab();
                }
            } else {
                self.message = "nothing was copied; the earlier list is back".into();
            }
            return;
        }
        if self.tab == ALL {
            self.message = "open the tab to collect first, or a new one with +".into();
            return;
        }
        let tabs_list = stash_jobs::tabs(&self.base_scan);
        let Some((_, (scan_path, _))) = tabs_list.into_iter().find(|(n, _)| n == &self.tab) else { return };
        self.checking_again = self.checking;
        self.cancel_choices();
        self.checking = false;
        self.collector = Collector::new(&scan_path, (2560, 1440)).ok();
        self.last_clip_seq = overlay::clipboard_change();
        self.message = "In the game, with the stash open: press PrintScreen (for the picture), then Ctrl+C on each item.".into();
    }

    pub fn toggle_price_check(&mut self) {
        if self.collector.is_some() {
            return;
        }
        self.checking = !self.checking;
        self.key_wanted = None;
        self.sight_at = None;
        if self.checking {
            self.last_clip_seq = overlay::clipboard_change();
            self.message = format!("hover an item in the game and press {}: its price is shown there", self.key_label);
        } else {
            self.panel.lock().unwrap().visible = false;
            self.cancel_choices();
            self.message = format!("price on {} is off", self.key_label);
        }
    }

    fn start_job(&mut self, work: Work, by: &str) {
        if self.running_kind.is_some() || self.collector.is_some() {
            return;
        }
        let job = match Job::start(&self.data_dir, work, by, store::now()) {
            Ok(job) => job,
            Err(why) => {
                self.message = why;
                return;
            }
        };
        let kind = job.kind;
        self.running_kind = Some(kind.into());
        self.cancel_flag = job.stop.clone();
        self.bar.show("Starting...", 0.0, 1.0);
        let (tx, settings, open) = (self.ev_tx.clone(), self.settings.clone(), self.open_market);
        let _ = std::thread::Builder::new().name(format!("stash-{kind}")).spawn(move || {
            let said = job.run(|| open(&settings), &stash_icons::download, &|done, total, words| {
                let _ = tx.send(StashEvent::Progress { done, total, words });
            });
            let _ = tx.send(StashEvent::TabsChanged);
            let (Ok(message) | Err(message)) = said;
            let _ = tx.send(StashEvent::Finished { kind: kind.into(), message });
        });
    }

    pub fn start_import_public(&mut self, account: String) {
        self.start_job(Work::Import { account, keep_away: false }, WINDOW);
    }

    /// Prices the open tab again, or what has no price yet in all of them.
    pub fn start_price_tab(&mut self) {
        if self.tab == ALL {
            return self.start_price_all();
        }
        self.start_job(Work::Price { tabs: vec![self.tab.clone()], only_new: false }, WINDOW);
    }

    pub fn start_price_all(&mut self) {
        self.start_job(Work::Price { tabs: vec![], only_new: true }, WINDOW);
    }

    /// What runs ends with the answer it waits for. Until then nothing else is started, so that no two jobs ask the site at once.
    pub fn stop_work(&mut self) {
        self.cancel_flag.store(true, Ordering::Release);
        self.upkeep.stopped(store::now());
        if self.running_kind.is_some() {
            self.bar.show("Stopping...", 0.0, 0.0);
        }
    }

    pub fn price_one(&mut self, text: String, chosen: Option<Vec<(String, Option<f64>)>>, fresh: bool, over: bool) {
        if self.running_kind.is_some() {
            let now = store::now();
            self.upkeep.give_way(&self.board_path, stash_jobs::running(&self.board_path, now).as_ref(), now);
        }
        let min_sell = stash_jobs::options(&self.data_dir).min_sell;
        let (settings, tx, open) = (self.settings.clone(), self.ev_tx.clone(), self.open_market);
        let prices_of_tab = self.items.iter().find(|d| d.item.text == text).map(|d| d.prices_path.clone());
        let _ = std::thread::Builder::new().name("price-one".into()).spawn(move || {
            let res = (|| -> Result<Value, String> {
                let mut market = open(&settings).map_err(|e| e.to_string())?;
                if over && !fresh && chosen.is_none() {
                    match one::glance(&market, &text, min_sell) {
                        (Some(entry), true) => return Ok(entry),
                        (Some(entry), false) => drop(tx.send(StashEvent::OneKnown { text: text.clone(), entry })),
                        (None, _) => {}
                    }
                }
                let entry = one::price(&mut market, &text, min_sell, chosen.as_deref(), fresh).map_err(|e| e.to_string())?;
                if let Some(path) = &prices_of_tab {
                    one::keep(&mut market, path, &entry).map_err(|e| e.to_string())?;
                }
                Ok(entry)
            })();
            let _ = tx.send(match res {
                Ok(entry) => StashEvent::OneResult { text, entry, over },
                Err(err) => StashEvent::OneFailed { text, err, over },
            });
        });
    }

    /// Tick handler (~30ms): drains worker events, polls Alt+E hotkey & clipboard, tracks remnant scroll, and runs upkeep.
    pub fn tick(&mut self) -> bool {
        let mut dirty = false;
        while let Ok(ev) = self.ev_rx.try_recv() {
            dirty = true;
            match ev {
                StashEvent::Progress { done, total, words } => {
                    self.bar.show(words, done as f64, total as f64);
                }
                StashEvent::Finished { kind, message } => {
                    self.running_kind = None;
                    self.message = message.clone();
                    self.bar.show(message, 0.0, 0.0);
                    if kind != "plan"
                        && let Some(next) = self.upkeep.ended(&stash_jobs::last_board(&self.board_path), store::now(), || new_public(&self.data_dir))
                    {
                        self.start_upkeep(next, upkeep::BY);
                    }
                }
                StashEvent::OneKnown { text, entry } => {
                    let mut panel = self.panel.lock().unwrap();
                    if panel.shows(&text) {
                        panel.show_price(&entry, &self.rates, Some("From before or from similar items. Searching..."));
                        self.panel_open_requested = true;
                    }
                }
                StashEvent::OneResult { text, entry, over } => {
                    let title = entry["title"].as_str().unwrap_or("item");
                    let w = entry["worth"].as_f64();
                    self.message = format!("{title}: {}", w.map_or_else(|| "no price".into(), |v| money(Some(v), &self.rates, false)));
                    if over {
                        // not when it was closed or shows another item by now
                        let mut panel = self.panel.lock().unwrap();
                        if panel.shows(&text) {
                            panel.show_price(&entry, &self.rates, None);
                            self.panel_open_requested = true;
                        }
                    } else {
                        self.read_items();
                    }
                }
                StashEvent::OneFailed { text, err, over } => {
                    self.message = format!("no price: {err}");
                    let mut panel = self.panel.lock().unwrap();
                    if over && panel.shows(&text) {
                        panel.say(&self.message);
                        self.panel_open_requested = true;
                    }
                }
                StashEvent::ChoicesRead { seq, rows, rates, err } => {
                    if seq != self.ocr_seq || !self.checking || (self.follows_list && (!self.choices.visible || self.choices.lost)) {
                        continue;
                    }
                    if rows.is_empty() {
                        let words = err.unwrap_or_else(|| "no list of a remnant on the screen".into());
                        if self.sight_at.is_some() {
                            self.no_list = Some(words);
                        } else if !self.follows_list {
                            self.say_no_list(&words);
                        } else {
                            self.choices.stop_waiting();
                        }
                    } else {
                        if !self.follows_list {
                            self.read_again_soon();
                        }
                        self.follows_list = true;
                        self.note_until = None;
                        self.panel.lock().unwrap().visible = false;
                        self.choices.show_choices(rows, rates, false, self.list_drift);
                    }
                }
                StashEvent::CraftPlan { text, plan } => {
                    self.plans.insert(text, plan);
                    self.message = "crafting plan ready".into();
                }
                StashEvent::TabsChanged => {
                    self.reload_tabs();
                    self.read_items();
                }
                StashEvent::Icons => {
                    self.icons = IconBank::load(&self.icons_dir);
                    self.choices.orbs = self.icons.raw_orbs.clone();
                }
                StashEvent::Fits { build, found } => self.take_fits(&build, found),
                StashEvent::FitsFailed { build, why } => self.fits_failed(&build, why),
                StashEvent::DamageSkills { build, skills } => {
                    if build == self.fits.kept.build() {
                        self.fits.skills = skills;
                    }
                }
            }
        }

        dirty |= self.follow_others(store::now());
        if let Some(at) = self.upkeep_at
            && store::now() >= at
        {
            self.upkeep_at = Some(store::now() + 60.0);
            self.upkeep_due(store::now());
        }

        // Poll Alt+E hotkey & clipboard
        if self.checking || self.collector.is_some() {
            if self.checking {
                self.poll_hotkey();
                self.poll_remnant_scroll();
            }
            let seq = overlay::clipboard_change();
            if seq != self.last_clip_seq {
                self.last_clip_seq = seq;
                if let Some(hand) = self.collector.as_mut() {
                    let (cx, cy) = overlay::cursor_pos();
                    if let Some(text) = overlay::clipboard_text()
                        && let Some(said) = hand.take_text(&text, (f64::from(cx), f64::from(cy)))
                    {
                        self.message = said;
                        dirty = true;
                    }
                } else if self.sight_at.is_some() {
                    self.sight_at = None;
                    if let Some(text) = overlay::clipboard_text() {
                        let clean = text.replace("\r\n", "\n");
                        let trimmed = clean.trim();
                        if is_item(trimmed) {
                            self.cancel_choices();
                            let mods = self.choices_for_text(trimmed);
                            let on_you = self.fit_one(trimmed);
                            {
                                let mut p = self.panel.lock().unwrap();
                                p.show_item(trimmed, mods);
                                p.set_searching("Searching...");
                                p.on_you = on_you;
                            }
                            self.panel_open_requested = true;
                            self.price_one(trimmed.to_owned(), None, false, true);
                            dirty = true;
                        }
                    }
                }
            }
            if let Some(t) = self.sight_at
                && store::now() - t > 0.5
            {
                self.sight_at = None;
                self.expect_list();
            }
        }
        self.end_note();
        self.choices.turn();
        dirty
    }

    fn poll_hotkey(&mut self) {
        let before = self.key_down;
        self.key_down = overlay::key_pressed(&self.key_vks);
        if self.key_down && !before && overlay::game().is_some() {
            self.key_wanted = Some(store::now());
            self.panel.lock().unwrap().visible = false;
            self.cancel_choices();
            self.warm_ocr();
            return;
        }
        let Some(wanted_at) = self.key_wanted else { return };
        if overlay::key_held(&self.key_vks) {
            return;
        }
        self.key_wanted = None;
        if store::now() - wanted_at > 2.0 {
            return;
        }
        let Some(box_) = overlay::game() else { return };
        let (fg, _) = overlay::front();
        self.panel_game_hwnd = fg;
        let left_w = box_.w.min((f64::from(box_.h) * 0.55).round() as i32);
        let shot = overlay::picture(ScreenBox::new(box_.x, box_.y, left_w, box_.h));
        self.last_clip_seq = overlay::clipboard_change();
        self.no_list = None;
        if let Some(picture) = shot {
            overlay::copy();
            self.sight_at = Some(store::now());
            self.choices.place(box_);
            self.list_drift = 0;
            self.strip_prev = None;
            if let Some(tx) = &self.ocr_tx {
                let _ = tx.send(remnants::Shot { seq: self.ocr_seq, picture, left: 0, high: box_.h, drift: 0, last: false });
            }
        }
    }

    fn poll_remnant_scroll(&mut self) {
        if !self.follows_list {
            return;
        }
        let Some(box_) = (if self.choices.visible { overlay::game() } else { None }) else {
            self.cancel_choices();
            return;
        };
        let Some(pic) = overlay::picture(price_tags::strip(box_)) else { return };
        let now_strip = price_tags::shrink(&pic);
        let mut moving = true;
        if let Some(prev) = &self.strip_prev {
            let (by, unlike) = price_tags::moved(prev, &now_strip, box_.h);
            self.list_drift += by;
            moving = by != 0;
            self.choices.move_to(self.list_drift, self.choices.lost || unlike > price_tags::LOST_THRESHOLD);
        }
        self.strip_prev = Some(now_strip);
        if !self.choices.lost {
            self.read_again(box_, moving);
        }
    }

    pub fn reload_options(&mut self, opts: &Options) {
        self.key_label = opts.price_key.clone();
        self.key_vks = overlay::parse_keys(&self.key_label);
    }

    /// Goes on with what was cut off when the app was last open, and from now on keeps the public tabs up to date.
    pub fn begin_upkeep(&mut self) {
        let now = store::now();
        self.upkeep_at = Some(now + 60.0);
        if stash_jobs::running(&self.board_path, now).is_some() {
            return;
        }
        let (board, auto) = (stash_jobs::last_board(&self.board_path), stash_jobs::options(&self.data_dir).auto_import);
        let new = || stash_run::new_items(&self.base_scan, &stash_run::details_file(&self.data_dir), false);
        if let Some((action, by)) = self.upkeep.check_resume(&self.cut_off_path, &board, auto, new, now) {
            self.start_upkeep(action, by);
        }
    }

    /// Reads the tabs again when a job that another program started has ended. Returns whether it did.
    fn follow_others(&mut self, now: f64) -> bool {
        if self.running_kind.is_some() || now - self.looked < 2.0 {
            return false;
        }
        self.looked = now;
        let before = std::mem::replace(&mut self.outside, stash_jobs::running(&self.board_path, now).is_some());
        if !before || self.outside {
            return false;
        }
        self.message = stash_jobs::last_board(&self.board_path)["says"].as_str().unwrap_or_default().to_owned();
        self.reload_tabs();
        self.read_items();
        true
    }

    /// Every minute: keeps the prices of poe.ninja fresh, and starts what is due if nobody needs the trade site now.
    pub fn upkeep_due(&mut self, now: f64) {
        if now - self.warmed >= WARM {
            self.warmed = now;
            let (settings, open) = (self.settings.clone(), self.open_market);
            let _ = std::thread::Builder::new().name("rates".into()).spawn(move || {
                // without new ones the old prices still serve
                let _ = open(&settings).and_then(|mut market| market.renew());
            });
        }
        let busy = self.running_kind.is_some() || self.collector.is_some() || stash_jobs::running(&self.board_path, now).is_some();
        let auto = stash_jobs::options(&self.data_dir).auto_import;
        let account = config::account(&self.settings.home);
        let (last_import, last_search) = (stash_jobs::last_import(&self.base_scan), stash_jobs::last_search(&self.data_dir));
        let new = || new_public(&self.data_dir);
        if let Some(action) = self.upkeep.due(now, busy, auto, &account, last_import, last_search, new) {
            self.start_upkeep(action, upkeep::BY);
        }
    }

    fn start_upkeep(&mut self, action: UpkeepAction, by: &str) {
        let work = match action {
            UpkeepAction::Import => Work::Import { account: config::account(&self.settings.home), keep_away: true },
            UpkeepAction::Price(tabs) => Work::Price { tabs, only_new: true },
        };
        self.start_job(work, by);
    }

    pub fn close(&mut self) {
        if let Some(kind) = &self.running_kind {
            if kind != "plan" {
                Upkeep::save_cut_off(&self.cut_off_path, &stash_jobs::last_board(&self.board_path), store::now());
            }
            self.cancel_flag.store(true, Ordering::Release);
        }
        if let Some(hand) = self.collector.take() {
            let _ = hand.finish();
        }
        self.cancel_choices();
    }
}

fn new_public(data: &Path) -> BTreeMap<String, usize> {
    stash_run::new_items(&stash_run::open_file(data), &stash_run::details_file(data), true)
}

#[test]
fn stash_reuses_only_current_frames() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = StashState::open(Settings::of(dir.path()).unwrap());
    let initial = state.tab_render.clone().unwrap();
    state.rebuild_tab_picture();
    assert!(Arc::ptr_eq(&initial, state.tab_render.as_ref().unwrap()));
    state.search = "ruby".into();
    state.rebuild_tab_picture();
    let filtered = state.tab_render.clone().unwrap();
    assert!(!Arc::ptr_eq(&initial, &filtered));
    state.read_items();
    assert!(!Arc::ptr_eq(&filtered, state.tab_render.as_ref().unwrap()));
    state.open_tab(ALL);
    assert!(state.tab_render.is_none() && state.background.is_none() && state.tab_grid.is_none());
}

#[test]
fn background_stash_defers_grid_until_first_visit() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = StashState::load(Settings::of(dir.path()).unwrap(), false);
    state.read_items();
    assert!(state.background.is_none() && state.tab_render.is_none());
    state.enable_grid();
    assert!(state.background.is_some() && state.tab_render.is_some());
}
