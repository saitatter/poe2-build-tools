# poe2

The Python package behind the MCP server and the command line programs. Every program is a module: run it from the project folder,
for example `python -m poe2.trade.find_upgrades boots`, and add `--help` for its options.

| Folder | What is in it |
|---|---|
| [core](core/README.md) | settings, the database, saved builds, the Path of Building engine, how results are measured |
| [character](character/README.md) | the character: import, passives, instills, runes, spirit, guide stages |
| [trade](trade/README.md) | the trade site: rate limits, searches, prices, upgrades |
| [crafting](crafting/README.md) | odds and plans for crafting on an item |
| [items](items/README.md) | items copied from the game: collecting, reading, triage |
| [app](app/README.md) | the window: stash, to do list, Expedition planner, sales and settings |
| [server](server/README.md) | the MCP server and the list of its tools |
| [lua](lua/README.md) | scripts that run inside Path of Building |

`core` does not import the other folders, except for the error type that `cli.py` prints. A new tool is a module in the folder it is
about, a Lua script if PoB has to calculate something new, and an entry in `server/tools.py`.
