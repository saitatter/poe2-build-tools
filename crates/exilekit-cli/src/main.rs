// SPDX-License-Identifier: AGPL-3.0-only
//! CLI entry point (`exilekit-cli`) for MCP server and standalone command-line tools.
use exilekit::{
    character::build_to_pob,
    config::Settings,
    expedition::{self, vision},
    items::read_items,
    one, pob_engine, program, public_tabs,
    trade::{Market, search_item},
    triage::{self, TriageOptions},
};
use exilekit_cli::{mcp, tools};
use std::{
    env, io,
    path::{Path, PathBuf},
    process,
    sync::Arc,
};

const HELP: &str = "Usage: exilekit-cli <command> [args...]
Commands:
  mcp                         Start the MCP server over stdio (JSON-RPC 2.0)
  triage [FILE] [--no-prices] [--min-sell N] [--max-searched N]
  prices <NAMES>              Look up poe.ninja prices (comma separated)
  search <NAME> [--unique] [--min-ilvl N] [--max-price N]
  one <FILE>                  Price check a single item text file
  public-tabs [--account A]   Import public tabs from the trade site
  expedition <IMAGE>          Plan explosives on an Expedition map screenshot
  build-to-pob [DIR] [OUT]    Convert Maxroll .build files into one PoB XML
  stash [tabs|items|todo|status]
  train-models                Train pure-Rust GBDT price models from data/exilekit.db
";

