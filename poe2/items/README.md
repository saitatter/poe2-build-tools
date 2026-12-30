# items

| Module | MCP tool | What it does |
|---|---|---|
| `collect_items.py` | | saves every item you copy with Ctrl+C (`collect-items.bat`); it only reads the clipboard |
| `items.py` | | reads the text of a copied item |
| `expedition.py` | | plans where to place Expedition explosives from a screenshot with the map overlay open, and draws the chain on it; needs numpy, scipy and Pillow |
| `sold.py` | | records the sales that the trade site lists in your history |
| `estimates.py` | | which items look valuable, by the price models of [StashSage](https://github.com/rheinze08/StashSage); only for the order of pricing. `estimates_worker.py` runs them in a Python of their own |
| `expedition_follow.py` | | finds how far the map of an Expedition has moved since the plan was made |
| `expedition_marks.py` | | places marked by hand on the map, and the picture of marks and plan; the Expedition page of the [app](../app/README.md) shows it |
| `expedition_walls.py` | | reads the outlines of the walls on the map of an Expedition and tells open ground from walls |
| `stash_grid.py` | | finds the grid and one box per item in a picture of a stash tab; needs numpy and Pillow |
| `stash_tab.py` | | a stash tab as data: its items with prices, what left it, and what is said about an item |
| `stash_paint.py` | | the picture of a tab with the prices on it; needs Pillow |
| `stash_icons.py` | | the game's icons of the orbs, fetched once into data/icons |
| `affixes.py` | | name, tier and range of the modifiers of an item, from the site, the game or the value |
| `public_tabs.py` | | your public stash tabs from the trade site, as tabs of the app |
| `one.py` | | one item: its price now, a search with chosen modifiers, the page of that search on the trade site |
| `stash_hand.py` | | collects a tab from what the user copies: PrintScreen for the picture, Ctrl+C per item |
| `stash.py` | `stash` | the same tabs as text for an agent: tables, one item, marks; starts, follows and stops background jobs |
| `stash_run.py` | | prices several tabs or imports the public ones in the background; also "Price all tabs" of the app |
| `stash_jobs.py` | | the programs, progress, settings and sales, and the board that says what runs now, behind the buttons of the app |
| `triage.py` | `triage_items` | equip, sell, keep as base, salvage or disenchant; points at items one modifier short of a well paid combination (`triage-items.bat`) |
