# trade

Read-only: nothing here buys, lists or sends messages.

| Module | MCP tool | What it does |
|---|---|---|
| `market.py` | `prices` | requests, rate limits, poe.ninja prices, trade site modifier ids |
| `listings.py` | | runs searches, makes links, turns a listing into text PoB can read |
| `find_upgrades.py` | `find_upgrades` | searches one kind of item or base and equips every listing in PoB; tries rings in pairs |
| `finish.py` | | listings and the worn item in their final form for `find_upgrades`: quality, catalysts, runes, instilled notable, runeforging |
| `kinds.py` | | every kind of item with its slots and categories, and which kind a base is |
| `searches.py` | | the queries sent for a kind of item |
| `uniques.py` | | uniques for `find_upgrades`: measured in PoB first, in every variant, then the best are searched |
| `flasks.py` | | flasks and charms for `find_upgrades`: listed, not ranked |
| `best_set.py` | `best_set` | the best set for a budget out of the saved listings, measured together |
| `check_set.py` | `check_set` | several items worn together |
| `search_item.py` | `search_item`, `prices` | cheapest listings of a base or unique |
| `rolls.py` | | which modifiers make the price: weak rolls, and the ones a similar item must have |
| `price_item.py` | `price_item` | asking prices of similar items, of blank bases and of fractured modifiers |
| `sales.py` | `sales` | own listings and sales; the share of the asking price that `sell_plan` counts |
| `uses.py` | | what a unique is good for besides selling: recipes, anvil upgrades, special copies, filter tiers |
| `history.py` | | prices learned from earlier searches and sales, so that fewer searches are needed |
| `rules.py` | `sales` | rules learned greedily from the sales: what brings more or less than its estimate, what does not sell |
| `combos.py`, `combos.json` | `combos` | modifier combinations buyers look for; prices in `data/combos.json` |
| `report.py` | | HTML pages with short links in `data/` |
| `trade_login.py` | | sends searches with the login made in PoB |
| `trade_search.js` | | to paste in a trade site tab |

All programs share one request budget (`data/rate_state.json`). Do not delete that file and do not run two searches at once.
