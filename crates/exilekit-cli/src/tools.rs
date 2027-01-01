// SPDX-License-Identifier: AGPL-3.0-only
//! The tools of the MCP server: descriptions, schemas, build-change rules, and execution against `exilekit`.
mod build;
mod craft;
mod market;
mod skill_gems;
mod tabs;
mod temple;
mod tree;

use crate::mcp::Engines;
use chrono::{DateTime, Local};
use exilekit::{
    builds,
    character::{
        augments, build_to_pob, changes, effects, extras, gems, instills, passives, pob_sync, polish, requirements, simulate, skills, spirit, supports, timeless,
        weak_spots, weapon_sets, wear, what_next,
    },
    config::Settings,
    crafting::{self, corruption, sell_plan},
    items::{is_item, read_items},
    measure::UPTIME,
    pob_engine::{self, Engine, Runner},
    stash, stash_jobs,
    stash_run::{self, Job, Work},
    trade::{
        Market, World, best_set, check_set, combos, find_upgrades,
        kinds::KINDS,
        price_item, sales, search_item,
        searches::{self, SearchOptions},
        trade_login, worth,
    },
    triage::{self, TriageOptions},
};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    env, fs,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock},
};

pub const SEARCH_FOR: f64 = 75.0;

static BUILD_LEVEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<Build[^>]*\blevel="([^"]+)""#).unwrap());
static SPEC_TITLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<Spec\b[^>]*\btitle="([^"]*)""#).unwrap());

pub type ToolFn = Arc<dyn Fn(Map<String, Value>) -> Result<String, String> + Send + Sync>;

#[derive(Clone)]
pub struct ToolSpec {
    pub description: String,
    pub schema: Value,
    pub run: ToolFn,
}

/// Calls that do not read any PoB build and therefore never wait for build-modifying calls.
pub const NO_BUILD: &[&str] = &["prices", "mod_values", "search_item", "price_item", "sales", "combos", "stash", "stash_map", "temple"];

pub fn no_build(name: &str) -> bool {
    NO_BUILD.contains(&name)
}

/// Whether a tool call modifies a saved build or the working copy.
pub fn changes_build(name: &str, args: &Map<String, Value>) -> bool {
    match name {
        "import_character" | "check_in" | "rebuild_guide" | "wear_items" => true,
        "augment_value" => args.get("item").and_then(Value::as_str).is_some_and(|s| !s.is_empty()),
        "try_changes" => args.get("save").and_then(Value::as_bool) == Some(true),
        _ => false,
    }
}

pub fn pob_install(settings: &Settings) -> PathBuf {
    exilekit::config::pob_install(&settings.pob_dir)
}

/// Starts a stash job beside the other tools. It goes on until it ends, is stopped or this server closes.
fn begin_stash_job(settings: &Settings, work: Work) -> Result<String, String> {
    let job = Job::start(&settings.home.join("data"), work, "an agent", exilekit::store::now())?;
    let said = format!("Started in the background: {}. action=\"status\" says how far it is, action=\"stop\" ends it.", job.steps.join(", "));
    let settings = settings.clone();
    std::thread::Builder::new()
        .name("stash-job".into())
        .spawn(move || drop(job.run(|| Market::open(&settings), &exilekit::stash_icons::download, &|_, _, _| {})))
        .map_err(|error| error.to_string())?;
    Ok(said)
}

pub fn lua_dir(home: &Path) -> PathBuf {
    for candidate in [
        home.join("lua"),
        env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("lua"))).unwrap_or_default(),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../lua"),
    ] {
        if candidate.is_dir() {
            return candidate;
        }
    }
    home.join("lua")
}

pub fn builds_dir() -> PathBuf {
    pob_sync::user_dir().join("Builds")
}

pub fn working_path(settings: &Settings) -> PathBuf {
    settings.home.join("data").join("working.xml")
}

pub fn resolve_build(settings: &Settings, name: Option<&str>) -> Result<PathBuf, String> {
    let b = name.filter(|s| !s.is_empty()).unwrap_or(&settings.build);
    builds::build_path(&builds_dir(), &working_path(settings), b)
}

