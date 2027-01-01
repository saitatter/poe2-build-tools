// SPDX-License-Identifier: AGPL-3.0-only
//! The stash tabs as text for an agent and for the To Do list, without a window.
use crate::{
    stash_jobs, stash_run,
    stash_tab::{self, StashItem, listed_price, money, unsure},
    store,
    trade::{Clock, sales},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

pub const FAR: (f64, f64) = (1.5, 0.7);
pub const LEFT: [&str; 3] = ["salvaged", "disenchanted", "removed"];
pub const STATES: [&str; 8] = ["listed", "sold", "withdrawn", "undo", "salvaged", "disenchanted", "removed", "back"];
pub const SHOW_NAMES: [&str; 16] = [
    "all",
    "waiting",
    "unlisted",
    "listed",
    "overpriced",
    "underpriced",
    "uncertain",
    "marked",
    "equip",
    "craft",
    "sell",
    "check",
    "base",
    "salvage",
    "disenchant",
    "keep",
];

pub fn to_do_label(kind: &str) -> &'static str {
    match kind {
        "sold?" => "Probably sold",
        "list" => "Worth listing",
        "lower" => "Listed for too much",
        "raise" => "Listed for too little",
        "withdrawn" => "Taken back, not sold",
        _ => "",
    }
}

pub fn matches_show(show: &str, i: &StashItem) -> bool {
    match show {
        "all" => true,
        "waiting" => !i.state.is_empty() && i.state != "done",
        "unlisted" => matches!(i.verdict.as_deref(), Some("SELL" | "CRAFT")) && listed_price(i).is_none() && i.mark.is_none(),
        "listed" => listed_price(i).is_some(),
        "overpriced" => i.worth.is_some_and(|w| w > 0.0 && listed_price(i).is_some_and(|l| l > FAR.0 * w)),
        "underpriced" => i.worth.is_some_and(|w| w > 0.0 && listed_price(i).is_some_and(|l| l < FAR.1 * w)),
        "uncertain" => unsure(i),
        "marked" => i.mark.is_some(),
        other => i.verdict.as_deref().is_some_and(|v| v.eq_ignore_ascii_case(other)),
    }
}

pub struct Context {
    pub data: PathBuf,
    pub base: PathBuf,
    pub first_details: PathBuf,
    pub league: String,
    pub pob: PathBuf,
    pub clock: Arc<dyn Clock>,
}

#[derive(Debug, Clone)]
pub struct Tab {
    pub name: String,
    pub path: PathBuf,
    pub items: Vec<StashItem>,
    pub rates: BTreeMap<String, f64>,
    pub notes: Vec<String>,
}

pub fn read(ctx: &Context, name: Option<&str>) -> Result<Vec<Tab>, String> {
    let found = stash_jobs::tabs(&ctx.base);
    if let Some(wanted) = name
        && !found.iter().any(|(n, _)| n == wanted)
    {
        let all: Vec<&str> = found.iter().map(|(n, _)| n.as_str()).collect();
        return Err(format!("no tab \"{wanted}\"; there are: {}", all.join(", ")));
    }
    let mut tabs = vec![];
    for (n, (path, prices)) in found {
        let (items, rates, notes) = stash_tab::load(&path, prices.as_deref().unwrap_or(&ctx.first_details)).map_err(|e| e.to_string())?;
        tabs.push(Tab { name: n, path, items, rates, notes });
    }
    let fallback_rates = tabs.iter().find(|t| t.rates.contains_key("divine")).map(|t| t.rates.clone()).unwrap_or_default();
    if let Some(wanted) = name {
        tabs.retain(|t| t.name == wanted);
    }
    for tab in &mut tabs {
        if tab.rates.is_empty() {
            tab.rates = fallback_rates.clone();
        }
        stash_jobs::learn(&ctx.data, &ctx.league, &ctx.pob, ctx.clock.clone(), &mut tab.items);
    }
    Ok(tabs)
}

