// SPDX-License-Identifier: AGPL-3.0-only
//! The passive tree, instilled notables, augments and timeless jewels.
use super::*;

pub(super) const TOOLS: &[Make] = &[passive_value, passive_swaps, instill_value, augment_value, timeless_value];

fn passive_value(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "passive_value",
        "What passives are worth per point: the weakest allocated ones and the best guide passives not taken yet.",
        schema(
            json!({"build": kit.build, "skill": kit.skill, "guide_build": text_prop(&format!("Default {}", s.guide_build)), "loadout": kit.loadout, "conditions": kit.always}),
            &[],
        ),
        Arc::new(move |args| {
            let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
            let guide = pob_engine::load_build(&resolve_build(&s, Some(s_arg(&args, "guide_build").unwrap_or(&s.guide_build)))?)?;
            with_engine(&pool, |eng| {
                passives::value(eng, &xml, Some(&guide), s_arg(&args, "loadout"), s_arg(&args, "conditions").unwrap_or(""), s_arg(&args, "skill"), &s)
            })
        }),
    )
}

fn passive_swaps(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "passive_swaps",
        "Every notable near the allocated tree (not only the guide's), a plan for the next points and swaps of allocated passives, each measured as a whole.",
        schema(
            json!({"build": kit.build, "conditions": kit.always, "sometimes": kit.sometimes, "uptime": kit.uptime,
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
    )
}

fn instill_value(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "instill_value",
        "Notables to instill on the worn amulet: gain, price of the emotions and the uptime from which each beats the worn one.",
        schema(json!({"build": kit.build, "conditions": kit.always, "sometimes": kit.sometimes, "uptime": kit.uptime, "max_price": {"type": "number"}}), &[]),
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
    )
}

fn augment_value(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "augment_value",
        "Every rune, soul core and idol for the sockets of a worn item, or of one to buy: gain, price and the best for its price.",
        schema(
            json!({"slot": {"type": "string", "enum": ["weapon", "helmet", "body", "gloves", "boots"]}, "build": kit.build, "conditions": kit.always,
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
    )
}

fn timeless_value(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "timeless_value",
        "Is a Timeless jewel worth a socket: value of an average and of the best jewel, or with seen the exact value of one that is in the socket.",
        schema(
            json!({"build": kit.build, "conditions": kit.always, "socket": text_prop("Number of the socket, as in Jewel 36634"),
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
    )
}