pub fn headed(path: &Path, text: &str) -> String {
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
    let when = fs::metadata(path).and_then(|m| m.modified()).map(|t| DateTime::<Local>::from(t).format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default();
    format!("{name} (saved {when})\n{text}")
}

fn s_arg<'a>(args: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

fn f_arg(args: &Map<String, Value>, key: &str) -> Option<f64> {
    args.get(key).and_then(Value::as_f64)
}

fn i_arg(args: &Map<String, Value>, key: &str) -> Option<i64> {
    args.get(key).and_then(Value::as_i64)
}

fn b_arg(args: &Map<String, Value>, key: &str) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn list_arg(args: &Map<String, Value>, key: &str) -> Vec<String> {
    args.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
}

fn uptime_arg(args: &Map<String, Value>) -> f64 {
    f_arg(args, "uptime").unwrap_or(UPTIME)
}

fn schema(properties: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": properties, "required": required})
}

fn text_prop(description: &str) -> Value {
    json!({"type": "string", "description": description})
}

/// Shared check-in diff logic: runs `update`, compares against `data/last_check/<build>.xml` when an out-of-band import happened,
/// updates the snapshot, and appends `what_next`.
pub fn check_in_with(
    home: &Path,
    build_name: &str,
    build_file: &Path,
    update: impl FnOnce() -> Result<String, String>,
    diff_fn: impl FnOnce(&Path, &Path) -> Result<String, String>,
    effect_fn: impl FnOnce(&Path, &Path) -> String,
    next_fn: impl FnOnce() -> Result<String, String>,
) -> Result<String, String> {
    let before = fs::read(build_file).map_err(|e| format!("{}: {e}", build_file.display()))?;
    let mut text = update()?;
    let last_name = Path::new(build_name).file_name().and_then(|s| s.to_str()).unwrap_or(build_name);
    let last = home.join("data").join("last_check").join(format!("{last_name}.xml"));
    if last.is_file() {
        let prev = fs::read(&last).unwrap_or_default();
        if prev != before {
            let when = fs::metadata(&last).and_then(|m| m.modified()).map(|t| DateTime::<Local>::from(t).format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default();
            let d = diff_fn(&last, build_file)?;
            let eff = effect_fn(&last, build_file);
            text.push_str(&format!("\nSINCE THE LAST CHECK, {when}:\n{d}{eff}"));
        }
    }
    if let Some(parent) = last.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::copy(build_file, &last).map_err(|e| e.to_string())?;
    let next = next_fn()?;
    Ok(format!("{text}\n\nWHAT TO DO NEXT\n{next}"))
}

fn with_engine<T>(pool: &Engines<Engine>, f: impl FnOnce(&mut Engine) -> Result<T, String>) -> Result<T, String> {
    let mut lease = pool.take()?;
    let res = match lease.engine.as_mut() {
        Some(eng) => f(eng),
        None => Err("no PoB engine available".into()),
    };
    pool.give_back(lease);
    res
}

fn list_builds_in(dir: &Path) -> String {
    let mut files = vec![];
    fn walk(d: &Path, out: &mut Vec<PathBuf>) {
        if let Ok(rd) = fs::read_dir(d) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().and_then(|s| s.to_str()) == Some("xml") {
                    out.push(p);
                }
            }
        }
    }
    walk(dir, &mut files);
    files.sort();
    let mut lines = vec![];
    for p in files {
        let Ok(xml) = fs::read_to_string(&p) else { continue };
        let rel = p.strip_prefix(dir).unwrap_or(&p).to_string_lossy();
        let name = rel.strip_suffix(".xml").unwrap_or(&rel);
        let level = BUILD_LEVEL.captures(&xml).map_or("?", |c| c.get(1).unwrap().as_str());
        let loadouts: Vec<&str> = SPEC_TITLE.captures_iter(&xml).map(|c| c.get(1).unwrap().as_str()).collect();
        let lo = if loadouts.is_empty() { "Default".into() } else { loadouts.join(", ") };
        let when = fs::metadata(&p).and_then(|m| m.modified()).map(|t| DateTime::<Local>::from(t).format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default();
        lines.push(format!("{name} | level {level} | loadouts: {lo} | saved {when}"));
    }
    if lines.is_empty() { format!("no builds in {}", dir.display()) } else { lines.join("\n") }
}

fn run_script(pool: &Engines<Engine>, settings: &Settings, script: &str, args: &Map<String, Value>, keys: &[&str]) -> Result<String, String> {
    let path = resolve_build(settings, s_arg(args, "build"))?;
    let xml = pob_engine::load_build(&path)?;
    let mut lua_args = BTreeMap::new();
    for &k in keys {
        if let Some(v) = args.get(k) {
            if let Some(s) = v.as_str() {
                if !s.is_empty() {
                    lua_args.insert(k.to_owned(), s.to_owned());
                }
            } else if !v.is_null() {
                lua_args.insert(k.to_owned(), v.to_string());
            }
        }
    }
    let out = with_engine(pool, |eng| eng.run(script, &xml, &lua_args))?;
    Ok(headed(&path, &out))
}

fn stash_context(settings: &Settings) -> stash::Context {
    let data = settings.home.join("data");
    stash::Context {
        base: stash_run::open_file(&data),
        first_details: stash_run::details_file(&data),
        data,
        league: settings.league.clone(),
        pob: pob_install(settings),
        clock: Arc::new(World),
    }
}

/// What the tools share: the settings, a pool of Path of Building engines, and arguments that many of them take.
struct Kit {
    settings: Arc<Settings>,
    pool: Arc<Engines<Engine>>,
    build: Value,
    loadout: Value,
    boss: Value,
    off: Value,
    skill: Value,
    always: Value,
    sometimes: Value,
    uptime: Value,
}

type Tool = (&'static str, ToolSpec);
type Make = fn(&Kit) -> Tool;

fn tool(name: &'static str, description: &str, schema: Value, run: ToolFn) -> Tool {
    (name, ToolSpec { description: description.into(), schema, run })
}

impl Kit {
    fn new(settings: Settings) -> Kit {
        let (install, lua, cache) = (pob_install(&settings), lua_dir(&settings.home), settings.home.join("data").join("pob_cache"));
        let open = move || Engine::open(&install, &lua, &cache);
        Kit {
            pool: Arc::new(Engines::new(open.clone(), open, drop)),
            build: text_prop(&format!(
                "Build name from list_builds, an absolute path to a .xml/build-code file, or working (see wear_items). Default: {}",
                settings.build
            )),
            loadout: text_prop("Tree/skill/item set title, for builds with several"),
            boss: json!({"type": "string", "enum": ["None", "Boss", "Pinnacle"], "description": "Enemy type"}),
            off: text_prop(&format!("Comma-separated skills to disable, default '{}'; empty = none", settings.disabled_skills)),
            skill: text_prop("Active skill name, e.g. Lightning Arrow"),
            always: text_prop("PoB configuration flags that are always on, comma separated, e.g. conditionEnemyShocked"),
            sometimes: text_prop("PoB configuration flags that hold part of the time, e.g. conditionEnemyElectrocuted"),
            uptime: json!({"type": "number", "minimum": 0, "maximum": 1, "description": "Share of the time 'sometimes' holds, default 0.3 (a guess)"}),
            settings: Arc::new(settings),
        }
    }

    /// The highest of the usual budgets, in exalted.
    fn most(&self) -> i64 {
        self.settings.budgets.iter().copied().fold(0.0_f64, f64::max) as i64
    }
}

/// All tools of the MCP server by name.
pub fn registry(settings: Settings) -> HashMap<String, ToolSpec> {
    let kit = Kit::new(settings);
    [build::TOOLS, skill_gems::TOOLS, tree::TOOLS, market::TOOLS, craft::TOOLS, tabs::TOOLS, temple::TOOLS]
        .concat()
        .iter()
        .map(|make| make(&kit))
        .map(|(name, spec)| (name.to_owned(), spec))
        .collect()
}
