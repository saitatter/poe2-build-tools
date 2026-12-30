# app

The window (`python -m poe2.app`; MCP tool `stash_map`). It needs the packages in `requirements.txt`, but no
agent and sends nothing to the game. What it shows and starts is in [items](../items/README.md), without a window.

| Module | What it does |
|---|---|
| `window.py` | the menu on the left, the pages, the notice of a new version, one window however often it is started, errors in data/app.log |
| `card.py` | the card of an item, beside it as in the game |
| `plate.py` | draws an item as the game does: frame, properties, modifiers with tiers |
| `stash.py` | the stash page: its buttons, what it reads from the disk, its keys. what is marked and how the parts below work together |
| `stash_strip.py` | the row of tabs |
| `stash_list.py` | the items as a list that can be sorted |
| `stash_work.py` | what it runs: collecting, importing, pricing, planning, and how far that is |
| `overlay.py` | which window is in front and whether a mouse button is down, asked while the price panel is open |
| `price_panel.py` | the panel over the game: tiers, which modifiers to search by, the price of the copied item |
| `stash_menu.py` | the right click menu |
| `stash_shown.py` | the words of the card, the legend, what can be done with an item |
| `tab_view.py` | the picture of a tab, and which item is under the mouse |
| `shortcut.py` | puts a shortcut on the desktop |
| `expedition.py` | the Expedition page: marks on the map and the plan around them |
| `map_marks.py` | the plan drawn over the map in the game, and the thread that sees where that map is |
| `pages.py` | to do, wealth, sales and settings |
| `session.py` | your sales from the trade site, with a login of the app's own (needs PyQt6-WebEngine) |
| `dialogs.py` | the small windows: a price, the modifiers to compare by, a long text |
| `look.py` | colours, style sheet, icons, buttons with their explanation, the progress bar |

A button is made with `look.button`, which asks for a text that says what it does; `tests/test_app.py` refuses one without.
