# items

| Module | MCP tool | What it does |
|---|---|---|
| `collect_items.py` | | saves every item you copy with Ctrl+C (`collect-items.bat`); it only reads the clipboard |
| `items.py` | | reads the text of a copied item |
| `expedition.py` | | plans where to place Expedition explosives from a screenshot with the map overlay open, and draws the chain on it; needs numpy, scipy and Pillow |
| `expedition_window.py` | | the same in a window (`expedition.bat`), with places marked by hand |
| `triage.py` | `triage_items` | equip, sell, keep as base, salvage or disenchant; points at items one modifier short of a well paid combination (`triage-items.bat`) |