pub fn ref_of(tab_name: &str, item: &StashItem) -> String {
    format!("{tab_name}@{},{}", item.cell.0, item.cell.1)
}

pub fn one(ctx: &Context, wanted: &str, tab_name: Option<&str>) -> Result<(Tab, StashItem), String> {
    let wanted = wanted.trim();
    if wanted.is_empty() {
        return Err("name the item: its ref from action=items, or words of its name".into());
    }
    let tabs = read(ctx, tab_name)?;
    let mut found: Vec<(Tab, StashItem)> = tabs.iter().flat_map(|t| t.items.iter().filter(|i| ref_of(&t.name, i) == wanted).map(|i| (t.clone(), i.clone()))).collect();
    if found.is_empty() {
        let low = wanted.to_lowercase();
        found = tabs.iter().flat_map(|t| t.items.iter().filter(|i| i.title.to_lowercase().contains(&low)).map(|i| (t.clone(), i.clone()))).collect();
    }
    if found.is_empty() {
        found = tabs.iter().flat_map(|t| t.items.iter().filter(|i| stash_tab::matches(i, wanted)).map(|i| (t.clone(), i.clone()))).collect();
    }
    if found.len() != 1 {
        let list: Vec<String> = found.iter().take(10).map(|(t, i)| format!("{} {}", ref_of(&t.name, i), i.title)).collect();
        let count = if found.is_empty() { "no".into() } else { found.len().to_string() };
        let tail = if list.is_empty() { String::new() } else { format!(": {}", list.join("; ")) };
        return Err(format!("{count} items match \"{wanted}\"{tail}"));
    }
    Ok(found.remove(0))
}

pub fn summary(ctx: &Context) -> Result<String, String> {
    let now = ctx.clock.now();
    let mut lines = vec!["tab | items | not priced | to sell, asking together | listed | oldest price".to_owned()];
    for tab in read(ctx, None)? {
        let oldest = tab.items.iter().filter_map(|i| i.price.as_ref()?.at).fold(None, |min: Option<f64>, at| Some(min.map_or(at, |m| m.min(at))));
        let listed = tab.items.iter().filter(|i| matches_show("listed", i)).count();
        let age_str = oldest.map_or_else(|| "-".into(), |at| stash_tab::age((now - at).max(0.0)));
        lines.push(format!(
            "{} | {} | {} | {} | {listed} | {age_str}",
            tab.name,
            tab.items.len(),
            stash_run::waiting(&tab.items),
            money(Some(stash_tab::selling(&tab.items)), &tab.rates, false)
        ));
    }
    lines.push("Prices are what sellers ask, not sales.".into());
    lines.push(status(ctx));
    Ok(lines.join("\n"))
}

pub fn table(ctx: &Context, tab_name: Option<&str>, show: &str, find: &str, min_worth: f64, limit: usize) -> Result<String, String> {
    if !SHOW_NAMES.contains(&show) {
        return Err(format!("show is one of {}", SHOW_NAMES.join(", ")));
    }
    let tabs = read(ctx, tab_name)?;
    let total_items: usize = tabs.iter().map(|t| t.items.len()).sum();
    let mut rows: Vec<(&Tab, &StashItem)> = tabs
        .iter()
        .flat_map(|t| {
            t.items
                .iter()
                .filter(move |i| matches_show(show, i) && stash_tab::matches(i, find) && (min_worth == 0.0 || i.worth.unwrap_or(0.0) >= min_worth))
                .map(move |i| (t, i))
        })
        .collect();
    rows.sort_by(|a, b| b.1.worth.unwrap_or(0.0).total_cmp(&a.1.worth.unwrap_or(0.0)));
    let shown_tail = if rows.len() > limit { format!(", the dearest {limit} shown") } else { String::new() };
    let mut lines =
        vec![format!("{} of {total_items} items{shown_tail}", rows.len()), "ref | do | item | class | asks about (? = uncertain) | listed for | craft first".into()];
    for (tab, item) in rows.into_iter().take(limit) {
        let asks = match item.worth {
            Some(w) => format!("{}{}", money(Some(w), &tab.rates, false), if unsure(item) { "?" } else { "" }),
            None => "-".into(),
        };
        let listed_str = if let Some(mark) = &item.mark
            && mark.state != "listed"
        {
            mark.state.clone()
        } else if let Some(l) = listed_price(item) {
            money(Some(l), &tab.rates, false)
        } else {
            "-".into()
        };
        let craft_str = item.craft.as_ref().and_then(|c| c["net"].as_f64()).map_or_else(|| "-".into(), |net| format!("+{}", money(Some(net), &tab.rates, false)));
        lines.push(format!(
            "{} | {} | {} | {} | {asks} | {listed_str} | {craft_str}",
            ref_of(&tab.name, item),
            item.verdict.as_deref().unwrap_or("not priced"),
            item.title,
            item.class
        ));
    }
    Ok(lines.join("\n"))
}

