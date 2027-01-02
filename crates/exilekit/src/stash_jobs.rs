// SPDX-License-Identifier: AGPL-3.0-only
//! What the buttons of the app do, without the window: settings, tabs, removed tabs, wealth history, progress and the shared job board.
use crate::{
    items::parse,
    stash_tab::{LearnedNote, StashItem},
    store::{self, Put},
    trade::{Clock, rules, sales},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

static BOARD_SEQ: AtomicU64 = AtomicU64::new(0);

pub const SILENT: f64 = 20.0;
pub const GUESS: f64 = 60.0;
pub const SLOWEST: f64 = 90.0;
pub const CLOSE: f64 = 0.03;
pub const FIRST: &str = "Tab 1";
pub const ALL: &str = "All tabs";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub craft: bool,
    pub max_cost: f64,
    pub min_sell: f64,
    pub price_after_collecting: bool,
    pub reuse_history: bool,
    pub check_version: bool,
    pub auto_import: bool,
    pub price_key: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            craft: true,
            max_cost: 100.0,
            min_sell: 2.0,
            price_after_collecting: true,
            reuse_history: true,
            check_version: true,
            auto_import: true,
            price_key: "Alt+E".into(),
            extra: Map::new(),
        }
    }
}

/// Where the options are kept, in the folder with the data.
fn options_file(data: &Path) -> PathBuf {
    data.join("window")
}

/// data: the folder, as in everything about the options, so that nobody can read them from another place than they are kept in.
pub fn options(data: &Path) -> Options {
    store::load(options_file(data)).ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
}

pub fn remember(data: &Path, kept: &Map<String, Value>) -> store::Result<()> {
    let path = &options_file(data);
    store::transaction(path, || {
        let mut current = store::load(path)?;
        if let Some(obj) = current.as_object_mut() {
            for (k, v) in kept {
                obj.insert(k.clone(), v.clone());
            }
        } else {
            current = Value::Object(kept.clone());
        }
        store::save(path, &current)
    })
}

/// (its name, the Windows virtual key codes) of a price check key such as "Alt+E" or "F5".
/// C is never allowed: the app sends the game Ctrl+C itself, which would count as another press of it.
pub fn hotkey(text: &str) -> Result<(String, Vec<u32>), String> {
    let codes = [("Ctrl", 0x11_u32), ("Alt", 0x12), ("Shift", 0x10)];
    let mut parts: Vec<String> = text
        .split('+')
        .map(|p| {
            let s = p.trim();
            let mut chars = s.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => first.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase(),
            }
        })
        .collect();
    let Some(mut key) = parts.pop() else {
        return Err(format!("price check key: use Ctrl, Alt or Shift with a letter or digit other than C, or F1 to F12, not \"{text}\""));
    };
    let mut held = parts;
    const SHIFTED: &str = ")!@#$%^&*(";
    if key.len() == 1
        && let Some(pos) = SHIFTED.find(&key)
    {
        key = pos.to_string();
        if !held.iter().any(|h| h == "Shift") {
            held.push("Shift".into());
        }
    }
    let function = key.starts_with('F') && key[1..].parse::<u32>().is_ok_and(|n| (1..=12).contains(&n));
    let letter = key.len() == 1 && key.chars().all(|c| c.is_ascii_alphanumeric()) && key != "C";
    let unique_held: HashSet<&String> = held.iter().collect();
    if !(function || letter)
        || held.iter().any(|p| !codes.iter().any(|(name, _)| name == p))
        || unique_held.len() != held.len()
        || (letter && held.is_empty())
        || (key == "F4" && held.iter().any(|h| h == "Alt"))
    {
        return Err(format!("price check key: use Ctrl, Alt or Shift with a letter or digit other than C, or F1 to F12, not \"{text}\""));
    }
    let mut ordered_names = vec![];
    let mut vk = vec![];
    for (name, code) in codes {
        if held.iter().any(|h| h == name) {
            ordered_names.push(name.to_owned());
            vk.push(code);
        }
    }
    let key_code = if function { 0x70 + key[1..].parse::<u32>().unwrap() - 1 } else { key.as_bytes()[0] as u32 };
    ordered_names.push(key);
    vk.push(key_code);
    Ok((ordered_names.join("+"), vk))
}

