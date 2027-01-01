// SPDX-License-Identifier: AGPL-3.0-only
//! Items on the trade site, and how they do on the character.
use super::*;

pub(super) const TOOLS: &[Make] = &[compare_item, find_upgrades, check_set, best_set, simulate_set, search_item, prices, price_item, sales, combos];

fn compare_item(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "compare_item",
        "What changes if an item is equipped: DPS, life, resistances, attributes, spirit.",
        schema(
            json!({"build": kit.build, "loadout": kit.loadout, "boss": kit.boss, "off": kit.off, "skill": kit.skill,
                       "item": text_prop("Item text: Ctrl+C from the game or trade site, or PoB item text"),
                       "slot": text_prop("Only this slot, e.g. Ring 1")}),
            &["item"],
        ),
        Arc::new(move |mut args| {
            args.entry("off").or_insert_with(|| json!(s.disabled_skills));
            run_script(&pool, &s, "item.lua", &args, &["item", "slot", "loadout", "skill", "off", "boss"])
        }),
    )
}

fn find_upgrades(kit: &Kit) -> Tool {
    let all_kinds = KINDS.iter().map(|k| k.name).collect::<Vec<_>>().join(", ");
    let max_budget = kit.most();
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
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
                       "build": kit.build}),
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
    )
}

fn check_set(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "check_set",
        "Equip several items TOGETHER and report the total change and what breaks.",
        schema(json!({"items": {"type": "array", "items": {"type": "string"}}, "build": kit.build}), &["items"]),
        Arc::new(move |args| {
            let path = resolve_build(&s, s_arg(&args, "build"))?;
            let xml = pob_engine::load_build(&path)?;
            let mut market = Market::open(&s).map_err(|e| e.to_string())?;
            let items = list_arg(&args, "items");
            let data = s.home.join("data");
            with_engine(&pool, |eng| check_set::check(eng, &xml, &items, Some(&mut market), &s, &data))
        }),
    )
}

fn best_set(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "best_set",
        "The best set of items for a whole budget out of the listings find_upgrades has saved, measured together, with the order to buy in.",
        schema(
            json!({"budget": {"type": "number", "description": "Exalted for the whole set"},
                       "slots": {"type": "array", "items": {"type": "string"}},
                       "hours": {"type": "number", "description": "Oldest search used, default 48"},
                       "damage_first": {"type": "boolean"}, "build": kit.build}),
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
    )
}

fn simulate_set(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "simulate_set",
        "Another guide loadout (tree, jewels, skills) with the worn equipment and the given items.",
        schema(
            json!({"loadout": text_prop("Guide loadout, e.g. Mana Aspirational"),
                       "items": {"type": "array", "items": {"type": "string"}}, "mods": {"type": "array", "items": {"type": "string"}},
                       "conditions": kit.always, "build": kit.build, "guide_build": text_prop(&format!("Default {}", s.guide_build))}),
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
    )
}

fn search_item(kit: &Kit) -> Tool {
    let s = kit.settings.clone();
    tool(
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
    )
}

fn prices(kit: &Kit) -> Tool {
    let s = kit.settings.clone();
    tool(
        "prices",
        "Prices in exalted from poe.ninja: currency, essences, omens, runes and uniques. Sends no search to the trade site.",
        schema(json!({"names": text_prop("Names or parts of names, comma separated")}), &["names"]),
        Arc::new(move |args| {
            let mut market = Market::open(&s).map_err(|e| e.to_string())?;
            search_item::prices(&mut market, s_arg(&args, "names").unwrap_or("")).map_err(|e| e.to_string())
        }),
    )
}

fn price_item(kit: &Kit) -> Tool {
    let s = kit.settings.clone();
    tool(
        "price_item",
        "What people ask for an item like this one: same special modifiers, similar rolls, corrupted and not corrupted apart.",
        schema(json!({"item": text_prop("Item text, best the advanced copy (Ctrl+Alt+C)")}), &["item"]),
        Arc::new(move |args| {
            let mut market = Market::open(&s).map_err(|e| e.to_string())?;
            let item = s_arg(&args, "item").ok_or_else(|| "item is required".to_owned())?;
            price_item::value(&mut market, item).map_err(|e| e.to_string())
        }),
    )
}

fn sales(kit: &Kit) -> Tool {
    let s = kit.settings.clone();
    tool(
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
    )
}

fn combos(kit: &Kit) -> Tool {
    let s = kit.settings.clone();
    tool(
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
    )
}