pub fn describe(ctx: &Context, tab: &Tab, item: &StashItem) -> String {
    let mut lines = vec![format!("{}: {}", ref_of(&tab.name, item), item.title)];
    let mut no_text = item.clone();
    no_text.text.clear();
    for (style, text) in stash_tab::details(&no_text, &tab.rates, ctx.clock.now()).into_iter().skip(1) {
        if style == "head" {
            lines.push(format!("\n{text}"));
        } else {
            lines.push(text);
        }
    }
    if let Some(value) = item.learned.price.or(item.worth) {
        lines.push(format!("\nPrice note for the game: {}", stash_jobs::price_note(value, &tab.rates)));
    }
    lines.push("\nTEXT".into());
    lines.push(item.text.clone());
    lines.join("\n")
}

pub fn describe_ref(ctx: &Context, wanted: &str, tab_name: Option<&str>) -> Result<String, String> {
    let (tab, item) = one(ctx, wanted, tab_name)?;
    Ok(describe(ctx, &tab, &item))
}

fn left_entries(base: &Path) -> Vec<Value> {
    store::load(stash_tab::left_file(base)).ok().and_then(|v| v["items"].as_array().cloned()).unwrap_or_default()
}

pub fn unsettled(base: &Path) -> Vec<Value> {
    left_entries(base).into_iter().filter(|e| e.get("withdrawn").and_then(Value::as_f64).is_none()).collect()
}

pub fn withdrawn(base: &Path) -> Vec<Value> {
    left_entries(base).into_iter().filter(|e| e.get("withdrawn").and_then(Value::as_f64).is_some()).collect()
}

pub fn settle(ctx: &Context, entry: &Value, is_sold: bool, price: Option<&str>, rates: Option<BTreeMap<String, f64>>) -> Result<(), String> {
    if is_sold {
        let mut rates =
            rates.unwrap_or_else(|| read(ctx, None).ok().and_then(|tabs| tabs.into_iter().find(|t| t.rates.contains_key("divine")).map(|t| t.rates)).unwrap_or_default());
        let text = entry["text"].as_str().unwrap_or("");
        let fallback_price = entry["asked"].as_f64().map(|a| format!("{a:.2} exalted"));
        let price_str = price.or(fallback_price.as_deref());
        if entry.get("withdrawn").and_then(Value::as_f64).is_some()
            && price_str.is_some()
            && let Ok(ledger) = sales::Ledger::new(&ctx.data, &ctx.league, &ctx.pob, ctx.clock.clone())
            && ledger.find(text).is_some_and(|r| r.auto)
        {
            let _ = stash_jobs::mark(&ctx.data, &ctx.league, &ctx.pob, ctx.clock.clone(), &mut rates, text, None, "undo", None);
        }
        stash_jobs::mark(&ctx.data, &ctx.league, &ctx.pob, ctx.clock.clone(), &mut rates, text, None, "sold", price_str).map_err(|e| e.to_string())?;
    }
    let kept: Vec<Value> = left_entries(&ctx.base).into_iter().filter(|e| e != entry).collect();
    store::save(stash_tab::left_file(&ctx.base), &json!({"items": kept})).map_err(|e| e.to_string())
}

