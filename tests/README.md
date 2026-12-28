# tests

| File | Needs |
|---|---|
| `test_market.py` | nothing; rate limits and pacing |
| `test_expedition.py` | numpy, scipy and Pillow; the Expedition planner and its window |
| `test_upgrades.py` | nothing; searches, set check, reports |
| `test_tools.py` | nothing; comparisons, crafting, builds |
| `test_engine.py` | Path of Building; the calculations on a small build made in the test, whatever you wear |
| `test_pob_mcp.py` | Path of Building, your `config.json`, your build and `data/current_gear.txt` |

`lua/same_numbers.lua` compares the quick calculation with PoB's full one; the `quick` part runs it.

Run a file directly: `python tests/test_tools.py`. `test_pob_mcp.py` has parts (`quick`, `gear`, `swaps`, `instills`, `supports`, `craft`, `everything`) that can
run at the same time.