fn run() -> Result<String, String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help") {
        return Ok(HELP.into());
    }
    let home = program::home();
    let settings = Settings::of(&home).map_err(|e| e.to_string())?;
    match args[0].as_str() {
        "mcp" => {
            let reg = Arc::new(tools::registry(settings));
            let stdin = io::stdin();
            let stdout = io::stdout();
            mcp::serve(stdin.lock(), stdout, reg).map_err(|e| e.to_string())?;
            Ok(String::new())
        }
        "triage" => {
            let mut file: Option<PathBuf> = None;
            let mut prices = true;
            let mut min_sell = 2.0;
            let mut max_searched = Some(8usize);
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--no-prices" => prices = false,
                    "--min-sell" if i + 1 < args.len() => {
                        i += 1;
                        min_sell = args[i].parse().map_err(|_| "bad --min-sell".to_owned())?;
                    }
                    "--max-searched" if i + 1 < args.len() => {
                        i += 1;
                        max_searched = Some(args[i].parse().map_err(|_| "bad --max-searched".to_owned())?);
                    }
                    other if !other.starts_with('-') => file = Some(PathBuf::from(other)),
                    _ => {}
                }
                i += 1;
            }
            let path = file.unwrap_or_else(|| settings.home.join("data").join("stash_open.txt"));
            let texts = read_items(&path).map_err(|e| e.to_string())?;
            let mut market = Market::open(&settings).map_err(|e| e.to_string())?;
            let mut out = String::new();
            if !pob_engine::installed(&tools::pob_install(&settings)) {
                out.push_str("Note: Path of Building is not installed, so equip/upgrade checks are skipped.\n");
            }
            let report = triage::triage(&texts, &mut market, TriageOptions { min_sell, prices, max_searched, ..TriageOptions::default() }).map_err(|e| e.to_string())?;
            out.push_str(&report);
            Ok(out)
        }
        "prices" => {
            let names = args.get(1).ok_or_else(|| "give comma-separated names".to_owned())?;
            let mut market = Market::open(&settings).map_err(|e| e.to_string())?;
            search_item::prices(&mut market, names).map_err(|e| e.to_string())
        }
        "search" => {
            let name = args.get(1).ok_or_else(|| "give item name".to_owned())?;
            let unique = args.iter().any(|a| a == "--unique");
            let mut market = Market::open(&settings).map_err(|e| e.to_string())?;
            search_item::find(&mut market, name, unique, None, None, &[], 10, false).map_err(|e| e.to_string())
        }
        "one" => {
            let path = args.get(1).ok_or_else(|| "give item text file".to_owned())?;
            let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
            let mut market = Market::open(&settings).map_err(|e| e.to_string())?;
            let opts = exilekit::stash_jobs::options(&settings.home.join("data"));
            let entry = one::price(&mut market, &text, opts.min_sell, None, true).map_err(|e| e.to_string())?;
            Ok(serde_json::to_string_pretty(&entry).unwrap_or_default())
        }
        "public-tabs" => {
            let mut market = Market::open(&settings).map_err(|e| e.to_string())?;
            let cfg_account =
                exilekit::config::read(&settings.home.join("config.json")).ok().and_then(|v| v.get("account")?.as_str().map(str::to_owned)).filter(|s| !s.is_empty());
            let account = args
                .windows(2)
                .find(|w| w[0] == "--account")
                .map(|w| w[1].clone())
                .or(cfg_account)
                .ok_or_else(|| "set account in settings or pass --account Name#1234".to_owned())?;
            let mut seen = public_tabs::Seen::new();
            let (entries, _total) = public_tabs::listings(&mut market, &account, &mut seen, &mut |_| {}, &mut |_| {}).map_err(|e| e.to_string())?;
            let base = settings.home.join("data").join("stash_open.txt");
            let known = public_tabs::bases(&tools::pob_install(&settings));
            let saved = public_tabs::save(&mut market, &base, &entries, &known, &exilekit::stash_icons::download, &mut |_| {}, false).map_err(|e| e.to_string())?;
            Ok(format!("Imported {} listings across {} tabs.", entries.len(), saved.len()))
        }
        "expedition" => {
            let path = args.get(1).ok_or_else(|| "give screenshot path".to_owned())?;
            let pic = vision::open_rgb(Path::new(path))?;
            let fitted = vision::fit_height(&pic);
            let icons_dir = settings.home.join("data").join("expedition").join("icons");
            let looks = vision::templates(&icons_dir);
            let icons = vision::read(&fitted, &looks);
            let det_looks = looks.get("detonator").map(Vec::as_slice).unwrap_or(&[]);
            let (start, _) = vision::detonator(&fitted, &icons, det_looks);
            let targets: Vec<expedition::Target> = icons
                .iter()
                .filter(|(k, ..)| k != "detonator" && k != "explosive")
                .map(|(k, x, y, _)| expedition::Target::new(k, f64::from(*x), f64::from(*y)))
                .collect();
            let marks = expedition::Marks::new(targets, start.map(|(x, y)| (f64::from(x), f64::from(y))));
            let values = expedition::parse_values("")?;
            let (chain, score) = marks.plan(15, 195.0, 95.0, &values, None, &[]);
            Ok(format!("Found {} icons, {} planned explosives (score {:.1}).", icons.len(), chain.len(), score))
        }
        "build-to-pob" => {
            let builds_dir = args.get(1).map(PathBuf::from).unwrap_or_else(|| settings.home.join("builds"));
            let out = args.get(2).map(PathBuf::from).unwrap_or_else(|| tools::builds_dir().join(format!("{}.xml", settings.guide_build)));
            let gear = settings.home.join("data").join("current_gear.txt");
            build_to_pob::convert_dir(
                &tools::pob_install(&settings),
                &builds_dir,
                gear.is_file().then_some(gear.as_path()),
                &out,
                100,
                &settings.planner,
                &settings.planner,
                "Hybrid Endgame",
            )
        }
        "stash" => {
            let action = args.get(1).map(String::as_str).unwrap_or("tabs");
            let reg = tools::registry(settings);
            let mut map = serde_json::Map::new();
            map.insert("action".into(), serde_json::json!(action));
            (reg["stash"].run)(map)
        }
        "train-models" => {
            let started = std::time::Instant::now();
            let s = exilekit::estimates::train(&settings.home.join("data"), &settings.league)?;
            Ok(format!(
                "Trained Rust GBDT for {} in {:.0} ms: {} examples, {} class models, validation order {:.2}, half within x{:.1}, rmse {:.2} (useful={}).",
                s.league,
                started.elapsed().as_secs_f64() * 1000.0,
                s.examples,
                s.classes,
                s.order,
                s.half_within,
                s.rmse,
                s.useful
            ))
        }
        other => Err(format!("unknown command: {other}\n{HELP}")),
    }
}

fn main() {
    match run() {
        Ok(out) => {
            if !out.is_empty() {
                println!("{out}");
            }
        }
        Err(err) => {
            eprintln!("{err}");
            process::exit(1);
        }
    }
}