pub fn price_key(data: &Path) -> (String, Vec<u32>) {
    price_key_of(&options(data))
}

/// (how it is written, its virtual-key codes with the modifiers first) of the price check key, Alt+E for one that cannot be.
pub fn price_key_of(options: &Options) -> (String, Vec<u32>) {
    hotkey(&options.price_key).unwrap_or_else(|_| hotkey("Alt+E").unwrap())
}

/// When the public tabs were last read to the end, whoever asked for it.
pub fn last_import(base: &Path) -> f64 {
    store::load(import_file(base)).ok().and_then(|v| v["time"].as_f64()).unwrap_or(0.0)
}

fn import_file(base: &Path) -> PathBuf {
    base.parent().unwrap_or(Path::new(".")).join("imported")
}

/// The public tabs were read to the end.
pub fn imported(base: &Path, now: f64) -> store::Result<()> {
    store::save(import_file(base), &json!({"time": now}))
}

pub fn last_search(data: &Path) -> f64 {
    let history = store::load(data.join("rate_state")).ok().and_then(|v| v["history"].as_object().cloned()).unwrap_or_default();
    ["search", "exchange"].iter().flat_map(|k| history.get(*k).and_then(Value::as_array).into_iter().flatten()).filter_map(Value::as_f64).fold(0.0_f64, f64::max)
}

/// (how many, orb) to ask for about this many exalted: the largest orb in which a whole number comes close.
pub fn ask_in(value: f64, rates: &BTreeMap<String, f64>) -> (u64, &'static str) {
    for orb in ["divine", "chaos"] {
        if let Some(&rate) = rates.get(orb).filter(|&&r| r > 0.0) {
            let count = (value / rate).round();
            if count > 0.0 && (count * rate - value).abs() <= CLOSE * value {
                return (count as u64, orb);
            }
        }
    }
    ((value.round() as i64).max(1) as u64, "exalted")
}

pub fn price_note(value: f64, rates: &BTreeMap<String, f64>) -> String {
    let (count, orb) = ask_in(value, rates);
    format!("~price {count} {orb}")
}

fn order_doc(base: &Path) -> PathBuf {
    base.parent().unwrap_or(Path::new(".")).join("tab_order")
}

/// [(name, (scan_file, prices_doc_or_none))] in the order the user gave them.
pub fn tabs(base: &Path) -> Vec<(String, (PathBuf, Option<PathBuf>))> {
    let dir = base.parent().unwrap_or(Path::new("."));
    let folder = dir.join("tabs");
    let kept = store::load(order_doc(base)).unwrap_or_default();
    let mut found: Vec<(String, (PathBuf, Option<PathBuf>))> = vec![(FIRST.into(), (base.to_path_buf(), None))];
    let mut names: Vec<String> = fs::read_dir(&folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.strip_suffix(".txt").map(str::to_owned)
        })
        .collect();
    names.sort();
    for name in names {
        found.push((name.clone(), (folder.join(format!("{name}.txt")), Some(folder.join(&name)))));
    }
    if kept["closed"].as_bool() == Some(true) && !base.exists() && found.len() > 1 {
        found.retain(|(name, _)| name != FIRST);
    }
    let place: HashMap<String, usize> =
        kept["order"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).enumerate().map(|(n, name)| (name, n)).collect();
    let end = place.len();
    found.sort_by_key(|(name, _)| place.get(name).copied().unwrap_or(end));
    found
}

pub fn tabs_map(base: &Path) -> HashMap<String, (PathBuf, Option<PathBuf>)> {
    tabs(base).into_iter().collect()
}

fn reorder(base: &Path, changed: Map<String, Value>) -> store::Result<()> {
    let doc = order_doc(base);
    store::transaction(&doc, || {
        let mut current = store::load(&doc)?;
        if let Some(obj) = current.as_object_mut() {
            for (k, v) in changed {
                obj.insert(k, v);
            }
        } else {
            current = Value::Object(changed);
        }
        store::save(&doc, &current)
    })
}

pub fn arrange(base: &Path, names: &[String]) -> store::Result<()> {
    let order: Vec<&String> = names.iter().filter(|n| n.as_str() != ALL).collect();
    reorder(base, Map::from_iter([("order".into(), json!(order))]))
}