#[derive(Debug, Clone)]
pub struct ToDoRow {
    pub kind: String,
    pub tab: String,
    pub title: String,
    pub item: Option<StashItem>,
    pub left: Option<Value>,
    pub price: Option<f64>,
    pub now_price: Option<f64>,
    pub rates: BTreeMap<String, f64>,
    pub unsure: bool,
}

pub fn to_do(ctx: &Context) -> Result<Vec<ToDoRow>, String> {
    let tabs = read(ctx, None)?;
    let rates = tabs.iter().find(|t| t.rates.contains_key("divine")).map(|t| t.rates.clone()).unwrap_or_default();
    let make_left = |kind: &str, entries: Vec<Value>| -> Vec<ToDoRow> {
        entries
            .into_iter()
            .map(|e| ToDoRow {
                kind: kind.into(),
                tab: e["tab"].as_str().unwrap_or("").into(),
                title: e["title"].as_str().unwrap_or("").into(),
                item: None,
                price: e["asked"].as_f64(),
                now_price: e["asked"].as_f64(),
                left: Some(e),
                rates: rates.clone(),
                unsure: false,
            })
            .collect()
    };
    let mut rows = make_left("sold?", unsettled(&ctx.base));
    rows.extend(make_left("withdrawn", withdrawn(&ctx.base)));
    let mut found = vec![];
    for tab in tabs {
        for item in tab.items {
            let kind = [("list", "unlisted"), ("lower", "overpriced"), ("raise", "underpriced")].into_iter().find_map(|(d, show)| matches_show(show, &item).then_some(d));
            if let Some(kind) = kind {
                let price = item.learned.price.or(item.worth);
                let now_price = listed_price(&item);
                let u = unsure(&item);
                found.push(ToDoRow {
                    kind: kind.into(),
                    tab: tab.name.clone(),
                    title: item.title.clone(),
                    item: Some(item),
                    left: None,
                    price,
                    now_price,
                    rates: tab.rates.clone(),
                    unsure: u,
                });
            }
        }
    }
    found.sort_by(|a, b| {
        let key = |r: &ToDoRow| r.price.unwrap_or(0.0).max(if r.kind == "lower" { 0.0 } else { r.now_price.unwrap_or(0.0) });
        key(b).total_cmp(&key(a))
    });
    rows.extend(found);
    Ok(rows)
}

pub fn to_do_words(row: &ToDoRow) -> String {
    let price = format!("{}{}", money(row.price, &row.rates, false), if row.unsure { "?" } else { "" });
    if row.left.is_some() {
        return if row.price.is_some() { format!("was listed for {price}") } else { "its price is not known".into() };
    }
    let tail = row.now_price.map_or(String::new(), |n| format!(", now {}", money(Some(n), &row.rates, false)));
    format!("ask about {price}{tail}")
}

pub fn to_do_text(ctx: &Context, limit: usize) -> Result<String, String> {
    let rows = to_do(ctx)?;
    if rows.is_empty() {
        return Ok("Nothing to do: everything worth selling is listed near its estimate, or not priced yet.".into());
    }
    let mut lines: Vec<String> = rows
        .iter()
        .take(limit)
        .map(|row| {
            let where_str = row.item.as_ref().map_or_else(|| row.tab.clone(), |item| ref_of(&row.tab, item));
            format!("{} | {where_str} | {} | {}", to_do_label(&row.kind), row.title, to_do_words(row))
        })
        .collect();
    if rows.len() > limit {
        lines.push(format!("{} more", rows.len() - limit));
    }
    Ok(lines.join("\n"))
}

