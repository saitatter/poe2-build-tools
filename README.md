# poe2-build-tools

Build planning and trade help for Path of Exile 2: an MCP server over your installed Path of Building, upgrade
search on the official trade site ranked by PoB, item triage, and a Claude Code skill that ties them together.

Not affiliated with or endorsed by Grinding Gear Games. The tools only read: they never buy, sell, message or play.

## Requirements
- Windows, Python 3.8+
- [Path of Building Community (PoE2)](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2), installed
  (`POB_DIR` points to another copy)

## Setup
1. Copy `config.example.json` to `config.json` and set your league, character, build, skills and budgets (exalted).
2. In PoB, log in (Import/Export -> "Authorize with Path of Exile") and save a build with the name you put in `config.json`.
3. Start your MCP client (for example `claude`) in this folder and approve the `pob` server.
4. Optional: set `"trade_login": true` in `config.json` to search the trade site with the login made in PoB (see below).
5. Optional: to compare with a Maxroll guide, export its `.build` files into `builds/` and set `planner`.

## MCP tools
| Tool | What it does |
|---|---|
| `stats` | life, resistances, attributes, DPS |
| `import_character` | refresh the build from your live character (old file is backed up) |
| `find_upgrades` | search the trade site for one slot and rank listings in PoB, with links |
| `compare_item` | what changes if you equip an item |
| `check_set` | equip several items together: total change and what breaks |
| `passive_value` | weakest allocated passives and best guide passives, per point |
| `campaign_rewards` | permanent campaign rewards the build does not have |
| `search_item` | cheapest listings of a named base or unique, e.g. trial keys |
| `prices` | currency, essence and omen prices from poe.ninja |
| `best_supports` | best support gems for a skill |
| `passive_swaps` | notables near your tree, a plan for the next points, and swaps of points already spent |
| `instill_value` | notables to instill on the amulet: gain, price, and how often their condition must hold |
| `augment_value` | runes and soul cores for a slot, with price |
| `craft_odds` | is a Rare worth crafting on: what to keep, odds, cost and when to stop (rough, community weights) |
| `spirit_options` | heralds and buffs the free spirit allows |
| `simulate_set` | a later stage of the guide with your gear or found items: gain, price and what is missing |
| `wear_items` | a working copy of the build with bought or planned items and runes put on; other tools take it as `build=working` |
| `fix_requirements` | attributes an item lacks and the cheapest ways to get them |
| `price_item` | what people ask for an item like yours; corrupted and not corrupted apart |
| `sell_plan` | sell an item as it is, or improve it cheaply first: net profit, risk and when to stop |
| `combos` | modifier combinations buyers look for, per item class, with current asking prices |
| `gem_quality` | what 20% quality is worth per skill gem, and what PoB does not count |
| `corrupt_value` | what a Vaal Orb could add to an item or take away (community odds) |
| `what_next` | everything to improve now in one list, with the best steps measured together |
| `triage_items` | equip / sell / keep as base / salvage / disenchant |
| `rebuild_guide` | rebuild the guide build from the Maxroll planner |
| `list_builds` | builds saved in PoB |

## What to ask
| Question | Tools used |
|---|---|
| "Find me better gear, I have 100 exalted" | `import_character`, `find_upgrades` per slot, `check_set` |
| "What should I improve next?" | `import_character`, `what_next` |
| "Can I buy both of these?" | `check_set` |
| "Find a helmet with evasion and energy shield" | `find_upgrades` with `min_es`, `min_ev` |
| "Which passives should I take next?" | `passive_value` |
| "Are any of my passives a waste?" | `passive_swaps` |
| "What should I instill, and which rune goes here?" | `instill_value`, `augment_value` |
| "Is it time to switch to the mana version?" | `simulate_set` |
| "Did I miss anything in the campaign?" | `campaign_rewards` |
| "How much is a Djinn Barya?" | `search_item` |
| "Should I craft on this item?" | `craft_odds`, then `find_upgrades` to compare with buying |
| "What is this worth, and should I improve it before selling?" | `sell_plan` |
| "What should I pick up or craft for sale?" | `combos` |
| "What does this currency cost?" | `prices` |

## Command line
Run these in the project folder. [poe2/README.md](poe2/README.md) says where everything is.
- `python -m poe2.trade.find_upgrades boots gloves` - upgrades for one or more slots; `--base`, `--require`, `--min-es` and
  `--min-ev` narrow the search. Waits for rate limits. Results with short links: `data/upgrades_report.html`
- `python -m poe2.crafting.sell_plan ITEM.txt` - sell now or improve first; `--max-cost` limits the spending
- `python -m poe2.trade.combos Rings --refresh 20` - prices of the combinations of a class; `--learn` looks for new ones
- `python -m poe2.trade.check_set "Item Name" "Other Name @ Ring 2"` - several found listings worn together
- `python -m poe2.character.passives --loadout "Hybrid Endgame"` (or `--campaign`) - passives and campaign rewards
- `python -m poe2.character.passives --swaps --points 5` - swaps and a plan for the whole tree
- `python -m poe2.character.instills --conditions conditionEnemyShocked --sometimes conditionEnemyElectrocuted`
- `python -m poe2.character.augments helmet`, `python -m poe2.character.spirit --spirit 30`
- `python -m poe2.crafting.crafting item.txt --goal 5` - odds of improving a Rare; `item.txt` holds its Ctrl+Alt+C text; `--worth 300` is what success is worth to you
- `python -m poe2.character.simulate --loadout "Mana Aspirational" "Item Name"` - another guide stage with your gear
- `python -m poe2.trade.search_item "Inscribed Ultimatum" --min-ilvl 75` (or `--prices "regal orb"`)
- `python -m poe2.character.pob_sync` - import your character into PoB without opening it
- `collect-items.bat`, then press Ctrl+C on items in game, then `triage-items.bat` - triage report in `data/`
- `poe2/trade/find_bows.py`, `find_rings.py`, `find_flasks.py` (same folder) - more specific searches
- `poe2/trade/trade_search.js` - paste in a trade site tab (the league is at the top of the file)

## Searching with your login
Without a login the trade site refuses searches by total value, so `find_upgrades` makes several searches by single
modifiers. With `trade_login` (or `--login`) it makes one per price limit, the way PoB does, and the site allows more
requests. PoB's own code sends them with the token in PoB's settings; the token is not printed or stored elsewhere.
The searches are then made as your account, so a rate limit or restriction may apply to the account, not only your IP.
If the login does not work, the search goes on without it.

## Limits
- The trade site limits requests; the tools pace themselves, so a full search takes minutes.
- PoB numbers are for comparing items, not exact in-game damage.
- `find_upgrades` measures each listing alone: use `check_set` before buying several items.
- Tests are in `tests/`: `test_market.py`, `test_upgrades.py` and `test_tools.py` run offline; `test_pob_mcp.py` needs your own build and `data/current_gear.txt`.

## Contributing
See [CONTRIBUTING.md](CONTRIBUTING.md). Changes are listed in [CHANGELOG.md](CHANGELOG.md).

## License
[GNU AGPL v3.0](LICENSE)