fn removed_folders(base: &Path) -> Vec<PathBuf> {
    let folder = base.parent().unwrap_or(Path::new(".")).join("removed_tabs");
    let mut found: Vec<PathBuf> =
        fs::read_dir(&folder).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| store::exists(p.join("tab")).unwrap_or(false)).collect();
    found.sort();
    found
}

pub fn removed_tabs(base: &Path) -> HashSet<String> {
    let current: HashSet<String> = tabs(base).into_iter().map(|(n, _)| n).collect();
    removed_folders(base)
        .into_iter()
        .filter_map(|folder| store::load(folder.join("tab")).ok()?.get("name")?.as_str().map(str::to_owned))
        .filter(|name| !current.contains(name))
        .collect()
}

pub fn removed_tab(base: &Path) -> Option<String> {
    let folders = removed_folders(base);
    let last = folders.last()?;
    store::load(last.join("tab")).ok()?.get("name")?.as_str().map(str::to_owned)
}

fn move_all(files: &[(PathBuf, PathBuf)], documents: &[(PathBuf, PathBuf)], record: &Path, kept: Option<&Value>) -> Result<(), String> {
    let mut done: Vec<(PathBuf, PathBuf)> = vec![];
    let res = store::transaction(record, || {
        for (old, new) in documents {
            store::rename(old, new)?;
        }
        if let Some(val) = kept {
            store::save(record, val)?;
        } else {
            store::remove(record)?;
        }
        for (old, new) in files {
            if let Some(parent) = new.parent() {
                fs::create_dir_all(parent).map_err(|e| store::Error::Other(e.to_string()))?;
            }
            fs::rename(old, new).map_err(|e| store::Error::Other(e.to_string()))?;
            done.push((old.clone(), new.clone()));
        }
        Ok(())
    });
    if let Err(err) = res {
        for (old, new) in done.into_iter().rev() {
            let _ = fs::rename(new, old);
        }
        return Err(err.to_string());
    }
    Ok(())
}

pub fn remove_tab(base: &Path, name: &str, prices: Option<&Path>) -> Result<(), String> {
    let have = tabs_map(base);
    let Some((scan, priced)) = have.get(name) else { return Err(format!("no tab \"{name}\"")) };
    if have.len() == 1 {
        return Err("this is the only tab".into());
    }
    let stem = scan.with_extension("");
    let files: Vec<PathBuf> = [scan.clone(), stem.with_extension("png")].into_iter().filter(|f| f.exists()).collect();
    let mut documents = vec![];
    if let Some(p) = priced.as_deref().or(prices)
        && store::exists(p).unwrap_or(false)
    {
        documents.push(p.to_path_buf());
    }
    let icons_doc = PathBuf::from(format!("{}.icons", stem.display()));
    if store::exists(&icons_doc).unwrap_or(false) {
        documents.push(icons_doc);
    }
    let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let folder = base.parent().unwrap_or(Path::new(".")).join("removed_tabs").join(ns.to_string());
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let away = |paths: &[PathBuf]| -> Map<String, Value> {
        paths.iter().filter_map(|p| Some((p.file_name()?.to_string_lossy().into_owned(), Value::String(p.to_string_lossy().into_owned())))).collect()
    };
    let file_moves: Vec<(PathBuf, PathBuf)> = files.iter().map(|f| (f.clone(), folder.join(f.file_name().unwrap()))).collect();
    let doc_moves: Vec<(PathBuf, PathBuf)> = documents.iter().map(|d| (d.clone(), folder.join(d.file_name().unwrap()))).collect();
    let record = json!({"name": name, "files": away(&files), "documents": away(&documents)});
    if let Err(err) = move_all(&file_moves, &doc_moves, &folder.join("tab"), Some(&record)) {
        let _ = fs::remove_dir(&folder);
        return Err(err);
    }
    if name == FIRST {
        let _ = reorder(base, Map::from_iter([("closed".into(), json!(true))]));
    }
    Ok(())
}