pub fn mark(ctx: &Context, wanted: Option<&str>, state: &str, price: Option<&str>, tab_name: Option<&str>, off: bool) -> Result<String, String> {
    if !STATES.contains(&state) {
        return Err(format!("state is one of {}", STATES.join(", ")));
    }
    if state == "back" {
        let all = stash_jobs::tabs(&ctx.base);
        let first_name = all.first().map(|(n, _)| n.as_str());
        let chosen = read(ctx, tab_name.or(first_name))?;
        let path = &chosen[0].path;
        return Ok(if stash_tab::bring_back(path).map_err(|e| e.to_string())? {
            "the last item taken off is back".into()
        } else {
            "nothing was taken off this tab".into()
        });
    }
    let wanted_str = wanted.unwrap_or("").trim();
    if ["sold", "removed"].contains(&state) && !wanted_str.is_empty() && !wanted_str.contains('@') {
        let pool = if state == "sold" { left_entries(&ctx.base) } else { unsettled(&ctx.base) };
        let low = wanted_str.to_lowercase();
        let gone: Vec<Value> = pool
            .into_iter()
            .filter(|e| e["title"].as_str().is_some_and(|t| t.to_lowercase().contains(&low)) && tab_name.is_none_or(|n| e["tab"].as_str() == Some(n)))
            .collect();
        if gone.len() == 1 {
            settle(ctx, &gone[0], state == "sold", price, None)?;
            let title = gone[0]["title"].as_str().unwrap_or("");
            return Ok(format!("{title}: {}", if state == "sold" { "sold" } else { "not sold, off the list of what to settle" }));
        }
    }
    let (mut tab, item) = one(ctx, wanted_str, tab_name)?;
    if off && !LEFT.contains(&state) && state != "sold" {
        return Err("off=true is for an item that was sold".into());
    }
    let value = if !LEFT.contains(&state) {
        let row =
            stash_jobs::mark(&ctx.data, &ctx.league, &ctx.pob, ctx.clock.clone(), &mut tab.rates, &item.text, item.worth, state, price).map_err(|e| e.to_string())?;
        row.and_then(|r| {
            if state == "sold" {
                r.got
            } else if state == "listed" {
                r.asked
            } else {
                None
            }
        })
    } else {
        None
    };
    if (off || LEFT.contains(&state)) && !stash_tab::take_out(&tab.path, (item.cell.0, item.cell.1), state).map_err(|e| e.to_string())? {
        return Err(format!("{} is not in the tab any more", item.title));
    }
    let action_word = if state == "undo" { "mark removed" } else { state };
    let val_tail = value.map_or(String::new(), |v| format!(" for {}", money(Some(v), &tab.rates, false)));
    let off_tail = if off || LEFT.contains(&state) { ", off the tab" } else { "" };
    Ok(format!("{}: {action_word}{val_tail}{off_tail}", item.title))
}

pub fn status(ctx: &Context) -> String {
    let board_path = stash_run::board_file(&ctx.data);
    let state = stash_jobs::last_board(&board_path);
    if !state.is_object() || state.as_object().is_some_and(|m| m.is_empty()) {
        return "Nothing runs in the background.".into();
    }
    let now = ctx.clock.now();
    if stash_jobs::running(&board_path, now).is_some() {
        return format!("RUNNING, started by {}: {}", state["by"].as_str().unwrap_or(""), stash_jobs::board_words(&state));
    }
    let kind = state["kind"].as_str().unwrap_or("");
    if state["running"].as_bool() == Some(true) {
        return format!("The last job ({kind}) ended without a message: it was closed or it crashed. What was priced is kept.");
    }
    let age_str = stash_tab::age((now - state["beat"].as_f64().unwrap_or(now)).max(0.0));
    let ended = if state["failed"].as_bool() == Some(true) { "FAILED" } else { "ended" };
    format!("Nothing runs now. The last job ({kind}, {age_str}) {ended}: {}", state["says"].as_str().unwrap_or(""))
}
