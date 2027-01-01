// SPDX-License-Identifier: AGPL-3.0-only
//! Saved builds and the live character: reading, importing, changing.
use super::*;

pub(super) const TOOLS: &[Make] =
    &[list_builds, stats, skills, weak_spots, import_character, check_in, what_next, try_changes, wear_items, rebuild_guide, fix_requirements, campaign_rewards];

fn list_builds(_: &Kit) -> Tool {
    tool("list_builds", "List saved Path of Building (PoE2) builds.", schema(json!({}), &[]), Arc::new(|_| Ok(list_builds_in(&builds_dir()))))
}

fn stats(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "stats",
        "Life, resistances, attributes, spirit, augments and instilled notable, DPS of the main or given skill, skill setup, supports that block each other and effects PoB does not count.",
        schema(json!({"build": kit.build, "loadout": kit.loadout, "boss": kit.boss, "off": kit.off, "skill": kit.skill, "conditions": kit.always}), &[]),
        Arc::new(move |mut args| {
            let off = args.entry("off").or_insert_with(|| json!(s.disabled_skills)).as_str().unwrap_or("").to_owned();
            let out = run_script(&pool, &s, "stats.lua", &args, &["loadout", "skill", "off", "boss", "conditions"])?;
            Ok(format!("{out}\nDisabled: {}", if off.is_empty() { "nothing" } else { &off }))
        }),
    )
}

fn skills(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "skills",
        "Every skill of the build side by side: damage to a boss and to a normal enemy, mana and Runic Ward cost, how many enemies it reaches, and what PoB leaves out.",
        schema(json!({"build": kit.build, "loadout": kit.loadout, "conditions": kit.always}), &[]),
        Arc::new(move |args| {
            let path = resolve_build(&s, s_arg(&args, "build"))?;
            let xml = pob_engine::load_build(&path)?;
            let text = with_engine(&pool, |eng| skills::value(eng, &xml, s_arg(&args, "conditions").unwrap_or(""), s_arg(&args, "loadout"), &s.disabled_skills))?;
            Ok(headed(&path, &text))
        }),
    )
}

fn weak_spots(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "weak_spots",
        "Why does the character die, worst first with a fix, and which numbers are wasted.",
        schema(json!({"build": kit.build, "conditions": kit.always}), &[]),
        Arc::new(move |args| {
            let path = resolve_build(&s, s_arg(&args, "build"))?;
            let xml = pob_engine::load_build(&path)?;
            let text = with_engine(&pool, |eng| weak_spots::value(eng, &xml, s_arg(&args, "conditions").unwrap_or(""), &s))?;
            Ok(headed(&path, &text))
        }),
    )
}

fn import_character(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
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
    )
}

fn check_in(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "check_in",
        "START HERE when the user changed something or asks what to improve now: imports the live character, says what changed since the last check and what it did, and lists the next improvements (what_next).",
        schema(
            json!({"build": kit.build, "character": text_prop(&format!("Default: {}", s.character)), "conditions": kit.always, "sometimes": kit.sometimes,
                       "uptime": kit.uptime, "budget": {"type": "number"}, "damage_first": {"type": "boolean"}}),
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
    )
}

fn what_next(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "what_next",
        "Everything to improve now in one list: passives, jewel sockets nearby, instill, runes, gem levels, quality, runeforging, catalysts, desecrating and reforging the worn items, and the results of the last find_upgrades.",
        schema(
            json!({"build": kit.build, "conditions": kit.always, "sometimes": kit.sometimes, "uptime": kit.uptime,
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
    )
}

fn try_changes(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "try_changes",
        "Measure any combination of changes TOGETHER, in one call: items, runes, passives to take or refund, an instilled notable, supports, skills on or off, gem levels, quality, catalysts.",
        schema(
            json!({"changes": {"type": "array", "items": {"type": "string"}}, "conditions": kit.always, "sometimes": kit.sometimes,
                       "uptime": kit.uptime, "build": kit.build, "save": {"type": "boolean"}}),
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
    )
}

fn wear_items(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "wear_items",
        "Make a working copy of the build with items and runes put on. Other tools then take build=working. The saved build is not changed.",
        schema(json!({"items": {"type": "array", "items": {"type": "string"}}, "augments": {"type": "array", "items": {"type": "string"}}, "build": kit.build}), &[]),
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
    )
}

fn rebuild_guide(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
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
    )
}

fn fix_requirements(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "fix_requirements",
        "Attributes an item (or the worn gear) lacks and how to get them: passives to switch, runes and what they cost, a spare amulet for equipping.",
        schema(json!({"item": text_prop("Item text or saved listing name"), "slot": text_prop("Slot for the item"), "conditions": kit.always, "build": kit.build}), &[]),
        Arc::new(move |args| {
            let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
            let mut market = Market::open(&s).map_err(|e| e.to_string())?;
            with_engine(&pool, |eng| {
                requirements::value(eng, &xml, &mut market, s_arg(&args, "item"), s_arg(&args, "slot").unwrap_or(""), s_arg(&args, "conditions").unwrap_or(""), &s)
            })
        }),
    )
}

fn campaign_rewards(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "campaign_rewards",
        "Permanent campaign rewards (spirit, resistances, life...) that the build does not have.",
        schema(json!({"build": kit.build}), &[]),
        Arc::new(move |args| {
            let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
            with_engine(&pool, |eng| passives::campaign(eng, &xml))
        }),
    )
}
