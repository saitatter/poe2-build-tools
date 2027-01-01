// SPDX-License-Identifier: AGPL-3.0-only
//! Skill gems, supports, spirit and what depends on conditions.
use super::*;

pub(super) const TOOLS: &[Make] = &[best_supports, spirit_options, gem_quality, polish, condition_value, affinity_value, weapon_set_value];

fn best_supports(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "best_supports",
        "Best support gems for a skill by PoB DPS, and which ones PoB does not calculate. Also for a skill that holds others or sits inside one.",
        schema(
            json!({"build": kit.build, "loadout": kit.loadout, "boss": kit.boss, "off": kit.off, "skill": kit.skill,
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
    )
}

fn spirit_options(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "spirit_options",
        "Persistent skills (heralds, buffs) the free spirit allows, what they do and what PoB counts.",
        schema(json!({"build": kit.build, "conditions": kit.always, "spirit": {"type": "integer"}}), &[]),
        Arc::new(move |args| {
            let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
            with_engine(&pool, |eng| spirit::value(eng, &xml, i_arg(&args, "spirit").map(|v| v as i32), s_arg(&args, "conditions").unwrap_or(""), &s))
        }),
    )
}

fn gem_quality(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "gem_quality",
        "What 20% quality does on each skill gem: gain, price, and the effects PoB does not count.",
        schema(json!({"build": kit.build, "conditions": kit.always}), &[]),
        Arc::new(move |args| {
            let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
            let mut market = Market::open(&s).map_err(|e| e.to_string())?;
            with_engine(&pool, |eng| gems::value(eng, &xml, &mut market, s_arg(&args, "conditions").unwrap_or(""), &s))
        }),
    )
}

fn polish(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "polish",
        "What can be raised on the worn things without new items: gem levels, weapon and armour quality, runeforged bases and catalysts, with prices.",
        schema(json!({"build": kit.build, "conditions": kit.always}), &[]),
        Arc::new(move |args| {
            let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
            let mut market = Market::open(&s).map_err(|e| e.to_string())?;
            with_engine(&pool, |eng| polish::value(eng, &xml, &mut market, s_arg(&args, "conditions").unwrap_or(""), &s))
        }),
    )
}

fn condition_value(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "condition_value",
        "What each fight condition adds to damage and EHP while it holds.",
        schema(json!({"build": kit.build, "conditions": kit.always}), &[]),
        Arc::new(move |args| {
            let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
            with_engine(&pool, |eng| extras::conditions_value(eng, &xml, s_arg(&args, "conditions").unwrap_or(""), &s))
        }),
    )
}

fn affinity_value(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "affinity_value",
        "What every affinity (jewel Pale Sovereign's Demand) gives with the worn items and which bonus comes next.",
        schema(json!({"build": kit.build, "conditions": kit.always}), &[]),
        Arc::new(move |args| {
            let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
            with_engine(&pool, |eng| extras::affinities_value(eng, &xml, s_arg(&args, "conditions").unwrap_or(""), &s))
        }),
    )
}

fn weapon_set_value(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "weapon_set_value",
        "Is a second weapon set worth it: passives swapped for one skill only and saved listings that are better for one skill.",
        schema(json!({"build": kit.build, "conditions": kit.always, "near": {"type": "integer"}, "budget": {"type": "number"}}), &[]),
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
    )
}
