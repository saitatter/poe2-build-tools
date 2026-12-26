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
4. Optional: to compare with a Maxroll guide, export its `.build` files into `builds/` and set `planner`.

## MCP tools
| Tool | What it does |
|---|---|
| `stats` | life, resistances, attributes, DPS |
| `import_character` | refresh the build from your live character (old file is backed up) |
| `find_upgrades` | search the trade site for one slot and rank listings in PoB, with links |
| `compare_item` | what changes if you equip an item |
| `best_supports` | best support gems for a skill |
| `triage_items` | equip / sell / keep as base / salvage / disenchant |
| `rebuild_guide` | rebuild the guide build from the Maxroll planner |
| `list_builds` | builds saved in PoB |

## Command line
- `python scripts/find_upgrades.py boots gloves` - upgrades for one or more slots
- `python scripts/pob_sync.py` - import your character into PoB without opening it
- `collect-items.bat`, then press Ctrl+C on items in game, then `triage-items.bat` - triage report in `data/`
- `scripts/find_bows.py`, `find_rings.py`, `find_flasks.py` - more specific searches
- `scripts/trade_search.js` - paste in a trade site tab (the league is at the top of the file)

## Limits
- The trade site limits requests; the tools pace themselves, so a full search takes minutes.
- PoB numbers are for comparing items, not exact in-game damage.
- Each listing is measured alone: check the whole set before buying several items.
- Tests: `python scripts/test_market.py` (offline); `test_pob_mcp.py` needs your own build and `data/current_gear.txt`.

## Contributing
See [CONTRIBUTING.md](CONTRIBUTING.md). Changes are listed in [CHANGELOG.md](CHANGELOG.md).

## License
[GNU AGPL v3.0](LICENSE)
