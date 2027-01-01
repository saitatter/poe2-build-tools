<p align="center">
  <img src="docs/branding/exilekit.png" alt="ExileKit" width="120">
</p>

<h1 align="center">ExileKit</h1>

<p align="center">
  <strong>Know what your items are worth and what to improve next in Path of Exile 2.</strong><br>
  A Windows app that prices your stash and plans Expeditions and Atziri's Temple, and 42 tools for an AI assistant that measure every
  upgrade, craft and passive on your own character in Path of Building.
</p>

<p align="center">
  <a href="https://github.com/saitatter/ExileKit/actions/workflows/tests.yml"><img src="https://github.com/saitatter/ExileKit/actions/workflows/tests.yml/badge.svg?branch=main" alt="Tests"></a>
  <img src="https://img.shields.io/badge/platform-Windows-2563eb" alt="Platform: Windows">
  <img src="https://img.shields.io/badge/Rust-2024-orange?logo=rust&logoColor=white" alt="Rust">
  <img src="https://img.shields.io/badge/MCP-42%20tools-b45309" alt="MCP server with 42 tools">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0-16a34a" alt="License: AGPL-3.0"></a>
</p>

<p align="center">
  <a href="#quick-start"><strong>Quick Start</strong></a> ·
  <a href="#price-your-stash">Stash Prices</a> ·
  <a href="#plan-an-expedition">Expedition</a> ·
  <a href="#plan-atziris-temple">Temple</a> ·
  <a href="#all-tools">All Tools</a> ·
  <a href="CHANGELOG.md">What's New</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

<p align="center">
  <img src="docs/screenshots/what-next.svg" alt="what_next: passives, gem levels, runes, runeforging and quality ranked by gain and price" width="100%">
</p>

---

## What it does

**The app** works on its own, without an AI assistant:

- **Prices your stash** - Imports your public tabs or the items you copy, and puts a price on each one, with how sure it is.
- **Says what to do with it** - What to sell, craft on first, keep, salvage or disenchant, and what is listed too high or too low.
- **Learns from your sales** - What really sold, and for how much, corrects the next estimates.
- **Plans Expeditions** - A screenshot of the map is enough to plan where the explosives go, around the places you mark yourself.
- **Plans Atziri's Temple** - Reads the Temple Console from the screen and says where each card goes, for more loot and a short walk.

**The MCP server** gives Claude Code and other assistants the same data and your character:

- **Your numbers, not a tier list** - Every item, passive, rune and gem level is put on your build in Path of Building, and the difference is what you see.
- **Upgrades you can afford** - The official trade site is searched for what helps this character; every listing comes with its price and a link.
- **Nothing breaks silently** - Lost resistances, attributes, spirit or charm slots are named. So are worse mana and a smaller largest hit.
- **Crafting with odds** - Plans combine orbs, omens, essences, bones and reforging, with the cost and the point at which to stop.

**Read-only by design.** The tools never buy, sell, message or play, and send no input to the game, with one exception: when you press Alt+E (or the key you chose in the Settings) for a price, the app presses Ctrl+C once so that the game copies the item. You get links; you decide.

Not affiliated with or endorsed by Grinding Gear Games.

---

## Inside the Tools

### Find upgrades
Name a slot, a kind of item or a base. Listings are ranked by what they do for your build, and uniques are measured before they are searched for. The results are also saved as a page with short links.

<p align="center">
  <img src="docs/screenshots/upgrades-page.png" alt="Upgrade page with price, damage and EHP change and the modifiers of a ring" width="100%">
</p>

### Spend one budget on a whole set
One item can bring back what another loses. `best_set` combines the listings already found, checks the set as a whole and says what to buy first.

<p align="center">
  <img src="docs/screenshots/best-set.svg" alt="best_set: a set of five items within the budget, in the order to buy them" width="100%">
</p>

### See what depends on the whole set
Affinities grow with every worn item that has a matching modifier. `affinity_value` counts them and names the next bonus.

