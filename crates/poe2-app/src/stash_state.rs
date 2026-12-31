// SPDX-License-Identifier: AGPL-3.0-only
//! Full Stash page state: tabs, items, filtering, sorting, picture painting, marks, undo,
//! Alt+E price check + remnant choice reader, background workers, and `Upkeep` integration.
//! Mirrors `stash.py`, `stash_list.py`, `stash_menu.py`, `stash_shown.py`, `stash_strip.py`, `stash_work.py`, `tab_view.py`.
use crate::{
    look::{AppClock, IconBank, LocalRates, ProgressBar, Rates, options_path, pob_install_dir, to_render_image},
    overlay::{self, ScreenBox},
    plate::{PlateRow, rows_from_affixes},
    price_panel::PricePanelState,
    price_tags::{self, ChoiceRow, PriceTagsState, StripImage},
    upkeep::{self, Upkeep, UpkeepAction},
};
use gpui::RenderImage;
use image::{DynamicImage, RgbImage};
use poe2::{
    affixes,
    config::Settings,
    items::{is_item, read_items},
    one, public_tabs,
    stash_grid::Grid,
    stash_hand::Collector,
    stash_icons,
    stash_jobs::{self, ALL, Board, Options},
    stash_paint,
    stash_tab::{self, GROUPS, StashItem, listed_price, money},
    trade::{Market, sales::Ledger},
    triage::{self, TriageOptions},
};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, Sender},
};
use std::time::{SystemTime, UNIX_EPOCH};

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

pub fn now_secs() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64()
}

#[derive(Debug, Clone)]
pub struct DisplayItem {
    pub item: StashItem,
    pub tab: String,
    pub scan_path: PathBuf,
    pub prices_path: PathBuf,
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
    Progress { done: usize, total: usize, words: String },
    Finished { kind: String, ok: bool, message: String },
    OneResult { text: String, entry: Value, over: bool, inside_tab: Option<String> },
    OneFailed { text: String, err: String, over: bool },
    ChoicesRead { seq: u64, rows: Vec<ChoiceRow>, rates: Rates, err: Option<String> },
    CraftPlan { text: String, plan: String },
    TabsChanged,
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
    pub tab_picture: Option<RgbImage>,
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
    pub answers: HashMap<String, (f64, Value)>,
    pub follows_list: bool,
    pub strip_prev: Option<StripImage>,
    pub list_drift: i32,
    pub ocr_seq: u64,
    pub ocr_tx: Option<Sender<(u64, RgbImage)>>,
    pub upkeep: Upkeep,
    pub ev_tx: Sender<StashEvent>,
    pub ev_rx: Receiver<StashEvent>,
}

impl StashState {
    pub fn open(settings: Settings) -> Self {
        let data_dir = settings.home.join("data");
        let base_scan = data_dir.join("stash_open.txt");
        let icons_dir = data_dir.join("icons");
        let wealth_file = data_dir.join("wealth");
        let board_path = data_dir.join("stash_job");
        let cut_off_path = data_dir.join("cut_off");
        let icons = IconBank::load(&icons_dir);
        let opts_path = options_path(&data_dir);
        let opts = stash_jobs::options(&opts_path);
        let (key_label, _) = stash_jobs::price_key(&opts_path);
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
            tab_picture: None,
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
            answers: HashMap::new(),
            follows_list: false,
            strip_prev: None,
            list_drift: 0,
            ocr_seq: 0,
            ocr_tx: None,
            upkeep: Upkeep::new(),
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
        let mut st = Self::open(settings);
        let mut tags = PriceTagsState::with_overlay();
        tags.orbs = st.icons.raw_orbs.clone();
        st.choices = tags;
        st
    }

    pub fn open_trade_page(&mut self, text: &str, chosen: Option<&[(String, Option<f64>)]>) {
        let parsed = poe2::items::parse(text);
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
        let parsed = poe2::items::parse(text);
        Market::open(&self.settings).and_then(|mut m| one::choices(&mut m, &parsed)).unwrap_or_default()
    }