pub fn restore_tab(base: &Path) -> Result<String, String> {
    let folders = removed_folders(base);
    let Some(folder) = folders.last() else { return Err("no tab was taken away".into()) };
    let kept = store::load(folder.join("tab")).map_err(|e| e.to_string())?;
    let name = kept["name"].as_str().unwrap_or("").to_owned();
    let mut files_map: HashMap<String, String> = HashMap::new();
    let mut docs_map: HashMap<String, String> = HashMap::new();
    for (n, p) in kept["documents"].as_object().into_iter().flatten() {
        if let Some(p) = p.as_str() {
            docs_map.insert(n.clone(), p.to_owned());
        }
    }
    for (n, p) in kept["files"].as_object().into_iter().flatten() {
        if let Some(p) = p.as_str() {
            if let Some(stem) = n.strip_suffix(".json") {
                docs_map.insert(stem.to_owned(), p.strip_suffix(".json").unwrap_or(p).to_owned());
            } else {
                files_map.insert(n.clone(), p.to_owned());
            }
        }
    }
    let here = base.parent().unwrap_or(Path::new("."));
    let place = |p: &str| -> PathBuf {
        let p = Path::new(p);
        let in_tabs = p.parent().and_then(Path::file_name).is_some_and(|n| n == "tabs");
        let base_name = p.file_name().unwrap_or_default();
        if in_tabs { here.join("tabs").join(base_name) } else { here.join(base_name) }
    };
    let file_moves: Vec<(PathBuf, PathBuf)> = files_map.iter().map(|(n, p)| (folder.join(n), place(p))).collect();
    let doc_moves: Vec<(PathBuf, PathBuf)> = docs_map.iter().map(|(n, p)| (folder.join(n), place(p))).collect();
    if file_moves.iter().any(|(_, dst)| dst.exists()) || doc_moves.iter().any(|(_, dst)| store::exists(dst).unwrap_or(false)) {
        return Err(format!("there is a tab \"{name}\" again already"));
    }
    move_all(&file_moves, &doc_moves, &folder.join("tab"), None)?;
    let _ = fs::remove_dir(folder);
    if name == FIRST {
        let _ = reorder(base, Map::from_iter([("closed".into(), json!(false))]));
    }
    Ok(name)
}

pub fn new_tab(base: &Path, raw: &str) -> Result<String, String> {
    let name: String = raw.chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')).collect();
    let name = name.trim().chars().take(30).collect::<String>();
    if name.is_empty() || tabs_map(base).contains_key(&name) || name == ALL {
        return Err("give a name that no tab has yet, of letters and numbers".into());
    }
    let folder = base.parent().unwrap_or(Path::new(".")).join("tabs");
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    fs::write(folder.join(format!("{name}.txt")), "").map_err(|e| e.to_string())?;
    Ok(name)
}

// -- wealth
pub fn snapshot(path: &Path, tab: &str, value: f64, now: f64) -> store::Result<()> {
    let key = format!("{now:017.6}|{tab}");
    store::put(path, &Map::from_iter([(key, json!({"time": now, "tab": tab, "value": value}))]), Put { keep: Some(2000), ..Put::default() })
}

pub type WealthSeries = (Vec<(f64, f64)>, Vec<(f64, f64)>);

pub fn wealth(path: &Path, rows: &[sales::Row]) -> store::Result<WealthSeries> {
    let mut entries: Vec<(String, Value)> = store::entries(path, "")?.into_iter().collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let mut latest: HashMap<String, f64> = HashMap::new();
    let mut listed = vec![];
    for (_, point) in entries {
        // a sum of all tabs, as an earlier version noted it, would count every tab twice
        if let (Some(tab), Some(val), Some(t)) = (point["tab"].as_str().filter(|tab| *tab != ALL), point["value"].as_f64(), point["time"].as_f64()) {
            latest.insert(tab.to_owned(), val);
            listed.push((t, latest.values().sum()));
        }
    }
    let mut sold_rows: Vec<&sales::Row> = rows.iter().filter(|r| r.state == "sold").collect();
    sold_rows.sort_by(|a, b| a.ended.unwrap_or(0.0).total_cmp(&b.ended.unwrap_or(0.0)));
    let (mut sold, mut total) = (vec![], 0.0);
    for row in sold_rows {
        if let (Some(ended), Some(got)) = (row.ended, row.got) {
            total += got;
            sold.push((ended, total));
        }
    }
    Ok((listed, sold))
}

pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s < 3600 { format!("{}:{:02}", s / 60, s % 60) } else { format!("{} h {:02} min", s / 3600, (s % 3600) / 60) }
}

