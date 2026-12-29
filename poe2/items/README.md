# items

| Module | MCP tool | What it does |
|---|---|---|
| `collect_items.py` | | saves every item you copy with Ctrl+C (`collect-items.bat`); it only reads the clipboard |
| `items.py` | | reads the text of a copied item |
| `expedition.py` | | plans where to place Expedition explosives from a screenshot with the map overlay open, and draws the chain on it; needs numpy, scipy and Pillow |
| `expedition_window.py` | | the same in a window (`expedition.bat`), with places marked by hand |
| `stash_scan.py` | `scan_stash` | reads the open stash tab, normal or quad: finds the items in a screenshot, hovers each once and presses Ctrl+C. Scripted input, which GGG restricts: at your own risk; needs Windows, numpy and Pillow |
| `stash_map.py` | `stash_map` | shows the last scanned tab in a window (`stash-map.bat`): prices on the picture, details and crafting for profit on hover, sales marks and rules; its buttons run the other programs without an agent (only Scan stash sends input to the game) |
| `stash_jobs.py` | | the programs, progress, settings and sales behind the buttons of `stash_map` |
| `stash_dialogs.py` | | the settings and text windows of `stash_map` |
| `triage.py` | `triage_items` | equip, sell, keep as base, salvage or disenchant; points at items one modifier short of a well paid combination (`triage-items.bat`) |