    pub fn start_craft_plan(&mut self, idx: usize) {
        if self.running_kind.is_some() {
            return;
        }
        let Some(d) = self.items.get(idx).cloned() else { return };
        let pob_dir = pob_install_dir(&self.settings.home);
        if !poe2::pob_engine::installed(&pob_dir) {
            self.message = "Crafting plan needs Path of Building 2 installed.".into();
            return;
        }
        self.running_kind = Some("plan".into());
        let tx = self.ev_tx.clone();
        let settings = self.settings.clone();
        let opts = stash_jobs::options(&options_path(&self.data_dir));
        let text = d.item.text.clone();
        let worth = d.item.worth;
        self.bar.show("Planning crafting...", 0.05, 1.0);
        let _ = std::thread::Builder::new().name("craft-plan".into()).spawn(move || {
            let res = (|| -> Result<String, String> {
                let lua_dir = settings.home.join("lua");
                let cache_dir = settings.home.join("data").join("pob_cache");
                let mut eng = poe2::pob_engine::Engine::open(&pob_dir, &lua_dir, &cache_dir)?;
                let build_path = settings.home.join("builds").join(format!("{}.xml", settings.build));
                let xml = poe2::pob_engine::load_build(&build_path)?;
                let mut market = Market::open(&settings).map_err(|e| e.to_string())?;
                poe2::crafting::sell_plan::value(&mut eng, &xml, &mut market, &text, opts.max_cost, worth, 4, &settings)
            })();
            match res {
                Ok(plan) => {
                    let _ = tx.send(StashEvent::CraftPlan { text, plan });
                    let _ = tx.send(StashEvent::Finished { kind: "plan".into(), ok: true, message: "crafting plan ready".into() });
                }
                Err(err) => {
                    let _ = tx.send(StashEvent::CraftPlan { text, plan: format!("No plan: {err}") });
                    let _ = tx.send(StashEvent::Finished { kind: "plan".into(), ok: false, message: format!("no plan: {err}") });
                }
            }
        });
    }

    fn warm_ocr(&mut self) {
        if self.ocr_tx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel::<(u64, RgbImage)>();
        let ev_tx = self.ev_tx.clone();
        let settings = self.settings.clone();
        let _ = std::thread::Builder::new().name("remnant-ocr".into()).spawn(move || {
            let mut reader = match poe2::remnants::Reader::start() {
                Ok(r) => r,
                Err(err) => {
                    for (seq, _) in rx {
                        let _ = ev_tx.send(StashEvent::ChoicesRead { seq, rows: vec![], rates: Rates::new(), err: Some(err.clone()) });
                    }
                    return;
                }
            };
            while let Ok((seq, shot)) = rx.recv() {
                let cropped = poe2::remnants::part_of(&shot);
                let high = f64::from(cropped.height());
                let res = (|| -> Result<(Vec<ChoiceRow>, Rates), String> {
                    let lines = reader.lines(&cropped)?;
                    let mut market = Market::open(&settings).map_err(|e| e.to_string())?;
                    let ninja = market.ninja().map_err(|e| e.to_string())?;
                    let mut rates = Rates::new();
                    if let Ok(Some(d)) = market.divine() {
                        rates.insert("divine".into(), d);
                    }
                    if let Ok(Some(c)) = market.rate("chaos") {
                        rates.insert("chaos".into(), c);
                    }
                    let rows = poe2::remnants::choices(&lines, &ninja, high)
                        .into_iter()
                        .map(|r| ChoiceRow {
                            name: r.name,
                            count: r.count,
                            low: r.low,
                            high: r.high,
                            top: r.top.round() as i32,
                            edge: r.edge.round() as i32,
                            icon: None,
                            gathering: false,
                        })
                        .collect();
                    Ok((rows, rates))
                })();
                match res {
                    Ok((rows, rates)) => {
                        let _ = ev_tx.send(StashEvent::ChoicesRead { seq, rows, rates, err: None });
                    }
                    Err(err) => {
                        let _ = ev_tx.send(StashEvent::ChoicesRead { seq, rows: vec![], rates: Rates::new(), err: Some(err) });
                    }
                }
            }
        });
        self.ocr_tx = Some(tx);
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
        let _ = stash_jobs::remember(&options_path(&self.data_dir), &m);
    }

