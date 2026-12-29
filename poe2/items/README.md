# items

| Module | MCP tool | What it does |
|---|---|---|
| `collect_items.py` | | saves every item you copy with Ctrl+C (`collect-items.bat`); it only reads the clipboard |
| `items.py` | | reads the text of a copied item |
| `expedition.py` | | plans where to place Expedition explosives from a screenshot with the map overlay open, and draws the chain on it; needs numpy, scipy and Pillow |
| `expedition_window.py` | | the same in a window (`expedition.bat`), with places marked by hand |
| `stash_grid.py` | | finds the grid and one box per item in a picture of a stash tab; needs numpy and Pillow |
| `stash_map.py` | `stash_map` | the collected tab in a window (`stash-map.bat`): prices on the picture, details, crafting and sales marks; needs no agent and sends nothing to the game |
| `stash_tab.py` | | a stash tab as data: its items with prices, what left it, and what is said about an item |
| `stash_paint.py` | | the picture of a tab with the prices on it; needs Pillow |
| `stash_icons.py` | | the game's icons of the orbs, fetched once into data/icons |
| `public_tabs.py` | | your public stash tabs from the trade site, as tabs of the stash window |
| `one.py` | | one item: its price now, a search with chosen modifiers, the page of that search on the trade site |
| `stash_hand.py` | | collects a tab from what the user copies: PrintScreen for the picture, Ctrl+C per item |
| `stash.py` | `stash` | the same tabs as text for an agent: tables, one item, marks; starts, follows and stops background jobs |
| `stash_run.py` | | prices several tabs or imports the public ones in the background; also "Price all tabs" of the window |
| `stash_jobs.py` | | the programs, progress, settings and sales, and the board that says what runs now, behind the buttons of `stash_map` |
| `stash_dialogs.py` | | the settings and text windows of `stash_map` |
| `triage.py` | `triage_items` | equip, sell, keep as base, salvage or disenchant; points at items one modifier short of a well paid combination (`triage-items.bat`) |
