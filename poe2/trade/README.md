# trade

Read-only: nothing here buys, lists or sends messages.

| Module | MCP tool | What it does |
|---|---|---|
| `market.py` | `prices` | requests, rate limits, poe.ninja prices, trade site modifier ids |
| `listings.py` | | runs searches, makes links, turns a listing into text PoB can read |
| `find_upgrades.py` | `find_upgrades` | searches one slot and equips every listing in PoB |
| `check_set.py` | `check_set` | several items worn together |
| `search_item.py` | `search_item`, `prices` | cheapest listings of a base or unique |
| `price_item.py` | `price_item` | asking prices of similar items |
| `combos.py`, `combos.json` | `combos` | modifier combinations buyers look for; prices in `data/combos.json` |
| `report.py` | | HTML pages with short links in `data/` |
| `trade_login.py` | | sends searches with the login made in PoB |
| `find_bows.py`, `find_rings.py`, `find_flasks.py` | | more specific searches, command line only |
| `trade_search.js` | | to paste in a trade site tab |

All programs share one request budget (`data/rate_state.json`). Do not delete that file and do not run two searches at once.