    pub fn read_items(&mut self) {
        self.items.clear();
        self.rates.clear();
        self.tab_notes.clear();
        let tabs_list = stash_jobs::tabs(&self.base_scan);
        let default_prices = self.data_dir.join("stash_prices");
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
                self.items.push(DisplayItem { item, tab: name.clone(), scan_path: scan_path.clone(), prices_path: prices_path.clone() });
            }
        }
        self.rebuild_tab_picture();
    }

    pub fn idle_bar_text(&self) -> String {
        let priced = self.items.iter().filter(|d| d.item.state.is_empty() || d.item.state == "done").count();
        let count_part = if self.items.is_empty() { String::new() } else { format!("{priced} of {} priced", self.items.len()) };
        match (count_part.is_empty(), self.message.is_empty()) {
            (true, true) => String::new(),
            (false, true) => count_part,
            (true, false) => self.message.clone(),
            (false, false) => format!("{count_part} | {}", self.message),
        }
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

    pub fn rebuild_tab_picture(&mut self) {
        if self.tab == ALL {
            self.tab_picture = None;
            self.tab_grid = None;
            self.tab_render = None;
            return;
        }
        let tabs_list = stash_jobs::tabs(&self.base_scan);
        let Some((_, (scan_path, _))) = tabs_list.into_iter().find(|(n, _)| n == &self.tab) else {
            self.tab_render = None;
            return;
        };
        let raw_items: Vec<StashItem> = self.items.iter().map(|d| d.item.clone()).collect();
        let Ok((pic, grid)) = stash_paint::tab_picture(&scan_path, &raw_items, None) else {
            self.tab_render = None;
            return;
        };
        let group = self.group.clone();
        let search = self.search.clone();
        let shown = move |item: &StashItem| stash_tab::in_group(item, &group) && stash_tab::matches(item, &search);
        let (painted, scale, at) = stash_paint::paint_frames_colored(&pic, grid, &raw_items, &self.rates, (900, 900), shown, self.pinned, &[], &self.colors);
        self.tab_picture = Some(pic);
        self.tab_grid = Some(grid);
        self.tab_scale = scale;
        self.tab_at = at;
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
        let _ = stash_jobs::remember(&options_path(&self.data_dir), &m);
        self.rebuild_tab_picture();
    }

    pub fn reset_colors(&mut self) {
        self.colors.clear();
        let mut m = Map::new();
        m.insert("colors".into(), json!(self.colors));
        let _ = stash_jobs::remember(&options_path(&self.data_dir), &m);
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
        }
    }

    /// Arrow-key navigation between cells in the open stash tab.
    pub fn step_arrow(&mut self, dr: i32, dc: i32) {
        let Some(cur_idx) = self.pinned else {
            self.pinned = self.shown_indices().first().copied();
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

    pub fn current_item(&self) -> Option<&DisplayItem> {
        self.pinned.or(self.hovered).and_then(|i| self.items.get(i))
    }

    pub fn plate_rows_for(&self, item: &StashItem) -> Vec<PlateRow> {
        let sent = affixes::sent(&self.data_dir, &item.text).ok().flatten();
        let known = sent.as_ref().map(affixes::of_listing);
        let pob_dir = pob_install_dir(&self.settings.home);
        rows_from_affixes(&affixes::rows(&item.text, known.as_ref(), &pob_dir))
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
        let Ok(mut ledger) = Ledger::new(&self.data_dir, &self.settings.league, &pob_dir, Arc::new(AppClock)) else {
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
            if let Ok(mut ledger) = Ledger::new(&self.data_dir, &self.settings.league, &pob_dir, Arc::new(AppClock)) {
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

    pub fn arrange_tabs(&mut self, mut order: Vec<String>) {
        order.retain(|n| n != ALL);
        let _ = stash_jobs::arrange(&self.base_scan, &order);
        self.reload_tabs();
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
                if stash_jobs::options(&options_path(&self.data_dir)).price_after_collecting && !self.items.is_empty() {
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
            self.choices.hide();
            self.message = format!("price on {} is off", self.key_label);
        }
    }

    pub fn start_import_public(&mut self, account: String) {
        if self.running_kind.is_some() {
            return;
        }
        self.running_kind = Some("public".into());
        self.cancel_flag = Arc::new(AtomicBool::new(false));
        let cancel = self.cancel_flag.clone();
        let tx = self.ev_tx.clone();
        let settings = self.settings.clone();
        let base_scan = self.base_scan.clone();
        let board_path = self.board_path.clone();
        self.bar.show("Importing public tabs...", 0.05, 1.0);
        let _ = std::thread::Builder::new().name("stash-public".into()).spawn(move || {
            let steps = vec!["public tabs".to_owned()];
            let mut board = Board::start(&board_path, "the stash window", "public", &steps, None, now_secs()).ok();
            let res = (|| -> Result<String, String> {
                let mut market = Market::open(&settings).map_err(|e| e.to_string())?;
                let mut seen = public_tabs::Seen::new();
                let (entries, _) = public_tabs::listings(
                    &mut market,
                    &account,
                    &mut seen,
                    &mut |step| {
                        let _ = match step {
                            public_tabs::Step::Limit { wait } => {
                                tx.send(StashEvent::Progress { done: 0, total: 1, words: format!("waiting {} for the trade site limit", stash_jobs::clock(wait)) })
                            }
                            public_tabs::Step::Listing { done, total } => tx.send(StashEvent::Progress { done, total, words: format!("listing {done} of {total}") }),
                            public_tabs::Step::Public { done, total } => tx.send(StashEvent::Progress { done, total, words: format!("reading {done} of {total}") }),
                        };
                    },
                    &mut |_| {},
                )
                .map_err(|e| e.to_string())?;
                if cancel.load(Ordering::Acquire) {
                    return Err("stopped".into());
                }
                let pob_dir = pob_install_dir(&settings.home);
                let known = public_tabs::bases(&pob_dir);
                let _ = public_tabs::changes(&base_scan, &entries, &known, now_secs());
                let saved = public_tabs::save(&mut market, &base_scan, &entries, &known, &stash_icons::download, &mut |_| {}, false).map_err(|e| e.to_string())?;
                Ok(format!("Imported {} items across {} tabs", entries.len(), saved.len()))
            })();
            if let Some(b) = board.as_mut() {
                b.end(res.is_err(), res.as_deref().unwrap_or("done"), now_secs());
            }
            let _ = tx.send(StashEvent::TabsChanged);
            let _ = tx.send(StashEvent::Finished { kind: "public".into(), ok: res.is_ok(), message: res.unwrap_or_else(|e| format!("import failed: {e}")) });
        });
    }

    pub fn start_price_tab(&mut self) {
        if self.running_kind.is_some() || self.items.is_empty() {
            return;
        }
        let tabs_list = stash_jobs::tabs(&self.base_scan);
        let default_prices = self.data_dir.join("stash_prices");
        let targets: Vec<(String, PathBuf, PathBuf)> = if self.tab == ALL {
            tabs_list.into_iter().map(|(n, (s, p))| (n, s, p.unwrap_or_else(|| default_prices.clone()))).collect()
        } else if let Some((_, (s, p))) = tabs_list.into_iter().find(|(n, _)| n == &self.tab) {
            vec![(self.tab.clone(), s, p.unwrap_or_else(|| default_prices.clone()))]
        } else {
            return;
        };
        self.running_kind = Some("price".into());
        self.cancel_flag = Arc::new(AtomicBool::new(false));
        let cancel = self.cancel_flag.clone();
        let tx = self.ev_tx.clone();
        let settings = self.settings.clone();
        let data_dir = self.data_dir.clone();
        let board_path = self.board_path.clone();
        let step_names: Vec<String> = targets.iter().map(|(n, ..)| n.clone()).collect();
        self.bar.show("Pricing items...", 0.02, 1.0);
        let _ = std::thread::Builder::new().name("stash-price".into()).spawn(move || {
            let mut board = Board::start(&board_path, "the stash window", "price", &step_names, None, now_secs()).ok();
            let opts = stash_jobs::options(&options_path(&data_dir));
            let res = (|| -> Result<String, String> {
                let mut market = Market::open(&settings).map_err(|e| e.to_string())?;
                for (done_all, (name, scan_path, prices_path)) in targets.into_iter().enumerate() {
                    if cancel.load(Ordering::Acquire) {
                        return Err("stopped".into());
                    }
                    let texts = read_items(&scan_path).map_err(|e| e.to_string())?;
                    let files = vec![prices_path; texts.len()];
                    let tx_c = tx.clone();
                    let mut progress_cb = move |ev: Value| {
                        if ev["phase"].as_str() == Some("pricing") {
                            let d = ev["done"].as_u64().unwrap_or(0) as usize;
                            let tot = ev["total"].as_u64().unwrap_or(1) as usize;
                            let item_name = ev["item"].as_str().unwrap_or("");
                            let _ = tx_c.send(StashEvent::Progress { done: d, total: tot, words: format!("{d} of {tot} done | now: {item_name}") });
                        }
                    };
                    let tri_opts = TriageOptions {
                        min_sell: opts.min_sell,
                        reuse: opts.reuse_history,
                        details_files: Some(files),
                        progress: Some(&mut progress_cb),
                        ..TriageOptions::default()
                    };
                    let _ = tx.send(StashEvent::Progress { done: done_all, total: done_all + 1, words: format!("Pricing {name}...") });
                    triage::triage(&texts, &mut market, tri_opts).map_err(|e| e.to_string())?;
                }
                Ok("all items are done".into())
            })();
            if let Some(b) = board.as_mut() {
                b.end(res.is_err(), res.as_deref().unwrap_or("done"), now_secs());
            }
            let _ = tx.send(StashEvent::TabsChanged);
            let _ = tx.send(StashEvent::Finished { kind: "price".into(), ok: res.is_ok(), message: res.unwrap_or_else(|e| format!("pricing failed: {e}")) });
        });
    }

    pub fn stop_work(&mut self) {
        self.cancel_flag.store(true, Ordering::Release);
        self.upkeep.stopped(now_secs());
        let _ = stash_jobs::ask_to_stop(&self.board_path, now_secs());
        if self.running_kind.is_some() {
            self.running_kind = None;
            self.message = "stopped; what was done is kept".into();
            self.bar.show(self.message.clone(), 0.0, 0.0);
        }
    }

    pub fn price_one(&mut self, text: String, chosen: Option<Vec<(String, Option<f64>)>>, fresh: bool, over: bool) {
        let opts = stash_jobs::options(&self.data_dir);
        let settings = self.settings.clone();
        let tx = self.ev_tx.clone();
        let inside_tab = self.items.iter().find(|d| d.item.text == text).map(|d| d.tab.clone());
        let _ = std::thread::Builder::new().name("price-one".into()).spawn(move || {
            let res = (|| -> Result<Value, String> {
                let mut market = Market::open(&settings).map_err(|e| e.to_string())?;
                one::price(&mut market, &text, opts.min_sell, chosen.as_deref(), fresh).map_err(|e| e.to_string())
            })();
            match res {
                Ok(entry) => {
                    let _ = tx.send(StashEvent::OneResult { text, entry, over, inside_tab });
                }
                Err(err) => {
                    let _ = tx.send(StashEvent::OneFailed { text, err, over });
                }
            }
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
                StashEvent::Finished { ok, message, .. } => {
                    self.running_kind = None;
                    self.message = message.clone();
                    self.bar.show(message, 0.0, 0.0);
                    if ok {
                        let selling = stash_tab::selling(&self.items.iter().map(|d| d.item.clone()).collect::<Vec<_>>());
                        let _ = stash_jobs::snapshot(&self.wealth_file, &self.tab, selling, now_secs());
                    }
                }
                StashEvent::OneResult { text, entry, over, .. } => {
                    self.answers.insert(text.clone(), (now_secs(), entry.clone()));
                    let title = entry["title"].as_str().unwrap_or("item");
                    let w = entry["worth"].as_f64();
                    self.message = format!("{title}: {}", w.map_or_else(|| "no price".into(), |v| money(Some(v), &self.rates, false)));
                    if over {
                        self.panel.lock().unwrap().show_price(&entry, &self.rates, None);
                        self.panel_open_requested = true;
                    } else {
                        self.read_items();
                    }
                }
                StashEvent::OneFailed { err, over, .. } => {
                    self.message = format!("no price: {err}");
                    if over {
                        self.panel.lock().unwrap().say(&self.message);
                    }
                }
                StashEvent::ChoicesRead { seq, rows, rates, err } => {
                    if seq != self.ocr_seq {
                        continue;
                    }
                    if let Some(e) = err {
                        self.choices.show_nothing(&e);
                    } else if !rows.is_empty() {
                        self.follows_list = true;
                        self.panel.lock().unwrap().visible = false;
                        self.choices.show_choices(rows, rates, false, self.list_drift);
                    } else if self.choices.visible {
                        self.choices.show_nothing("no list of a remnant on the screen");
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
            }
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
                            self.ocr_seq += 1; // cancel any pending remnant OCR for this press
                            self.choices.hide();
                            let mods = self.choices_for_text(trimmed);
                            {
                                let mut p = self.panel.lock().unwrap();
                                p.show_item(trimmed, mods);
                                p.set_searching("Searching...");
                            }
                            self.panel_open_requested = true;
                            self.price_one(trimmed.to_owned(), None, false, true);
                            dirty = true;
                        }
                    }
                }
            }
            if let Some(t) = self.sight_at
                && now_secs() - t > 0.5
            {
                self.sight_at = None;
            }
        }
        dirty
    }

    fn poll_hotkey(&mut self) {
        let before = self.key_down;
        self.key_down = overlay::key_pressed(&self.key_vks);
        if self.key_down && !before && overlay::game().is_some() {
            self.key_wanted = Some(now_secs());
            self.panel.lock().unwrap().visible = false;
            self.choices.hide();
            self.follows_list = false;
            self.warm_ocr();
            return;
        }
        let Some(wanted_at) = self.key_wanted else { return };
        if overlay::key_held(&self.key_vks) {
            return;
        }
        self.key_wanted = None;
        if now_secs() - wanted_at > 2.0 {
            return;
        }
        let Some(box_) = overlay::game() else { return };
        let (fg, _) = overlay::front();
        self.panel_game_hwnd = fg;
        let left_w = box_.w.min((f64::from(box_.h) * 0.55).round() as i32);
        let shot = overlay::picture(ScreenBox::new(box_.x, box_.y, left_w, box_.h));
        self.last_clip_seq = overlay::clipboard_change();
        if let Some(pic) = shot
            && overlay::copy()
        {
            self.sight_at = Some(now_secs());
            self.choices.place(box_);
            self.ocr_seq += 1;
            self.list_drift = 0;
            self.strip_prev = None;
            if let Some(tx) = &self.ocr_tx {
                let _ = tx.send((self.ocr_seq, pic));
            }
        }
    }

    fn poll_remnant_scroll(&mut self) {
        if !self.follows_list {
            return;
        }
        let Some(box_) = (if self.choices.visible { overlay::game() } else { None }) else {
            self.follows_list = false;
            self.choices.hide();
            return;
        };
        let Some(pic) = overlay::picture(price_tags::strip(box_)) else { return };
        let now_strip = price_tags::shrink(&pic);
        if let Some(prev) = &self.strip_prev {
            let (by, unlike) = price_tags::moved(prev, &now_strip, box_.h);
            self.list_drift += by;
            self.choices.move_to(self.list_drift, self.choices.lost || unlike > price_tags::LOST_THRESHOLD);
        }
        self.strip_prev = Some(now_strip);
    }

    pub fn reload_options(&mut self, opts: &Options) {
        self.key_label = opts.price_key.clone();
        self.key_vks = overlay::parse_keys(&self.key_label);
    }

    pub fn handle_upkeep_action(&mut self, action: UpkeepAction) {
        match action {
            UpkeepAction::Import => {
                let acc =
                    poe2::config::read(&self.settings.home.join("config.json")).ok().and_then(|m| m.get("account")?.as_str().map(str::to_owned)).unwrap_or_default();
                if !acc.is_empty() {
                    self.start_import_public(acc);
                }
            }
            UpkeepAction::Price(_) => {
                self.start_price_tab();
            }
        }
    }

    pub fn close(&mut self) {
        if let Some(kind) = &self.running_kind {
            Upkeep::save_cut_off(&self.cut_off_path, kind, std::slice::from_ref(&self.tab), now_secs());
            self.cancel_flag.store(true, Ordering::Release);
        }
        if let Some(hand) = self.collector.take() {
            let _ = hand.finish();
        }
        self.choices.hide();
    }
}

pub fn check_upkeep_due(st: &mut StashState) {
    let opts = stash_jobs::options(&options_path(&st.data_dir));
    let acc = poe2::config::read(&st.settings.home.join("config.json")).ok().and_then(|m| m.get("account")?.as_str().map(str::to_owned)).unwrap_or_default();
    let new_public = BTreeMap::new();
    let now = now_secs();
    let last_import = stash_jobs::last_import(&st.base_scan);
    let last_search = stash_jobs::last_search(&st.data_dir);
    if let Some(act) = st.upkeep.due(now, st.running_kind.is_some(), opts.auto_import, &acc, last_import, last_search, &new_public) {
        st.handle_upkeep_action(act);
    }
}

pub fn upkeep_by() -> &'static str {
    upkeep::BY
}