<p align="center">
  <img src="docs/screenshots/affinities.svg" alt="affinity_value: the best affinities for the worn items and the next bonus of each" width="100%">
</p>

### Price your stash
Open the app (see [Quick Start](#quick-start)). On its **Stash** page press
**Import public tabs**, or **Collect a tab** and in the game PrintScreen once with the stash open, then Ctrl+C on each item. The window shows
the tab with a price on every item; point at one for how sure the price is, whether crafting on it first pays and what it lacks for a better paid
combination. The program sends nothing to the game: it reads what you copied and where your mouse is.

<p align="center">
  <img src="docs/screenshots/stash-window.jpg" alt="The stash window: a picture of the tab with a price on every item and the details of a ring" width="100%">
</p>

Prices come in item by item, with a progress bar, the time left and the waits for the trade site's limit counted down. Point at any button to read what it does.

| Button | What it does |
|---|---|
| Collect a tab, Done collecting | takes your PrintScreen as the picture and every item you copy with Ctrl+C |
| Price this tab, Price all tabs, Stop | asks the trade site item by item; what was priced is kept |
| Alt+E in the game, with the list of a remnant open | writes what each choice is worth (poe.ninja; gems from the trade site) right of its row. Works while Price on Alt+E is on; the list is read from the screen by Windows on your computer and followed while you scroll it, and no picture is kept |
| Import public tabs | reads your public tabs from the trade site: places and listed prices, nothing to copy. While the app is open it does this every two hours on its own and prices what is new, when nothing was searched for ten minutes (Settings: Keep the public tabs up to date) |
| Waystones page | choose tier, revives, rarity, corruption, least totals and modifiers to want or avoid, with a least roll; copy the words and paste them in the stash search of the game, or open the same search on the trade site. Keeps several profiles |
| Price on Alt+E | on from the start: Alt+E, or the key chosen in the Settings, in the game prices the item under the mouse, also one that is in no tab; a panel over the game (Windowed Fullscreen) shows tiers and price, and lets you choose the modifiers to search by |
| Open, Compare by | opens the search on the trade site, or lets you choose which modifiers and rolls to compare by |
| Search, Copy | asks the price of one item again; copies `~price 2 chaos` to paste in the game, in the largest orb where a whole number comes close (2.7 divine is asked in chaos) |
| Show as list, Search | the items in a sortable list; only those with the typed words in name, class or modifiers |
| The tabs above the items, + | keeps several tabs side by side |
| Wealth page | a chart of what your priced tabs ask over time and what you have sold |
| To do page | what to list, what is priced too high or too low, and what was probably sold |
| Right click on an item | everything you can do with it, in groups; what is salvaged, disenchanted or sold leaves the tab and can be brought back |
| Right click on an empty place | the tab and the pricing options |
| Listed, Sold, Withdrawn | records what happened to an item; rules are learned from what sold |
| Log in, Read sales now (Sales) | optional: records what the trade site says you sold, every half hour while the app is open. You log in once on the real page |
| Sales page | your listings, sales and what they say about your prices |
| For you | what is better than what you wear, measured on your build in Path of Building as the item is now, without runes or quality added. The price panel in the game says the same about its item. A worn unique is never called worse, because not all it does is counted |
| Plan crafting | what to improve on the kept item before selling it |
| Train price models (Settings) | built-in pure-Rust Gradient Boosted Decision Trees trained automatically from your saved searches, downloaded listings, and sales in `data/exilekit.db` (no Python required) |
| Settings page | `config.json` and the pricing options, and a button to import the character again |

<p align="center">
  <img src="docs/screenshots/stash-settings.jpg" alt="The settings window with league, character, build, budgets and pricing options" width="60%">
</p>

**Cheap uniques are not always junk.** The window also says when one is an ingredient for Loreweave, what the Verisium Anvil can make of it and what
that sells for, when a copy is special enough that the usual price is far too low, and when an unidentified one sits on a base that your NeverSink
filter ranks high.

**Fewer requests over time.** An item like one you sold or one searched lately takes that price, and items whose modifiers have only ever been cheap
are not searched. Every fifth of those is still searched, so an expensive one ends the shortcut, and none of them is advised to be destroyed.

### Plan an Expedition
Take a screenshot with the map overlay open and copy it, then press **Copied screenshot** on the Expedition page of the app. The planner finds the icons, searches for a chain of explosives that uncovers the most value and draws it on the map.

Or press **On the game's map** and go back to the game with the map overlay open: the map is read and planned there, and the numbered places are drawn over it. They follow the map as you walk, let every click through and disappear when the map is closed. The next Expedition is planned when you open its map. You place the explosives yourself.

As you place them, the app sees them on the map and plans the rest from the last one. One a little beside its place keeps the plan; one elsewhere changes only what has to change. The game shows explosives only near your character, so the app remembers those it has seen. The number of explosives left is read from the game: it fills in **Explosives** when none is placed yet, and tells when some were placed that the app has not seen. Walk past those with the map open.

<p align="center">
  <img src="docs/screenshots/expedition-over-game.jpg" alt="The planned places drawn over the map in the game: before the first explosive, and with 16 of 18 placed, where to put the last two" width="100%">
</p>

No explosive is planned inside walls, and the wire between two of them goes around walls where it can. While the plan is shown over the game, the walls are read again from several pictures as you walk: fire and monsters fade from them, and the plan changes if it turns out to cross a wall. When you place explosives farther apart than the app expected, it plans with that distance, and remembers it for the next maps. What was taken for a wall is shaded red on the page. If open ground is red, click on it; if a wall is not red, right drag a circle over it; or switch **Keep out of walls** off.

<p align="center">
  <img src="docs/screenshots/expedition-walls.jpg" alt="The Expedition page: walls shaded red and a chain of 18 explosives on open ground" width="100%">
</p>

<p align="center">
  <img src="docs/screenshots/expedition-auto.jpg" alt="An Expedition map before and after planning: icons framed by kind and a numbered chain of 15 explosives" width="100%">
</p>

You know more than the picture shows, for example which remnant offers a Divine Orb. Mark it, and the chain is planned around your marks:

<p align="center">
  <img src="docs/screenshots/expedition-window.jpg" alt="The planner window with important places circled, a crossed out remnant, two blocked areas and the planned chain" width="100%">
</p>

| Mouse | Meaning |
|---|---|
| Left click an icon, or drag a circle | important: planned before everything else |
| Left click empty ground | add a place the planner did not recognise |
| Right click an icon | never blast it, for example a remnant with dangerous runes |
| Right drag a circle | no explosive can be placed there: a wall that was not recognised |
| Shift + click | where the detonator is |
| Wheel, middle button | zoom, move |

Press Enter to plan and Ctrl+Z to undo. Marking the detonator starts the plan by itself. The sliders fade the lines, numbers and icon frames; hold Space to hide them all.

<p align="center">
  <img src="docs/screenshots/expedition-marks.jpg" alt="Close-up: pink circles are important, a red cross is never blasted, red circles are blocked" width="80%">
</p>

<details>
<summary><strong>How walls are recognised</strong></summary>

<p align="center">
  <img src="docs/screenshots/expedition-detection.jpg" alt="Six steps from the screenshot to open ground and walls" width="100%">
</p>

1. The game draws a thin, see-through lavender line around walls.
2. Blue against red and green: the line is bluer than what is under it, whatever the ground looks like.
3. A filter in 12 directions keeps what is a thin line.
4. Short pieces and lines that are too brown, such as grass and roots, are dropped.
5. Many maps have a haze over the walls. The brighter side of a line is then the wall. This is used only when the ground beside the icons agrees.
6. The two sides of a line are opposite, neighbours without a line between them are alike, and the ground at the icons is open. Solved together, this gives open ground and walls, also where a line has gaps.

</details>

<details>
<summary><strong>Setup and limits</strong></summary>

- Optional: items in the letters of the game. Download Fontin (TrueType) from [its author](https://www.exljbris.com/fontin.html) and put
  `Fontin-SmallCaps.ttf` in `data/fonts`. It is free to use, but may not be passed on, so it is not in this repository.
  The frames of the items are read from your Path of Building folder and are not in this repository either.
- The icons are downloaded once from poe2db.tw.
- Placement range and blast size are estimates. Check the planned positions in the game and keep the same map zoom.
- If the detonator is missing or misplaced, hold Shift and click its position on the Expedition canvas. Ctrl+Z restores the previous position.
- Bright ground and JPEG compression can confuse wall detection. Review the outline before using a plan. The planner cannot read remnant runes.
- The marks over the game need Windowed Fullscreen, the map zoom the plan was made at, and four or more icons in view. While they are on, the app looks at
  a small part of the game's window up to ten times a second to see where the map is, about 6 to 12% of one core; the pictures stay in memory. Screenshots do not show the marks.
- So far it was tried on four maps at 2560x1440. Reports from other maps and resolutions are welcome.

</details>

### Plan Atziri's Temple
Open the Temple Console in the game and press **Read from the game** on the Temple page, then go back to the game. The page waits until the console is in front, takes pictures of it until the temple is read and stops. **Copied screenshot** and **Open file** read a picture of yours. Nothing is pressed or clicked in the game: you place the cards.

The plan numbers the cards in the order to place them, on a grid with the game's own pictures, and shows what the temple gives before and after. Choose what the temple is for (loot, experience or reaching Atziri) and how much a longer walk counts against a layout. **Show the layout to grow into** shows where the plan is heading. The **medallions** are read too: the plan says which to use now and where, and which to save. Everything can be changed by hand: click a card and then a cell, click a room to raise its tier, right click to remove it.

**Show over the game** draws all of this on the Temple Console itself: a number beside every card and on its cell, a letter on every medallion and where it goes. It follows what you place, makes a new plan when you choose another cell, and goes away with the console. A card on its way with the mouse changes nothing.

<details>
<summary><strong>Rules and limits</strong></summary>

- What each room gives is taken from the game files of patch 1.0.1, as published by [exiledb.com](https://exiledb.com/tools/temple). Which rooms connect and raise each other, and that the fourth and later rooms of a kind count less, was found out by players and is not official. For two real temples the bonuses came out exactly as the game lists them.
- How much each bonus counts for a goal is a judgement. The game does not tell which tiles it removes after a run, so read the temple again before the next hand.
- Restricted rooms are left to you: the plan names them, and you choose the lit cell. So are the medallions for restricted rooms, which are used behind the Architect.
- A medallion is saved when it adds little now, unless all six places are taken. That limit is a judgement too. Medallions were tried on two real pictures with the same four of them.
- Over the game the app takes pictures of the game about four times a second while the switch is on. The marks were tried on a picture of the game, not yet while placing cards.
- Reading was tried on five real pictures, up to 2560x1440, one of them with six **cards in hand**: all rooms, tiers, paths and cards were right where nothing covered them. Still compare the cards with the game before you place anything. Cells that are not clear are marked with a question mark, and nothing is planned there.
- The pictures of the rooms are downloaded once from poe2db.tw.

</details>

### Just ask
The tools are an MCP server, so you ask in plain words and the assistant picks them:

| Question | Tools used |
|---|---|
| "What should I improve next?" | `check_in` |
| "What if I swap this ring, that support and two passives?" | `try_changes` |
| "Find me better gear, I have 100 exalted" | `find_upgrades` per slot, then `check_set` |
| "I have 300 exalted for several slots" | `find_upgrades` per slot, then `best_set` |
| "Can I buy both of these?" | `check_set` |
| "Why do I keep dying?" | `weak_spots` |
| "Which skill for bosses, which for maps?" | `skills` |
| "Are any of my passives a waste?" | `passive_swaps` |
| "What should I instill, and which rune goes here?" | `instill_value`, `augment_value` |
| "Is shocking the boss worth it?" | `condition_value` |
| "Should I craft on this item?" | `craft_odds`, then `find_upgrades` to compare with buying |
| "What is this worth, and should I improve it first?" | `sell_plan` |
| "Is it time to switch to the mana version?" | `simulate_set` |

---

## Quick Start

You need Windows. [Path of Building Community (PoE2)](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2) is needed for everything
that is measured on your character.

**The app, with everything it needs** (no Python):

1. Get the installer from the [releases](https://github.com/saitatter/ExileKit/releases), or the portable zip, which keeps its data in its own
   folder. The programs are not signed, so Windows may ask before the first start.
2. Open **ExileKit** and fill in the **Settings**: league, account, character, build. Once the build is there, choose your damage skills from its list.
3. In Path of Building, log in (Import/Export -> "Authorize with Path of Exile") and save a build with the name from the Settings.
4. For an AI assistant: **Settings > Copy the command for Claude Code**, and paste it in a terminal once. Other MCP clients start
   `exilekit-cli.exe mcp`. Then ask it to import your character, and what to improve. The instructions for assistants are in `skills/`.

**From the source** (Rust toolchain):

1. `cargo build --release --bins` builds both `exilekit-app.exe` and `exilekit-cli.exe`.
2. Run `ExileKit.bat` (or `target/release/exilekit-app.exe`) to open the app.
3. Start your MCP client (for example `claude`) in this folder and approve the `pob` server.

| Without Path of Building | |
|---|---|
| works | the app: importing and collecting tabs, prices, to do list, wealth, sales, the Expedition and Temple planners |
| does not | For you, upgrades, crafting plans, builds and most MCP tools; they say what is missing. Item cards have no tiers and a plain frame |

<details>
<summary><strong>Optional settings</strong></summary>

- **Compare with a Maxroll guide:** export its `.build` files into `builds/` and set `planner`.
- **Another Path of Building folder:** name it in the Settings (`pob_dir` in `config.json`), or set the environment variable `POB_DIR`.
- **Another folder for settings and data:** set `EXILEKIT_HOME`. New installations use `%LOCALAPPDATA%\ExileKit`. Existing installations keep using `%LOCALAPPDATA%\PoE2 Tools` unless the new folder already exists. Source builds use the repository folder. The previous home variable and existing SQLite databases are still recognized.
- **Search with your login:** set `"trade_login": true`. Without a login the trade site refuses searches by total value, so
  `find_upgrades` makes several searches by single modifiers. With it, one per price limit is enough. Path of Building's own code sends
  them with the token in its settings; the token is not printed or stored elsewhere. The searches are then made as your account, so a
  rate limit or restriction may apply to the account. If the login does not work, the search goes on without it.

</details>

---

## All Tools

<details open>
<summary><strong>Your character</strong></summary>

| Tool | What it does |
|---|---|
| `import_character` | refresh the build from your live character, and what each change did to damage and EHP; the old file is backed up |
| `stats` | life, resistances, attributes, largest hit survived, mana while attacking, DPS |
| `what_next` | everything to improve now in one list, with the best steps measured together |
| `polish` | gem levels, quality, runeforged bases and catalysts for what you already wear |
| `passive_value`, `passive_swaps` | weak passives, a plan for the next points, swaps of points already spent |
| `instill_value`, `augment_value` | notables for the amulet; runes and soul cores for a slot, with prices |
| `skills` | every skill side by side: damage to a boss and a normal enemy, cost, what it reaches, what PoB leaves out |
| `weak_spots` | why the character dies, worst first with a fix, and which numbers are wasted |
| `gem_quality`, `best_supports` | 20% quality per gem; the best support gems for a skill, also for skills inside Mirage Deadeye |
| `spirit_options` | heralds and buffs the free spirit allows |
| `condition_value`, `affinity_value` | what shock, Onslaught and other conditions add; what each affinity adds |
| `weapon_set_value` | passives and weapons for one skill only, on a second weapon set |
| `timeless_value` | what a Timeless jewel is worth in a socket |
| `campaign_rewards` | permanent campaign rewards the build does not have |
| `fix_requirements` | missing attributes and the cheapest ways to get them |

</details>

<details>
<summary><strong>Buying</strong></summary>

| Tool | What it does |
|---|---|
| `find_upgrades` | search the trade site for any kind of item or base and rank listings and uniques, with links |
| `compare_item` | what changes if you equip an item |
| `best_set` | the best set for a budget, out of the listings already found |
| `check_in` | imports the character, says what changed since the last check and lists the next improvements |
| `try_changes` | any mix of items, runes, passives, supports, skills, levels and quality measured together: gain, price and what breaks |
| `mod_values` | what each modifier, and each pair, adds to the price of a kind of item, learned from the prices seen so far |
| `check_set` | equip several items together: total change and what breaks |
| `wear_items` | a working copy of the build with bought or planned items; other tools take it as `build=working` |
| `search_item` | cheapest listings of a named base or unique, for example trial keys |
| `prices` | currency, essence, omen and rune prices from poe.ninja |

</details>

<details>
<summary><strong>Crafting and selling</strong></summary>

| Tool | What it does |
|---|---|
| `craft_odds` | is an item worth crafting on: what to keep, odds, cost and when to stop |
| `corrupt_value` | what a Vaal Orb could add to an item or take away |
| `price_item` | what people ask for an item like yours |
| `sell_plan` | sell as it is, or improve it cheaply first: net profit, risk and when to stop |
| `combos` | modifier combinations buyers look for, with current asking prices |
| `stash_map` | opens the app on its stash page (usable on its own): prices, buttons to collect, price and import, sales marks and settings |
| `stash` | your stash tabs without the window: what is unlisted or priced wrong, details of an item, marks, and pricing or importing in the background |
| `triage_items` | equip, sell, keep as base, salvage or disenchant; with `plan` one table that also says what to craft on first |
| `sales` | what you listed, what it sold for and the share of the asking price you really get |

</details>

<details>
<summary><strong>Builds and guides</strong></summary>

| Tool | What it does |
|---|---|
| `list_builds` | builds saved in Path of Building |
| `simulate_set` | a later stage of the guide with your gear: gain, price and what is missing |
| `rebuild_guide` | rebuild the guide build from the Maxroll planner |

</details>

---

## Command Line

Most tools also run without an MCP client via `exilekit-cli.exe`. Add `--help` for the options.

```
exilekit-cli mcp                                start the MCP server over stdio
exilekit-cli triage items.txt                   triage a tab of copied items
exilekit-cli prices "divine,chaos"              poe.ninja prices
exilekit-cli search "Inscribed Ultimatum"       search listings on the trade site
exilekit-cli one item.txt                       price check a single item
exilekit-cli public-tabs                        import public stash tabs
exilekit-cli price "Tab 1"                      price a stash tab; without a name what has no price yet
exilekit-cli expedition screenshot.png          plan explosives on a map screenshot
exilekit-cli build-to-pob                       convert Maxroll .build files to PoB XML
exilekit-cli stash todo                         inspect stash tabs or to-do items
```

---

## Good to Know

- **Searches take minutes.** The trade site limits requests, and the tools stay well below the limit.
- **New versions are installed only when you click.** The app asks GitHub once a day when it starts, and sends nothing about you. Settings > The app turns it off. **Update now** downloads the installer, compares it with the checksum on GitHub, and the app closes and opens again. An AI assistant that uses ExileKit has to be connected again afterwards. The portable version and a build from the source are replaced by hand.
- **Your data stays with you.** What the tools remember is in `data/exilekit.db`, an SQLite database, and your settings are in `config.json`. To make a backup, close the app and copy both.
- **Numbers are for comparing.** Path of Building's damage is not your exact in-game damage, and some triggers and buffs are not counted. The tools say so where they can.
- **Crafting odds are rough.** They use community estimates of the spawn weights, because the game does not publish them.
- **One item at a time.** `find_upgrades` measures each listing alone. Use `check_set` before you buy several.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Run `cargo test` from the repository root for the offline test suite.

## License

[GNU AGPL v3.0](LICENSE)