pub struct Progress {
    pub started: Option<f64>,
    pub first: usize,
    pub left: usize,
    pub done: usize,
    pub total: usize,
    pub item: String,
    pub until: f64,
    pub phase: String,
    pub saved: usize,
    pub cheap: bool,
    pub began: f64,
}

impl Progress {
    pub fn new(now: f64) -> Self {
        Progress { started: None, first: 0, left: 0, done: 0, total: 0, item: String::new(), until: 0.0, phase: "starting".into(), saved: 0, cheap: false, began: now }
    }

    pub fn take(&mut self, event: &Value, now: f64) {
        let phase = event["phase"].as_str().unwrap_or("");
        if phase == "saved" {
            return;
        }
        if phase == "limit" {
            self.until = now + event["wait"].as_f64().unwrap_or(0.0);
            return;
        }
        self.phase = phase.into();
        self.until = 0.0;
        if let Some(d) = event["done"].as_u64() {
            self.done = d as usize;
        }
        if let Some(t) = event["total"].as_u64() {
            self.total = t as usize;
        }
        if let Some(item) = event["item"].as_str() {
            self.item = item.into();
        }
        if let Some(s) = event["saved"].as_u64() {
            self.saved = s as usize;
        }
        self.cheap = event["cheap"].as_bool().unwrap_or(false);
        if let Some(searches) = event["searches"].as_u64() {
            let s = searches as usize;
            if self.started.is_none() {
                self.started = Some(now);
                self.first = s;
            }
            self.left = s;
        }
    }

    pub fn seconds_left(&self, now: f64) -> f64 {
        let searched = self.first.saturating_sub(self.left);
        let each = if let (Some(started), true) = (self.started, searched >= 2) { SLOWEST.min((now - started) / searched as f64) } else { GUESS };
        (self.left as f64 * each).max(self.until - now)
    }

    pub fn words(&self, now: f64) -> String {
        if self.phase != "pricing" {
            let mut text = match self.phase.as_str() {
                "listing" => "finding your public items on the trade site",
                "public" => "reading your public tabs on the trade site",
                "pictures" => "fetching the pictures of the items",
                other => other,
            }
            .to_owned();
            if self.total > 0 {
                text.push_str(&format!(": {} of {}", self.done, self.total));
            }
            if self.until > now {
                text.push_str(&format!(" | waiting for the trade site limit: {}", clock(self.until - now)));
            }
            return format!("{text} | {} so far", clock(now - self.began));
        }
        let mut text = format!("{} of {} done", self.done, self.total);
        if self.until > now {
            text.push_str(&format!(" | waiting for the trade site limit: {}", clock(self.until - now)));
        } else {
            text.push_str(&format!(" | now: {}", self.item));
        }
        if self.saved > 0 {
            text.push_str(&format!(" | {} priced from history", self.saved));
        }
        if self.cheap && self.left > 0 {
            text.push_str(" | the rest looks cheap, you can stop here");
        }
        if self.left > 0 {
            text.push_str(&format!(" | about {} left", clock(self.seconds_left(now))));
        }
        text
    }
}

// -- the board
pub fn last_board(board_path: &Path) -> Value {
    store::load(board_path).unwrap_or(Value::Null)
}

pub fn running(board_path: &Path, now: f64) -> Option<Value> {
    let state = last_board(board_path);
    (state["running"].as_bool() == Some(true) && now - state["beat"].as_f64().unwrap_or(0.0) < SILENT).then_some(state)
}

pub fn ask_to_stop(board_path: &Path, now: f64) -> store::Result<bool> {
    let Some(state) = running(board_path, now) else { return Ok(false) };
    let stop_path = PathBuf::from(format!("{}.stop", board_path.display()));
    store::save(&stop_path, &json!({"id": state["id"]}))?;
    Ok(true)
}

