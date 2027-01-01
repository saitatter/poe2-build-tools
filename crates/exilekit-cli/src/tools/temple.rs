// SPDX-License-Identifier: AGPL-3.0-only
//! The planner of Atziri's Temple.
use super::*;
use exilekit::{
    store,
    temple::{
        Board,
        medal::Medallion,
        plan::{Goal, Wishes, report},
        sight, tile_from_json,
    },
};

pub(super) const TOOLS: &[Make] = &[temple];

fn temple(kit: &Kit) -> Tool {
    let s = kit.settings.clone();
    tool(
        "temple",
        "Where to place the cards of Atziri's (Vaal) Temple, what to do with the medallions, what the layout gives before and after, and a layout to grow into. Takes the temple from a screenshot of the Temple Console, from board, or as it was last in the app.",
        schema(
            json!({"picture": text_prop("Path of a screenshot with the Temple Console open"),
                   "board": {"type": "object", "description": "Cells to rooms, e.g. {\"E8\": \"path 5\", \"D8\": {\"room\": \"smithy\", \"tier\": 2}}. Columns A-I, rows 1-9, E9 at the Foyer, E1 at Atziri. The number of a path is the sum of its open sides: 1 up right, 2 down right, 4 down left, 8 up left"},
                   "hand": {"type": "array", "items": {"type": "string"}, "description": "Cards: garrison, commander, armoury, smithy, generator, spymaster, synthflesh, surgeon, alchemy, thaumaturge, golem, corruption, sacrificial, vault, path N"},
                   "medallions": {"type": "array", "items": {"type": "string"}, "description": "tier, keep, add <room>, cards, reward, more, modifier. Read from picture when left out"},
                   "goal": {"type": "string", "enum": Goal::ALL.map(|(_, id, _)| id)},
                   "walk": {"type": "number", "minimum": 0, "maximum": 3, "description": "How much a longer walk counts against a layout, default 1"},
                   "tier4": {"type": "boolean", "description": "true with the atlas passive Transcendent Progress"}}),
            &[],
        ),
        Arc::new(move |args| {
            let data = s.home.join("data");
            let saved = store::load(data.join("temple")).unwrap_or_default();
            let mut notes = String::new();
            let mut known = None;
            let mut closed = vec![];
            let mut medals: Vec<Medallion> = vec![];
            let (board, mut hand) = if let Some(file) = s_arg(&args, "picture") {
                let picture = exilekit::expedition::vision::open_rgb(Path::new(file))?;
                let seen = sight::read(&picture, &sight::icons(&data.join("icons/temple"), &sight::download))?;
                if !seen.unsure.is_empty() {
                    let cells: Vec<String> = seen.unsure.iter().map(|c| exilekit::temple::cell_name(*c)).collect();
                    notes.push_str(&format!("NOT READ: {}. No card is planned there; ask the user what is there.\n", cells.join(", ")));
                    closed = seen.unsure;
                }
                let unread = seen.hand.iter().filter(|c| c.is_none()).count();
                if unread > 0 || seen.hand.is_empty() {
                    notes.push_str(&format!("CARDS NOT READ: {}. Ask the user for them.\n", if seen.hand.is_empty() { "all".into() } else { unread.to_string() }));
                }
                medals = seen.medals.iter().map(|m| m.0).collect();
                (seen.board, seen.hand.into_iter().flatten().collect())
            } else if args.get("board").is_some_and(Value::is_object) {
                (Board::from_json(&args["board"])?, vec![])
            } else {
                known = Board::from_json(&saved["target"]).ok();
                medals = saved["medals"].as_array().into_iter().flatten().filter_map(|m| Medallion::from_json(m).ok()).collect();
                (
                    Board::from_json(&saved["board"]).unwrap_or_default(),
                    saved["hand"].as_array().into_iter().flatten().filter_map(|c| tile_from_json(c).ok()).collect::<Vec<_>>(),
                )
            };
            if let Some(cards) = args.get("hand").and_then(Value::as_array) {
                hand = cards.iter().map(tile_from_json).collect::<Result<_, _>>()?;
            }
            if let Some(named) = args.get("medallions").and_then(Value::as_array) {
                medals = named.iter().map(Medallion::from_json).collect::<Result<_, _>>()?;
            }
            let goal = s_arg(&args, "goal").or(saved["goal"].as_str()).unwrap_or("loot");
            let wishes = Wishes {
                goal: Goal::by_id(goal).ok_or_else(|| format!("unknown goal {goal}"))?,
                walk: f_arg(&args, "walk").or(saved["walk"].as_f64()).unwrap_or(1.0).clamp(0.0, 3.0) as f32,
                most_tier: if args.get("tier4").and_then(Value::as_bool).unwrap_or(saved["tier4"] == true) { 4 } else { 3 },
            };
            Ok(format!("{notes}{}", report(&board, &hand, &medals, wishes, known.as_ref(), &closed)))
        }),
    )
}
