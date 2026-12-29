# app

The window (`poe2-tools.bat`, `python -m poe2.app`; MCP tool `stash_map`). It needs PyQt6, Pillow and numpy, and scipy for the Expedition page. It needs no
agent and sends nothing to the game. What it shows and starts is in [items](../items/README.md), without a window.

| Module | What it does |
|---|---|
| `window.py` | the menu on the left, the pages, one window however often it is started, errors in data/app.log |
| `card.py` | the card of an item, beside it as in the game |
| `plate.py` | draws an item as the game does: frame, properties, modifiers with tiers |
| `stash.py` | the stash page: a tab with prices, details, the right click menu, collecting, pricing and importing |
| `expedition.py` | the Expedition page: marks on the map and the plan around them |
| `pages.py` | to do, wealth, sales and settings |
| `session.py` | your sales from the trade site, with a login of the app's own (needs PyQt6-WebEngine) |
| `dialogs.py` | the small windows: a price, the modifiers to compare by, a long text |
| `look.py` | colours, style sheet, icons, buttons with their explanation, the progress bar |

A button is made with `look.button`, which asks for a text that says what it does; `tests/test_app.py` refuses one without.
