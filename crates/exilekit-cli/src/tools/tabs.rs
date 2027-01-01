// SPDX-License-Identifier: AGPL-3.0-only
//! The user's stash tabs.
use super::*;

pub(super) const TOOLS: &[Make] = &[stash_map, stash, triage_items];

fn stash_map(_: &Kit) -> Tool {
    tool(
        "stash_map",
        "Opens the ExileKit desktop window on its stash page.",
        schema(json!({}), &[]),
        Arc::new(|_| {
            let exe = env::current_exe().map_err(|e| e.to_string())?;
            let dir = exe.parent().ok_or("Cannot locate the CLI folder")?;
            let bin = ["ExileKit.exe", "exilekit-app.exe"].iter().map(|name| dir.join(name)).find(|file| file.is_file()).ok_or("Cannot find ExileKit beside the CLI")?;
            std::process::Command::new(bin)
                .arg("stash")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .map_err(|e| format!("Cannot start ExileKit: {e}"))?;
            Ok("Requested the Stash page in ExileKit.".into())
        }),
    )
}

fn stash(kit: &Kit) -> Tool {
    let s = kit.settings.clone();
    tool(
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
    )
}

fn triage_items(kit: &Kit) -> Tool {
    let s = kit.settings.clone();
    tool(
        "triage_items",
        "For collected items: equip, sell (approximate price), keep as base, salvage or disenchant.",
        schema(
            json!({"items": text_prop("Item texts separated by ====="), "file": text_prop("Items file"), "build": kit.build,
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
    )
}
