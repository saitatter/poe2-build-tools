// SPDX-License-Identifier: AGPL-3.0-only
//! Modifiers, crafting odds and what to do with an item before selling it.
use super::*;

pub(super) const TOOLS: &[Make] = &[craft_odds, mod_values, sell_plan, corrupt_value];

fn craft_odds(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "craft_odds",
        "Is a Normal, Magic or Rare item worth crafting on: which modifiers to keep, the best that can roll, odds and cost to beat the worn item, plans and when to stop.",
        schema(
            json!({"item": text_prop("Item text with its item level"), "slot": text_prop("Slot to compare with"),
                       "goal": {"type": "number"}, "worth": {"type": "number"}, "runes": {"type": "array", "items": {"type": "string"}},
                       "bloodvial": {"type": "number"}, "spare_attributes": {"type": "number"}, "conditions": kit.always, "build": kit.build}),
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
    )
}

fn mod_values(kit: &Kit) -> Tool {
    let s = kit.settings.clone();
    tool(
        "mod_values",
        "What each modifier and pair of modifiers adds to the price of a kind of item, learned from every price and listing seen so far, and how far to trust it.",
        schema(json!({"item_class": text_prop("As on the item: Rings, Amulets, Bows...")}), &[]),
        Arc::new(move |args| {
            let mut market = Market::open(&s).map_err(|e| e.to_string())?;
            worth::report(&mut market, s_arg(&args, "item_class")).map_err(|e| e.to_string())
        }),
    )
}

fn sell_plan(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "sell_plan",
        "Before selling a Rare, Magic or Normal item: sell as it is, or improve it cheaply first?",
        schema(
            json!({"item": text_prop("Item text"), "max_cost": {"type": "number"}, "price": {"type": "number"}, "refresh": {"type": "integer"}, "build": kit.build}),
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
    )
}

fn corrupt_value(kit: &Kit) -> Tool {
    let (pool, s) = (kit.pool.clone(), kit.settings.clone());
    tool(
        "corrupt_value",
        "What a Vaal Orb could add to an item and what it could take away, measured in PoB.",
        schema(
            json!({"item": text_prop("Item text or listing name"), "slot": text_prop("e.g. Weapon 1"), "augment": text_prop("Augment for the extra socket"), "conditions": kit.always, "build": kit.build}),
            &[],
        ),
        Arc::new(move |args| {
            let xml = pob_engine::load_build(&resolve_build(&s, s_arg(&args, "build"))?)?;
            let data = s.home.join("data");
            with_engine(&pool, |eng| {
                corruption::value(eng, &xml, s_arg(&args, "item"), s_arg(&args, "slot"), s_arg(&args, "augment"), s_arg(&args, "conditions").unwrap_or(""), &s, &data)
            })
        }),
    )
}
