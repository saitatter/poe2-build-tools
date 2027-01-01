// SPDX-License-Identifier: AGPL-3.0-only
//! The 41 tools of the MCP server: descriptions, schemas, build-change rules, and execution against `exilekit`.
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
pub const NO_BUILD: &[&str] = &["prices", "mod_values", "search_item", "price_item", "sales", "combos", "stash", "stash_map"];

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

/// Build the full registry of all 41 MCP tools backed by `Settings` and a concurrent PoB `Engines` pool.
pub fn registry(settings: Settings) -> HashMap<String, ToolSpec> {
    let install = pob_install(&settings);
    let lua = lua_dir(&settings.home);
    let cache = settings.home.join("data").join("pob_cache");
    let make = {
        let (i, l, c) = (install.clone(), lua.clone(), cache.clone());
        move || Engine::open(&i, &l, &c)
    };
    let make2 = {
        let (i, l, c) = (install.clone(), lua.clone(), cache.clone());
        move || Engine::open(&i, &l, &c)
    };
    let pool = Arc::new(Engines::new(make, make2, drop));
    let s = Arc::new(settings);
    let mut tools: HashMap<String, ToolSpec> = HashMap::new();
    let mut add = |name: &str, desc: &str, sch: Value, f: ToolFn| {
        tools.insert(name.into(), ToolSpec { description: desc.into(), schema: sch, run: f });
    };

    let common_build = text_prop(&format!("Build name from list_builds, an absolute path to a .xml/build-code file, or working (see wear_items). Default: {}", s.build));
    let common_loadout = text_prop("Tree/skill/item set title, for builds with several");
    let common_boss = json!({"type": "string", "enum": ["None", "Boss", "Pinnacle"], "description": "Enemy type"});
    let common_off = text_prop(&format!("Comma-separated skills to disable, default '{}'; empty = none", s.disabled_skills));
    let skill_prop = text_prop("Active skill name, e.g. Lightning Arrow");
    let cond_prop = text_prop("PoB configuration flags that are always on, comma separated, e.g. conditionEnemyShocked");
    let some_prop = text_prop("PoB configuration flags that hold part of the time, e.g. conditionEnemyElectrocuted");
    let up_prop = json!({"type": "number", "minimum": 0, "maximum": 1, "description": "Share of the time 'sometimes' holds, default 0.3 (a guess)"});
    let all_kinds = KINDS.iter().map(|k| k.name).collect::<Vec<_>>().join(", ");
    let max_budget = s.budgets.iter().copied().fold(0.0_f64, f64::max) as i64;

    // 1. list_builds
    add("list_builds", "List saved Path of Building (PoE2) builds.", schema(json!({}), &[]), Arc::new(|_| Ok(list_builds_in(&builds_dir()))));

    // 2. stats
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "stats",
            "Life, resistances, attributes, spirit, augments and instilled notable, DPS of the main or given skill, skill setup, supports that block each other and effects PoB does not count.",
            schema(json!({"build": common_build, "loadout": common_loadout, "boss": common_boss, "off": common_off, "skill": skill_prop, "conditions": cond_prop}), &[]),
            Arc::new(move |mut args| {
                let off = args.entry("off").or_insert_with(|| json!(s.disabled_skills)).as_str().unwrap_or("").to_owned();
                let out = run_script(&pool, &s, "stats.lua", &args, &["loadout", "skill", "off", "boss", "conditions"])?;
                Ok(format!("{out}\nDisabled: {}", if off.is_empty() { "nothing" } else { &off }))
            }),
        );
    }

    // 3. skills
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "skills",
            "Every skill of the build side by side: damage to a boss and to a normal enemy, mana and Runic Ward cost, how many enemies it reaches, and what PoB leaves out.",
            schema(json!({"build": common_build, "loadout": common_loadout, "conditions": cond_prop}), &[]),
            Arc::new(move |args| {
                let path = resolve_build(&s, s_arg(&args, "build"))?;
                let xml = pob_engine::load_build(&path)?;
                let text = with_engine(&pool, |eng| skills::value(eng, &xml, s_arg(&args, "conditions").unwrap_or(""), s_arg(&args, "loadout"), &s.disabled_skills))?;
                Ok(headed(&path, &text))
            }),
        );
    }

    // 4. weak_spots
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "weak_spots",
            "Why does the character die, worst first with a fix, and which numbers are wasted.",
            schema(json!({"build": common_build, "conditions": cond_prop}), &[]),
            Arc::new(move |args| {
                let path = resolve_build(&s, s_arg(&args, "build"))?;
                let xml = pob_engine::load_build(&path)?;
                let text = with_engine(&pool, |eng| weak_spots::value(eng, &xml, s_arg(&args, "conditions").unwrap_or(""), &s))?;
                Ok(headed(&path, &text))
            }),
        );
    }

    // 5. best_supports
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "best_supports",
            "Best support gems for a skill by PoB DPS, and which ones PoB does not calculate. Also for a skill that holds others or sits inside one.",
            schema(
                json!({"build": common_build, "loadout": common_loadout, "boss": common_boss, "off": common_off, "skill": skill_prop,
                       "sockets": {"type": "integer", "minimum": 1, "maximum": 5, "description": "Support sockets, default 5"},
                       "exclude": text_prop("Support families to leave out. Default 'Hit and Run,Ambrosia'; empty = none"),
                       "lineage": {"type": "string", "enum": ["0", "1"], "description": "1 = include lineage supports"},
                       "top": {"type": "integer", "description": "Strongest singles to search, default 30, 0 = all (slow)"}}),
                &["skill"],
            ),
            Arc::new(move |mut args| {
                args.entry("off").or_insert_with(|| json!(s.disabled_skills));
                let path = resolve_build(&s, s_arg(&args, "build"))?;
                let xml = pob_engine::load_build(&path)?;
                let mut map = BTreeMap::new();
                for (k, v) in args {
                    if let Some(st) = v.as_str() {
                        map.insert(k, st.to_owned());
                    } else if !v.is_null() {
                        map.insert(k, v.to_string());
                    }
                }
                let text = with_engine(&pool, |eng| supports::value(eng, &xml, map, &s))?;
                Ok(headed(&path, &text))
            }),
        );
    }

    // 6. compare_item
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "compare_item",
            "What changes if an item is equipped: DPS, life, resistances, attributes, spirit.",
            schema(
                json!({"build": common_build, "loadout": common_loadout, "boss": common_boss, "off": common_off, "skill": skill_prop,
                       "item": text_prop("Item text: Ctrl+C from the game or trade site, or PoB item text"),
                       "slot": text_prop("Only this slot, e.g. Ring 1")}),
                &["item"],
            ),
            Arc::new(move |mut args| {
                args.entry("off").or_insert_with(|| json!(s.disabled_skills));
                run_script(&pool, &s, "item.lua", &args, &["item", "slot", "loadout", "skill", "off", "boss"])
            }),
        );
    }

    // 7. import_character
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "import_character",
            "Refresh a build from the live character (tree, jewels, items, skills) with PoB's own import code, no window. The old file is backed up.",
            schema(
                json!({"build": text_prop(&format!("Build file name, default {}", s.build)), "character": text_prop(&format!("Character name, default {}", s.character))}),
                &[],
            ),
            Arc::new(move |args| {
                let name = s_arg(&args, "build").unwrap_or(&s.build).to_owned();
                let ch = s_arg(&args, "character").unwrap_or(&s.character).to_owned();
                let synced = with_engine(&pool, |eng| pob_sync::sync(eng, &name, &ch, &s))?;
                let mut st_args = Map::new();
                st_args.insert("build".into(), json!(name));
                st_args.insert("off".into(), json!(s.disabled_skills));
                let st = run_script(&pool, &s, "stats.lua", &st_args, &["loadout", "skill", "off", "boss", "conditions"])?;
                Ok(format!("{synced}\n{st}\nDisabled: {}", if s.disabled_skills.is_empty() { "nothing" } else { &s.disabled_skills }))
            }),
        );
    }

    // 8. find_upgrades
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "find_upgrades",
            "Search the trade site for one slot, for the modifiers PoB finds best on this character, equip every listing found in PoB and return the best per price step, with links. Read-only.",
            schema(
                json!({"slot": text_prop(&format!("Kind of item: {all_kinds}; or the name of any base. Not needed with base")),
                       "max_price": {"type": "number", "description": format!("Highest price in exalted, default {max_budget}")},
                       "level": {"type": "integer", "description": "Highest required level, default the character's"},
                       "fresh": {"type": "boolean", "description": "true = search again even if recent"},
                       "login": {"type": "boolean", "description": "true = search with the login made in PoB"},
                       "base": text_prop("Only this base type, any the game has, e.g. Kamasan Tiara"),
                       "require": {"type": "array", "items": {"type": "string"}, "description": "Required modifiers"},
                       "min_es": {"type": "integer", "description": "Least energy shield on the item (armour)"},
                       "min_ev": {"type": "integer", "description": "Least evasion on the item (armour)"},
                       "build": common_build}),
                &[],
            ),
            Arc::new(move |args| {
                let path = resolve_build(&s, s_arg(&args, "build"))?;
                let xml = pob_engine::load_build(&path)?;
                let mut market = Market::open(&s).map_err(|e| e.to_string())?;
                market.site.until = Some(market.site.clock.now() + SEARCH_FOR);
                let use_login = args.get("login").and_then(Value::as_bool).unwrap_or(s.trade_login);
                if use_login {
                    let login_eng = Engine::open(&pob_install(&s), &lua_dir(&s.home), &s.home.join("data").join("pob_cache"))?;
                    market.site.login = Some(Arc::new(trade_login::Login::new(login_eng, xml.clone())));
                }
                let usual: Vec<i64> = s.budgets.iter().map(|&b| b as i64).collect();
                let budgets = f_arg(&args, "max_price").map(|hi| searches::price_steps(&usual, hi));
                let opts = SearchOptions {
                    base: s_arg(&args, "base").map(str::to_owned),
                    require: list_arg(&args, "require"),
                    min_es: i_arg(&args, "min_es"),
                    min_ev: i_arg(&args, "min_ev"),
                };
                let slot = s_arg(&args, "slot").unwrap_or("");
                let level = i_arg(&args, "level").map(|l| l as u32);
                let fresh = b_arg(&args, "fresh");
                let (report, _) = with_engine(&pool, |eng| find_upgrades::rank(eng, &xml, slot, budgets.as_deref(), level, false, fresh, &mut market, &s, &opts))?;
                Ok(report)
            }),
        );
    }

    // 9. check_set
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "check_set",
            "Equip several items TOGETHER and report the total change and what breaks.",
            schema(json!({"items": {"type": "array", "items": {"type": "string"}}, "build": common_build}), &["items"]),
            Arc::new(move |args| {
                let path = resolve_build(&s, s_arg(&args, "build"))?;
                let xml = pob_engine::load_build(&path)?;
                let mut market = Market::open(&s).map_err(|e| e.to_string())?;
                let items = list_arg(&args, "items");
                let data = s.home.join("data");
                with_engine(&pool, |eng| check_set::check(eng, &xml, &items, Some(&mut market), &s, &data))
            }),
        );
    }

    // 10. best_set
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "best_set",
            "The best set of items for a whole budget out of the listings find_upgrades has saved, measured together, with the order to buy in.",
            schema(
                json!({"budget": {"type": "number", "description": "Exalted for the whole set"},
                       "slots": {"type": "array", "items": {"type": "string"}},
                       "hours": {"type": "number", "description": "Oldest search used, default 48"},
                       "damage_first": {"type": "boolean"}, "build": common_build}),
                &["budget"],
            ),
            Arc::new(move |args| {
                let path = resolve_build(&s, s_arg(&args, "build"))?;
                let xml = pob_engine::load_build(&path)?;
                let mut market = Market::open(&s).map_err(|e| e.to_string())?;
                let budget = f_arg(&args, "budget").ok_or_else(|| "budget is required".to_owned())?;
                let slots = list_arg(&args, "slots");
                let hours = f_arg(&args, "hours").unwrap_or(best_set::HOURS);
                let damage_first = b_arg(&args, "damage_first");
                with_engine(&pool, |eng| best_set::value(eng, &xml, &mut market, budget, &slots, hours, damage_first, &s))
            }),
        );
    }

    // 11. passive_value
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "passive_value",
            "What passives are worth per point: the weakest allocated ones and the best guide passives not taken yet.",
            schema(
                json!({"build": common_build, "skill": skill_prop, "guide_build": text_prop(&format!("Default {}", s.guide_build)), "loadout": common_loadout, "conditions": cond_prop}),
                &[],
            ),
            Arc::new(move |args| {
                let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
                let guide = pob_engine::load_build(&resolve_build(&s, Some(s_arg(&args, "guide_build").unwrap_or(&s.guide_build)))?)?;
                with_engine(&pool, |eng| {
                    passives::value(eng, &xml, Some(&guide), s_arg(&args, "loadout"), s_arg(&args, "conditions").unwrap_or(""), s_arg(&args, "skill"), &s)
                })
            }),
        );
    }

    // 12. passive_swaps
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "passive_swaps",
            "Every notable near the allocated tree (not only the guide's), a plan for the next points and swaps of allocated passives, each measured as a whole.",
            schema(
                json!({"build": common_build, "conditions": cond_prop, "sometimes": some_prop, "uptime": up_prop,
                       "points": {"type": "integer", "description": "Plan this many new points, default 0"},
                       "near": {"type": "integer", "description": "Most points on the way to a notable, default 5"}}),
                &[],
            ),
            Arc::new(move |args| {
                let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
                with_engine(&pool, |eng| {
                    passives::swaps(
                        eng,
                        &xml,
                        i_arg(&args, "points").unwrap_or(0) as usize,
                        i_arg(&args, "near").unwrap_or(5) as usize,
                        s_arg(&args, "conditions").unwrap_or(""),
                        s_arg(&args, "sometimes").unwrap_or(""),
                        uptime_arg(&args),
                        &s,
                    )
                })
            }),
        );
    }

    // 13. instill_value
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "instill_value",
            "Notables to instill on the worn amulet: gain, price of the emotions and the uptime from which each beats the worn one.",
            schema(json!({"build": common_build, "conditions": cond_prop, "sometimes": some_prop, "uptime": up_prop, "max_price": {"type": "number"}}), &[]),
            Arc::new(move |args| {
                let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
                let mut market = Market::open(&s).map_err(|e| e.to_string())?;
                with_engine(&pool, |eng| {
                    instills::value(
                        eng,
                        &xml,
                        &mut market,
                        s_arg(&args, "conditions").unwrap_or(""),
                        s_arg(&args, "sometimes").unwrap_or(""),
                        uptime_arg(&args),
                        f_arg(&args, "max_price"),
                        &s,
                    )
                })
            }),
        );
    }

    // 14. augment_value
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "augment_value",
            "Every rune, soul core and idol for the sockets of a worn item, or of one to buy: gain, price and the best for its price.",
            schema(
                json!({"slot": {"type": "string", "enum": ["weapon", "helmet", "body", "gloves", "boots"]}, "build": common_build, "conditions": cond_prop,
                       "item": text_prop("An item that is not worn yet"), "owned": {"type": "array", "items": {"type": "string"}}, "max_price": {"type": "number"}}),
                &["slot"],
            ),
            Arc::new(move |args| {
                let mut xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
                let mut market = Market::open(&s).map_err(|e| e.to_string())?;
                let slot = s_arg(&args, "slot").ok_or_else(|| "slot is required".to_owned())?;
                let owned = list_arg(&args, "owned");
                let data = s.home.join("data");
                let work = working_path(&s);
                with_engine(&pool, |eng| {
                    if let Some(item) = s_arg(&args, "item") {
                        wear::wear(eng, &xml, &[item.to_owned()], &[], &data, &work)?;
                        xml = pob_engine::load_build(&work)?;
                    }
                    augments::value(eng, &xml, &mut market, slot, s_arg(&args, "conditions").unwrap_or(""), f_arg(&args, "max_price"), &owned, &s)
                })
            }),
        );
    }

    // 15. craft_odds
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "craft_odds",
            "Is a Normal, Magic or Rare item worth crafting on: which modifiers to keep, the best that can roll, odds and cost to beat the worn item, plans and when to stop.",
            schema(
                json!({"item": text_prop("Item text with its item level"), "slot": text_prop("Slot to compare with"),
                       "goal": {"type": "number"}, "worth": {"type": "number"}, "runes": {"type": "array", "items": {"type": "string"}},
                       "bloodvial": {"type": "number"}, "spare_attributes": {"type": "number"}, "conditions": cond_prop, "build": common_build}),
                &["item"],
            ),
            Arc::new(move |args| {
                let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
                let mut market = Market::open(&s).map_err(|e| e.to_string())?;
                let item = s_arg(&args, "item").ok_or_else(|| "item is required".to_owned())?;
                let runes = list_arg(&args, "runes").join(",");
                with_engine(&pool, |eng| {
                    crafting::value(
                        eng,
                        &xml,
                        &mut market,
                        item,
                        s_arg(&args, "slot").unwrap_or(""),
                        f_arg(&args, "goal").unwrap_or(5.0),
                        &runes,
                        f_arg(&args, "spare_attributes").unwrap_or(0.0),
                        s_arg(&args, "conditions").unwrap_or(""),
                        f_arg(&args, "worth").unwrap_or(300.0),
                        f_arg(&args, "bloodvial"),
                        &s,
                    )
                })
            }),
        );
    }

    // 16. spirit_options
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "spirit_options",
            "Persistent skills (heralds, buffs) the free spirit allows, what they do and what PoB counts.",
            schema(json!({"build": common_build, "conditions": cond_prop, "spirit": {"type": "integer"}}), &[]),
            Arc::new(move |args| {
                let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
                with_engine(&pool, |eng| spirit::value(eng, &xml, i_arg(&args, "spirit").map(|v| v as i32), s_arg(&args, "conditions").unwrap_or(""), &s))
            }),
        );
    }

    // 17. simulate_set
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "simulate_set",
            "Another guide loadout (tree, jewels, skills) with the worn equipment and the given items.",
            schema(
                json!({"loadout": text_prop("Guide loadout, e.g. Mana Aspirational"),
                       "items": {"type": "array", "items": {"type": "string"}}, "mods": {"type": "array", "items": {"type": "string"}},
                       "conditions": cond_prop, "build": common_build, "guide_build": text_prop(&format!("Default {}", s.guide_build))}),
                &["loadout"],
            ),
            Arc::new(move |args| {
                let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
                let guide = pob_engine::load_build(&resolve_build(&s, Some(s_arg(&args, "guide_build").unwrap_or(&s.guide_build)))?)?;
                let mut market = Market::open(&s).map_err(|e| e.to_string())?;
                let loadout = s_arg(&args, "loadout").ok_or_else(|| "loadout is required".to_owned())?;
                let items = list_arg(&args, "items");
                let mods = list_arg(&args, "mods");
                let data = s.home.join("data");
                with_engine(&pool, |eng| {
                    simulate::simulate(eng, &xml, &guide, loadout, &items, &mods, s_arg(&args, "conditions").unwrap_or(""), Some(&mut market), &s, &data)
                })
            }),
        );
    }

    // 18. campaign_rewards
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "campaign_rewards",
            "Permanent campaign rewards (spirit, resistances, life...) that the build does not have.",
            schema(json!({"build": common_build}), &[]),
            Arc::new(move |args| {
                let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
                with_engine(&pool, |eng| passives::campaign(eng, &xml))
            }),
        );
    }

    // 19. search_item
    {
        let s = s.clone();
        add(
            "search_item",
            "Cheapest listings of a named base or unique: trial keys, jewels, uniques. Read-only.",
            schema(
                json!({"name": text_prop("Base type or unique name"), "unique": {"type": "boolean"}, "min_ilvl": {"type": "integer"},
                       "max_price": {"type": "number"}, "require": {"type": "array", "items": {"type": "string"}}, "links": {"type": "boolean"}}),
                &["name"],
            ),
            Arc::new(move |args| {
                let mut market = Market::open(&s).map_err(|e| e.to_string())?;
                market.site.until = Some(market.site.clock.now() + SEARCH_FOR);
                let name = s_arg(&args, "name").ok_or_else(|| "name is required".to_owned())?;
                search_item::find(
                    &mut market,
                    name,
                    b_arg(&args, "unique"),
                    i_arg(&args, "min_ilvl").map(|v| v as u32),
                    f_arg(&args, "max_price"),
                    &list_arg(&args, "require"),
                    10,
                    b_arg(&args, "links"),
                )
                .map_err(|e| e.to_string())
            }),
        );
    }

    // 20. prices
    {
        let s = s.clone();
        add(
            "prices",
            "Prices in exalted from poe.ninja: currency, essences, omens, runes and uniques. Sends no search to the trade site.",
            schema(json!({"names": text_prop("Names or parts of names, comma separated")}), &["names"]),
            Arc::new(move |args| {
                let mut market = Market::open(&s).map_err(|e| e.to_string())?;
                search_item::prices(&mut market, s_arg(&args, "names").unwrap_or("")).map_err(|e| e.to_string())
            }),
        );
    }

    // 21. what_next
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "what_next",
            "Everything to improve now in one list: passives, jewel sockets nearby, instill, runes, gem levels, quality, runeforging, catalysts, desecrating and reforging the worn items, and the results of the last find_upgrades.",
            schema(
                json!({"build": common_build, "conditions": cond_prop, "sometimes": some_prop, "uptime": up_prop,
                       "budget": {"type": "number"}, "damage_first": {"type": "boolean"}}),
                &[],
            ),
            Arc::new(move |args| {
                let bname = s_arg(&args, "build").unwrap_or(&s.build);
                let xml = pob_engine::load_build(&resolve_build(&s, Some(bname))?)?;
                let mut market = Market::open(&s).map_err(|e| e.to_string())?;
                with_engine(&pool, |eng| {
                    what_next::value(
                        eng,
                        &xml,
                        bname,
                        &mut market,
                        f_arg(&args, "budget"),
                        s_arg(&args, "conditions").unwrap_or(""),
                        s_arg(&args, "sometimes").unwrap_or(""),
                        uptime_arg(&args),
                        b_arg(&args, "damage_first"),
                        &s,
                    )
                })
            }),
        );
    }

    // 22. fix_requirements
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "fix_requirements",
            "Attributes an item (or the worn gear) lacks and how to get them: passives to switch, runes and what they cost, a spare amulet for equipping.",
            schema(
                json!({"item": text_prop("Item text or saved listing name"), "slot": text_prop("Slot for the item"), "conditions": cond_prop, "build": common_build}),
                &[],
            ),
            Arc::new(move |args| {
                let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
                let mut market = Market::open(&s).map_err(|e| e.to_string())?;
                with_engine(&pool, |eng| {
                    requirements::value(eng, &xml, &mut market, s_arg(&args, "item"), s_arg(&args, "slot").unwrap_or(""), s_arg(&args, "conditions").unwrap_or(""), &s)
                })
            }),
        );
    }

    // 23. try_changes
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "try_changes",
            "Measure any combination of changes TOGETHER, in one call: items, runes, passives to take or refund, an instilled notable, supports, skills on or off, gem levels, quality, catalysts.",
            schema(
                json!({"changes": {"type": "array", "items": {"type": "string"}}, "conditions": cond_prop, "sometimes": some_prop,
                       "uptime": up_prop, "build": common_build, "save": {"type": "boolean"}}),
                &["changes"],
            ),
            Arc::new(move |args| {
                let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
                let mut market = Market::open(&s).map_err(|e| e.to_string())?;
                let list = list_arg(&args, "changes");
                let work = working_path(&s);
                with_engine(&pool, |eng| {
                    changes::value(
                        eng,
                        &xml,
                        &mut market,
                        &list,
                        s_arg(&args, "conditions").unwrap_or(""),
                        s_arg(&args, "sometimes").unwrap_or(""),
                        uptime_arg(&args),
                        b_arg(&args, "save"),
                        &s,
                        &work,
                    )
                })
            }),
        );
    }

    // 24. check_in
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "check_in",
            "START HERE when the user changed something or asks what to improve now: imports the live character, says what changed since the last check and what it did, and lists the next improvements (what_next).",
            schema(
                json!({"build": common_build, "character": text_prop(&format!("Default: {}", s.character)), "conditions": cond_prop, "sometimes": some_prop,
                       "uptime": up_prop, "budget": {"type": "number"}, "damage_first": {"type": "boolean"}}),
                &[],
            ),
            Arc::new(move |args| {
                let name = s_arg(&args, "build").unwrap_or(&s.build).to_owned();
                let ch = s_arg(&args, "character").unwrap_or(&s.character).to_owned();
                let path = resolve_build(&s, Some(&name))?;
                let mut market = Market::open(&s).map_err(|e| e.to_string())?;
                let cond = s_arg(&args, "conditions").unwrap_or("").to_owned();
                let some = s_arg(&args, "sometimes").unwrap_or("").to_owned();
                let up = uptime_arg(&args);
                let budget = f_arg(&args, "budget");
                let df = b_arg(&args, "damage_first");
                with_engine(&pool, |eng| {
                    let eng = std::cell::RefCell::new(eng);
                    check_in_with(
                        &s.home,
                        &name,
                        &path,
                        || pob_sync::sync(*eng.borrow_mut(), &name, &ch, &s),
                        pob_sync::diff,
                        |old, new| match (pob_engine::load_build(old), pob_engine::load_build(new)) {
                            (Ok(a), Ok(b)) => effects::report(*eng.borrow_mut(), &a, &b, &s).ok().filter(|t| !t.is_empty()).map_or(String::new(), |t| format!("\n{t}")),
                            _ => String::new(),
                        },
                        || {
                            let xml = pob_engine::load_build(&path)?;
                            what_next::value(*eng.borrow_mut(), &xml, &name, &mut market, budget, &cond, &some, up, df, &s)
                        },
                    )
                })
            }),
        );
    }

    // 25. mod_values
    {
        let s = s.clone();
        add(
            "mod_values",
            "What each modifier and pair of modifiers adds to the price of a kind of item, learned from every price and listing seen so far, and how far to trust it.",
            schema(json!({"item_class": text_prop("As on the item: Rings, Amulets, Bows...")}), &[]),
            Arc::new(move |args| {
                let mut market = Market::open(&s).map_err(|e| e.to_string())?;
                worth::report(&mut market, s_arg(&args, "item_class")).map_err(|e| e.to_string())
            }),
        );
    }

    // 26. wear_items
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "wear_items",
            "Make a working copy of the build with items and runes put on. Other tools then take build=working. The saved build is not changed.",
            schema(
                json!({"items": {"type": "array", "items": {"type": "string"}}, "augments": {"type": "array", "items": {"type": "string"}}, "build": common_build}),
                &[],
            ),
            Arc::new(move |args| {
                let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
                let items = list_arg(&args, "items");
                let augs = list_arg(&args, "augments");
                let data = s.home.join("data");
                let work = working_path(&s);
                let done = with_engine(&pool, |eng| wear::wear(eng, &xml, &items, &augs, &data, &work))?;
                let mut st_args = Map::new();
                st_args.insert("build".into(), json!("working"));
                st_args.insert("off".into(), json!(s.disabled_skills));
                let st = run_script(&pool, &s, "stats.lua", &st_args, &["loadout", "skill", "off", "boss", "conditions"])?;
                Ok(format!("{done}\n{st}\nDisabled: {}", if s.disabled_skills.is_empty() { "nothing" } else { &s.disabled_skills }))
            }),
        );
    }

    // 27. gem_quality
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "gem_quality",
            "What 20% quality does on each skill gem: gain, price, and the effects PoB does not count.",
            schema(json!({"build": common_build, "conditions": cond_prop}), &[]),
            Arc::new(move |args| {
                let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
                let mut market = Market::open(&s).map_err(|e| e.to_string())?;
                with_engine(&pool, |eng| gems::value(eng, &xml, &mut market, s_arg(&args, "conditions").unwrap_or(""), &s))
            }),
        );
    }

    // 28. polish
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "polish",
            "What can be raised on the worn things without new items: gem levels, weapon and armour quality, runeforged bases and catalysts, with prices.",
            schema(json!({"build": common_build, "conditions": cond_prop}), &[]),
            Arc::new(move |args| {
                let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
                let mut market = Market::open(&s).map_err(|e| e.to_string())?;
                with_engine(&pool, |eng| polish::value(eng, &xml, &mut market, s_arg(&args, "conditions").unwrap_or(""), &s))
            }),
        );
    }

    // 29. condition_value
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "condition_value",
            "What each fight condition adds to damage and EHP while it holds.",
            schema(json!({"build": common_build, "conditions": cond_prop}), &[]),
            Arc::new(move |args| {
                let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
                with_engine(&pool, |eng| extras::conditions_value(eng, &xml, s_arg(&args, "conditions").unwrap_or(""), &s))
            }),
        );
    }

    // 30. affinity_value
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "affinity_value",
            "What every affinity (jewel Pale Sovereign's Demand) gives with the worn items and which bonus comes next.",
            schema(json!({"build": common_build, "conditions": cond_prop}), &[]),
            Arc::new(move |args| {
                let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
                with_engine(&pool, |eng| extras::affinities_value(eng, &xml, s_arg(&args, "conditions").unwrap_or(""), &s))
            }),
        );
    }

    // 31. weapon_set_value
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "weapon_set_value",
            "Is a second weapon set worth it: passives swapped for one skill only and saved listings that are better for one skill.",
            schema(json!({"build": common_build, "conditions": cond_prop, "near": {"type": "integer"}, "budget": {"type": "number"}}), &[]),
            Arc::new(move |args| {
                let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
                let mut market = Market::open(&s).map_err(|e| e.to_string())?;
                with_engine(&pool, |eng| {
                    weapon_sets::value(
                        eng,
                        &xml,
                        &mut market,
                        i_arg(&args, "near").unwrap_or(5) as usize,
                        f_arg(&args, "budget").unwrap_or(300.0),
                        s_arg(&args, "conditions").unwrap_or(""),
                        &s,
                    )
                })
            }),
        );
    }

    // 32. timeless_value
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "timeless_value",
            "Is a Timeless jewel worth a socket: value of an average and of the best jewel, or with seen the exact value of one that is in the socket.",
            schema(
                json!({"build": common_build, "conditions": cond_prop, "socket": text_prop("Number of the socket, as in Jewel 36634"),
                       "seen": {"type": "object", "additionalProperties": {"type": "string"}}}),
                &[],
            ),
            Arc::new(move |args| {
                let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
                let seen_str = args
                    .get("seen")
                    .and_then(Value::as_object)
                    .map(|m| m.iter().filter_map(|(k, v)| Some(format!("{k}={}", v.as_str()?))).collect::<Vec<_>>().join(";"))
                    .filter(|s| !s.is_empty());
                with_engine(&pool, |eng| timeless::value(eng, &xml, s_arg(&args, "socket"), seen_str.as_deref(), s_arg(&args, "conditions").unwrap_or(""), &s))
            }),
        );
    }

    // 33. price_item
    {
        let s = s.clone();
        add(
            "price_item",
            "What people ask for an item like this one: same special modifiers, similar rolls, corrupted and not corrupted apart.",
            schema(json!({"item": text_prop("Item text, best the advanced copy (Ctrl+Alt+C)")}), &["item"]),
            Arc::new(move |args| {
                let mut market = Market::open(&s).map_err(|e| e.to_string())?;
                let item = s_arg(&args, "item").ok_or_else(|| "item is required".to_owned())?;
                price_item::value(&mut market, item).map_err(|e| e.to_string())
            }),
        );
    }

    // 34. sell_plan
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "sell_plan",
            "Before selling a Rare, Magic or Normal item: sell as it is, or improve it cheaply first?",
            schema(
                json!({"item": text_prop("Item text"), "max_cost": {"type": "number"}, "price": {"type": "number"}, "refresh": {"type": "integer"}, "build": common_build}),
                &["item"],
            ),
            Arc::new(move |args| {
                let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
                let mut market = Market::open(&s).map_err(|e| e.to_string())?;
                let item = s_arg(&args, "item").ok_or_else(|| "item is required".to_owned())?;
                with_engine(&pool, |eng| {
                    sell_plan::value(
                        eng,
                        &xml,
                        &mut market,
                        item,
                        f_arg(&args, "max_cost").unwrap_or(100.0),
                        f_arg(&args, "price"),
                        i_arg(&args, "refresh").unwrap_or(4) as usize,
                        &s,
                    )
                })
            }),
        );
    }

    // 35. sales
    {
        let s = s.clone();
        add(
            "sales",
            "The user's own listings and sales: what is open, what sold and for how much.",
            schema(
                json!({"action": {"type": "string", "enum": ["list", "sold", "withdrawn", "rules"]}, "item": text_prop("Name of the listed item"), "price": text_prop("What it sold for")}),
                &[],
            ),
            Arc::new(move |args| {
                let mut market = Market::open(&s).map_err(|e| e.to_string())?;
                let mut ledger = sales::Ledger::of(&market).map_err(|e| e.to_string())?;
                sales::value(&mut ledger, &mut market, s_arg(&args, "action").unwrap_or("list"), s_arg(&args, "item"), s_arg(&args, "price")).map_err(|e| e.to_string())
            }),
        );
    }

    // 36. combos
    {
        let s = s.clone();
        add(
            "combos",
            "Modifier combinations that buyers look for, per item class, with what people ask for them now.",
            schema(json!({"item_class": text_prop("As on the item: Rings, Amulets, Bows..."), "refresh": {"type": "integer"}, "learn": {"type": "boolean"}}), &[]),
            Arc::new(move |args| {
                let mut market = Market::open(&s).map_err(|e| e.to_string())?;
                let mut book = combos::Book::load(&market.site.data, &market.league).map_err(|e| e.to_string())?;
                let cls = s_arg(&args, "item_class");
                let refresh = i_arg(&args, "refresh").unwrap_or(4) as usize;
                let list: Vec<combos::Combo> = match cls {
                    Some(c) => book.combos.get(c).cloned().unwrap_or_default(),
                    None => book.combos.values().flatten().cloned().collect(),
                };
                if b_arg(&args, "learn")
                    && let Some(c) = cls
                {
                    let _ = combos::learn(&mut book, &mut market, c);
                }
                let _ = book.refresh(&mut market, &list, refresh);
                let text = match cls {
                    Some(c) => combos::report(&book, &mut market, c),
                    None => {
                        let mut kinds: Vec<String> = book.combos.keys().cloned().collect();
                        kinds.sort();
                        kinds.into_iter().map(|k| combos::report(&book, &mut market, &k)).collect::<Vec<_>>().join("\n\n")
                    }
                };
                Ok(text)
            }),
        );
    }

    // 37. corrupt_value
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "corrupt_value",
            "What a Vaal Orb could add to an item and what it could take away, measured in PoB.",
            schema(
                json!({"item": text_prop("Item text or listing name"), "slot": text_prop("e.g. Weapon 1"), "augment": text_prop("Augment for the extra socket"), "conditions": cond_prop, "build": common_build}),
                &[],
            ),
            Arc::new(move |args| {
                let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
                let data = s.home.join("data");
                with_engine(&pool, |eng| {
                    corruption::value(eng, &xml, s_arg(&args, "item"), s_arg(&args, "slot"), s_arg(&args, "augment"), s_arg(&args, "conditions").unwrap_or(""), &s, &data)
                })
            }),
        );
    }

    // 38. rebuild_guide
    {
        let (pool, s) = (pool.clone(), s.clone());
        add(
            "rebuild_guide",
            "Rebuild the Maxroll guide loadouts as a PoB build and check every tree node.",
            schema(
                json!({"planner": text_prop("Maxroll planner id"), "name": text_prop(&format!("Build file name, default {}", s.guide_build)),
                       "active": text_prop("Loadout opened by default"), "overwrite": {"type": "boolean"}}),
                &[],
            ),
            Arc::new(move |args| {
                let planner = s_arg(&args, "planner").unwrap_or(&s.planner);
                let name = s_arg(&args, "name").unwrap_or(&s.guide_build);
                if Path::new(name).file_name().and_then(|n| n.to_str()) != Some(name) {
                    return Err("name must be a plain file name".into());
                }
                let target = builds_dir().join(format!("{name}.xml"));
                if target.exists() && !b_arg(&args, "overwrite") {
                    return Err(format!("{} exists. Pass another name, or overwrite=true (a backup is made).", target.display()));
                }
                let tmp = env::temp_dir().join(format!("exilekit_guide_{}", std::process::id()));
                fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
                let raw_xml = tmp.join("raw.xml");
                let fitted_xml = tmp.join("fit.xml");
                let keep_tsv = tmp.join("keep.tsv");
                let gear = s.home.join("data").join("current_gear.txt");
                let active = s_arg(&args, "active").unwrap_or("Hybrid Endgame");
                let out_msg = build_to_pob::convert_dir(
                    &pob_install(&s),
                    &s.home.join("builds"),
                    gear.is_file().then_some(gear.as_path()),
                    &raw_xml,
                    100,
                    planner,
                    &s.planner,
                    active,
                )?;
                let (profiles, _) = build_to_pob::load_planner(planner)?;
                let mut keep_lines = vec![];
                for (title, variant) in &profiles {
                    let chosen: Vec<String> =
                        variant["attributes"].as_object().into_iter().flatten().filter(|(_, v)| v.as_u64().is_some_and(|c| c != 0)).map(|(k, _)| k.clone()).collect();
                    keep_lines.push(format!("{title}\t{}", chosen.join(",")));
                }
                fs::write(&keep_tsv, keep_lines.join("\n")).map_err(|e| e.to_string())?;
                let mut lua_args =
                    BTreeMap::from([("keep".into(), keep_tsv.to_string_lossy().replace('\\', "/")), ("out".into(), fitted_xml.to_string_lossy().replace('\\', "/"))]);
                if let Some(act) = s_arg(&args, "active") {
                    lua_args.insert("active".into(), act.into());
                }
                let fit = with_engine(&pool, |eng| eng.run("fit_attributes.lua", &pob_engine::load_build(&raw_xml)?, &lua_args))?;
                if target.exists() {
                    let backup = s.home.join("data").join("backup").join(format!("{name} {}.xml", Local::now().format("%Y-%m-%d %H%M%S")));
                    if let Some(p) = backup.parent() {
                        fs::create_dir_all(p).map_err(|e| e.to_string())?;
                    }
                    let _ = fs::copy(&target, &backup);
                }
                if let Some(p) = target.parent() {
                    fs::create_dir_all(p).map_err(|e| e.to_string())?;
                }
                fs::copy(&fitted_xml, &target).map_err(|e| e.to_string())?;
                let _ = fs::remove_dir_all(&tmp);
                Ok(format!("{out_msg}\n{fit}\nwritten: {}", target.display()))
            }),
        );
    }

    // 39. stash_map
    {
        add(
            "stash_map",
            "Opens the ExileKit desktop window on its stash page.",
            schema(json!({}), &[]),
            Arc::new(|_| {
                let exe = env::current_exe().map_err(|e| e.to_string())?;
                let dir = exe.parent().ok_or("Cannot locate the CLI folder")?;
                let bin =
                    ["ExileKit.exe", "exilekit-app.exe"].iter().map(|name| dir.join(name)).find(|file| file.is_file()).ok_or("Cannot find ExileKit beside the CLI")?;
                std::process::Command::new(bin)
                    .arg("stash")
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                    .map_err(|e| format!("Cannot start ExileKit: {e}"))?;
                Ok("Requested the Stash page in ExileKit.".into())
            }),
        );
    }

    // 40. stash
    {
        let s = s.clone();
        add(
            "stash",
            "The user's stash tabs as data, without the window: read, price, import and mark them.",
            schema(
                json!({"action": {"type": "string", "enum": ["tabs", "items", "item", "todo", "price", "import", "status", "stop", "mark"]},
                       "tab": text_prop("Name of a tab; default all"), "item": text_prop("Ref or words"), "show": {"type": "string"},
                       "find": text_prop("Words in name, class or modifiers"), "min_worth": {"type": "number"}, "limit": {"type": "integer"},
                       "state": {"type": "string"}, "price": text_prop("e.g. '2 chaos'"), "off": {"type": "boolean"}}),
                &[],
            ),
            Arc::new(move |args| {
                let ctx = stash_context(&s);
                let action = s_arg(&args, "action").unwrap_or("tabs");
                match action {
                    "tabs" => stash::summary(&ctx),
                    "items" => stash::table(
                        &ctx,
                        s_arg(&args, "tab"),
                        s_arg(&args, "show").unwrap_or("all"),
                        s_arg(&args, "find").unwrap_or(""),
                        f_arg(&args, "min_worth").unwrap_or(0.0),
                        i_arg(&args, "limit").unwrap_or(40) as usize,
                    ),
                    "item" => stash::describe_ref(&ctx, s_arg(&args, "item").ok_or_else(|| "give item".to_owned())?, s_arg(&args, "tab")),
                    "todo" => stash::to_do_text(&ctx, i_arg(&args, "limit").unwrap_or(40) as usize),
                    "status" => Ok(stash::status(&ctx)),
                    "stop" => {
                        let asked = stash_jobs::ask_to_stop(&stash_run::board_file(&ctx.data), ctx.clock.now()).map_err(|e| e.to_string())?;
                        Ok(if asked { "Asked the running background job to stop." } else { "Nothing runs in the background." }.into())
                    }
                    "mark" => stash::mark(
                        &ctx,
                        s_arg(&args, "item"),
                        s_arg(&args, "state").ok_or_else(|| "give state".to_owned())?,
                        s_arg(&args, "price"),
                        s_arg(&args, "tab"),
                        b_arg(&args, "off"),
                    ),
                    "price" => {
                        let tabs: Vec<String> = s_arg(&args, "tab").map(str::to_owned).into_iter().collect();
                        begin_stash_job(&s, Work::Price { only_new: tabs.is_empty(), tabs })
                    }
                    "import" => begin_stash_job(&s, Work::Import { account: exilekit::config::account(&s.home), keep_away: false }),
                    other => Err(format!("unknown action {other}")),
                }
            }),
        );
    }

    // 41. triage_items
    {
        let s = s.clone();
        add(
            "triage_items",
            "For collected items: equip, sell (approximate price), keep as base, salvage or disenchant.",
            schema(
                json!({"items": text_prop("Item texts separated by ====="), "file": text_prop("Items file"), "build": common_build,
                       "min_sell": {"type": "number"}, "prices": {"type": "boolean"}, "max_searched": {"type": "integer"},
                       "plan": {"type": "boolean"}, "max_cost": {"type": "number"}}),
                &[],
            ),
            Arc::new(move |args| {
                let mut market = Market::open(&s).map_err(|e| e.to_string())?;
                let (texts, save) = if let Some(raw) = s_arg(&args, "items") {
                    let parts: Vec<String> = raw.split("=====").map(|t| t.trim().to_owned()).filter(|t| is_item(t)).collect();
                    (parts, false)
                } else {
                    let path = s.home.join(s_arg(&args, "file").unwrap_or("data/stash_open.txt"));
                    (read_items(&path).map_err(|e| e.to_string())?, true)
                };
                if texts.is_empty() {
                    return Err("no items: pass items=<text> or collect items first".into());
                }
                let opts = TriageOptions {
                    min_sell: f_arg(&args, "min_sell").unwrap_or(2.0),
                    prices: args.get("prices").and_then(Value::as_bool).unwrap_or(true),
                    max_searched: Some(i_arg(&args, "max_searched").unwrap_or(8) as usize),
                    save,
                    ..TriageOptions::default()
                };
                triage::triage(&texts, &mut market, opts).map_err(|e| e.to_string())
            }),
        );
    }

    tools
}