pub fn board_words(state: &Value) -> String {
    let kind = state["kind"].as_str().unwrap_or("");
    let name = match kind {
        "price" => "pricing",
        "import" | "public" => "importing the public tabs",
        "plan" => "planning crafting",
        "estimates" => "training the price models",
        other => other,
    };
    let steps: Vec<&str> = state["steps"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let where_str = if steps.len() > 1 {
        format!(" {} tabs together", steps.len())
    } else if kind == "price" {
        format!(" {}", steps.concat())
    } else {
        String::new()
    };
    format!("{name}{where_str} | {}", state["words"].as_str().unwrap_or(""))
}

pub struct Board {
    path: PathBuf,
    pub state: Value,
    written: f64,
}

impl Board {
    pub fn start(path: &Path, by: &str, kind: &str, steps: &[String], id: Option<&str>, now: f64) -> store::Result<Self> {
        let seq = BOARD_SEQ.fetch_add(1, Ordering::Relaxed);
        let id = id.map(str::to_owned).unwrap_or_else(|| format!("{}-{}-{seq}", std::process::id(), (now * 1000.0) as u64));
        let state = json!({
            "id": id, "by": by, "kind": kind, "steps": steps,
            "done": 0, "total": 0, "words": "starting", "began": now, "beat": now,
            "running": true, "failed": false, "says": "",
        });
        let mut board = Board { path: path.into(), state, written: 0.0 };
        board.post(now, None);
        Ok(board)
    }

    pub fn post(&mut self, now: f64, news: Option<Map<String, Value>>) {
        if let Some(obj) = self.state.as_object_mut() {
            if let Some(news) = news {
                for (k, v) in news {
                    obj.insert(k, v);
                }
            }
            obj.insert("beat".into(), json!(now));
        }
        let running = self.state["running"].as_bool().unwrap_or(false);
        if now - self.written >= 1.0 || !running {
            self.written = now;
            let _ = store::save(&self.path, &self.state);
        }
    }

    pub fn end(&mut self, failed: bool, says: &str, now: f64) {
        self.post(now, Some(Map::from_iter([("running".into(), json!(false)), ("failed".into(), json!(failed)), ("says".into(), json!(says))])));
    }

    pub fn asked_to_stop(&self) -> bool {
        let stop_path = PathBuf::from(format!("{}.stop", self.path.display()));
        store::load(stop_path).ok().and_then(|v| v["id"].as_str().map(str::to_owned)) == self.state["id"].as_str().map(str::to_owned)
    }
}

pub fn imported_words(event: &Value) -> String {
    let got = event["got"].as_u64().unwrap_or(0);
    let total = event["total"].as_u64().unwrap_or(0);
    let tab_count = event["tabs"].as_object().map_or(0, Map::len);
    let mut text = format!("{got} items in {tab_count} public tabs");
    if total > got {
        text.push_str(&format!(" (the site names only {got} of {total})"));
    }
    let left: Vec<&str> = event["left"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if !left.is_empty() {
        text.push_str("; no longer there since the last import, sold or moved: ");
        text.push_str(&left.iter().take(10).copied().collect::<Vec<_>>().join(", "));
        if left.len() > 10 {
            text.push_str(&format!(" and {} more", left.len() - 10));
        }
    }
    if let Some(repriced) = event["repriced"].as_u64().filter(|&n| n > 0) {
        text.push_str(&format!("; {repriced} listed at another price than when last read"));
    }
    let missing: Vec<&str> = event["missing"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if !missing.is_empty() {
        text.push_str(&format!("; not shown by the site any more, the old copy is kept: {}", missing.join(", ")));
    }
    text
}

pub fn learn(data: &Path, league: &str, pob: &Path, clock: Arc<dyn Clock>, items: &mut [StashItem]) {
    let Ok(ledger) = sales::Ledger::new(data, league, pob, clock) else { return };
    let found = ledger.rules();
    for item in items {
        let plain = parse(&item.text);
        item.mark = ledger.find(&item.text).cloned();
        let mut row = sales::Row::new(&plain, 0.0);
        row.guess = item.worth;
        let matched = rules::matching(&found, &row);
        let factor = matched.iter().find_map(|r| match r.what {
            rules::What::Price { factor, .. } => Some(factor),
            _ => None,
        });
        item.learned = LearnedNote { says: matched.iter().map(|r| rules::say(r)).collect(), price: factor.and_then(|f| item.worth.map(|w| w * f)) };
    }
}

pub fn mark(
    data: &Path,
    league: &str,
    pob: &Path,
    clock: Arc<dyn Clock>,
    rates: &mut BTreeMap<String, f64>,
    text: &str,
    worth: Option<f64>,
    state: &str,
    price: Option<&str>,
) -> crate::trade::Result<Option<sales::Row>> {
    let mut ledger = sales::Ledger::new(data, league, pob, clock)?;
    ledger.mark(rates, text, state, price, worth)
}
