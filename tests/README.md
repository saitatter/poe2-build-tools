# tests

| File | Needs |
|---|---|
| `test_market.py` | nothing; rate limits and pacing |
| `test_convert.py` | nothing; the guide converter and searches with a login, on made-up data |
| `test_store.py` | nothing; the database, files of older versions, broken settings |
| `test_program.py` | nothing; folders, starting programs, the first start, without Path of Building |
| `test_expedition.py` | numpy, scipy and Pillow; the Expedition planner. `test_expedition.py follow A.png B.png` times the search for the map of A on B |
| `test_stash.py` | nothing; the stash tabs as data |
| `test_stash_scan.py` | numpy and Pillow; items in a picture of a tab, prices, imports |
| `test_app.py` | PyQt6, numpy, scipy and Pillow; the window, which stays off the screen |
| `test_upgrades.py` | nothing; searches, set check, reports |
| `test_worth.py` | nothing; what is learned about the worth of modifiers |
| `test_tools.py` | nothing; comparisons, crafting, builds |
| `test_engine.py` | Path of Building; the calculations on a small build made in the test, whatever you wear |
| `test_pob_mcp.py` | Path of Building, your `config.json`, your build and `data/current_gear.txt` |

`lua/same_numbers.lua` compares the quick calculation with PoB's full one; the `quick` part runs it.

`python tests/run.py` runs all that need no Path of Building at the same time, `python tests/run.py tools app` some of them.
`tools/smoke_package.py` starts the packaged programs.

Run a file directly: `python tests/test_tools.py`. `test_pob_mcp.py` has parts (`quick`, `gear`, `swaps`, `instills`, `supports`, `craft`, `everything`) that can
run at the same time.
