# Changelog

## Unreleased

### Features
- Items on the Stash tab show their sockets, blue when there are runes in them.
- The Temple plan over the game shows one step at a time: the next card and its cell, then the medallions one by one. Cards without a good place are named with the reason.
- **Read from the game** on the Temple page shows how far it is, on the page and over the game, and is done sooner.

### Fixes
- A picture on the Expedition page stays fitted to the page after it is read, instead of zooming in on the remnants, and its bottom is no longer cut off when the buttons take more than one row.
- Choices of a remnant that come into view when you scroll its list get their price too; only those of the first two seconds did. What is on the screen is priced first.
- Level 20 skills with a long name no longer say "no price": the rune beside the name was read as a letter of it.
- A choice of a remnant with its name below the runes has one price in the middle of it, and no "not read" beside its runes.
- Path of Building gives its memory back two minutes after the last item was measured. Before, more than 300 MB stayed every time, up to 1 GB and more.
- The marks over the Expedition map go away a fifth of a second after the map is closed, before it took more than a second. Following the map takes less of the processor, and so does looking for it while it is closed.
- Trial keys (Djinn Barya, Inscribed Ultimatum) have a price: that of the cheapest ones of the same level or higher.
- The last cards of a Temple hand are read: when no room card of a certain size was among them, all cards were missed and the plan disappeared.
- A price check key with the letter F, such as Shift+F, is that key again: every press of Shift alone started a price check, also for a Shift+click. Holding Shift for a click after the key starts nothing either.
- The Settings say when a price check key cannot be used, instead of taking Alt+E without a word.
- A Verisium Pile shows the price of one Verisium, because the list does not say how much is in it.

### Refactors
- Everything that follows the game (Temple, Expedition) uses one loop, and the code for overlays, keys and windows is in parts of its own.
- The crafting study and the search for upgrades are split into steps.

## v0.3.0 (2027-01-02)

### Features
- **For you** in the Stash works: items of the open tab are measured on your build in Path of Building, and those better than what you wear show with the damage and effective hit pool they bring.
- The price panel also says what the item does on your character, a few seconds after it opens.
- The Settings list the damage skills of your build to choose from, instead of a field to type them in.
- To do, Wealth, Sales and Temple have the game's own pictures in the menu too, and all of them are larger, smoother and lighter.
- The panel of the Stash is right next to the tab and takes the room that is left: the item card grows with it. Prices on the items are larger, with larger orbs, and so are the tiers on every card.
- **Show over the game** draws the temple plan on the Temple Console in the game: a number on every card and its cell, a letter on every medallion, and on request the layout to grow into. It follows what you place.
- The Temple page and the `temple` tool read the medallions and say which to use now, where, and which to save.

### Fixes
- The Expedition plan stays on the map in the game: it disappeared for good once the map was read again or a mark was changed, and for a moment whenever one look at the map failed. A changed plan is drawn at once, also while you stand still.
- The list of a remnant no longer stays on "Reading..." while the gems of an earlier list wait for their turn at the trade site.
- New installations get the pictures of the orbs next to prices and of the pages in the menu; they were no longer downloaded.
- The words in the menu no longer look lower than their picture, whose dark parts could hardly be seen.
- **Plan crafting** finds the build named in the Settings; it looked in the wrong folder.
- The level an item needs is read as the game writes it now.
- Choices of a remnant with many runes, whose name is on a second line, no longer get a false "not read" between them.

### Refactors
- The Temple Console is read about twice as fast, and about eight times as fast while it stays open.

## v0.2.1 (2027-01-01)

### Fixes
- **Update now** finds the installer under the new name of the project on GitHub.

### Docs
- The project on GitHub is called ExileKit, as the app is; it was poe2-tools. Old links still lead there.
- v0.2.0 was not published, so this is the first release with everything listed under it.

## v0.2.0 (2027-01-01)

### Features
- **Update now** in the message about a new version downloads the installer, checks it and opens the app again in the new version. Only in the installed app; the portable one still gets the link.
- A **Temple** page plans Atziri's Temple: it reads the Temple Console from the game or a screenshot, numbers where each card goes for more loot and a short walk, and shows what the temple gives before and after. The `temple` tool does the same for the assistant.
- Sales are a list with the picture, name and price of every item, the card of the item under the mouse, a scrollbar, and filters for sold, listed and withdrawn. What the sales teach has its own page.
- Stash tabs can be dragged into another order again.
- `find_upgrades` compares the best offers in their final form again: with quality, catalysts, augments, an instilled notable and runeforging that pay for themselves, against the worn item with the same. It also names better items that need a repair first.
- ExileKit now uses a gold E and teal gemstone icon for its Windows executable, window, installer and README.
- Renamed the desktop app and Windows packages to ExileKit while retaining the installer identity and access to existing profiles.
- Left-aligned the Stash tab canvas with a permanent right-hand inspector panel (showing hovered/pinned item `Plate`, verdict, crafting plan, actions, and tab overview) and added customizable per-verdict Stash color coding (borders, subtle cell tints, list labels, and filter dots) editable live from the right-hand panel and persisted in `data/exilekit.db`.
- A **Waystones** page makes the words to paste in the stash search: tier, revives, rarity, corruption, the totals of a waystone and modifiers to want or avoid, each with a least roll. It keeps profiles, can copy on every change and opens the same search on the trade site.
- Stash, Expedition and Waystones have the game's own pictures in the menu.
- The price check key can be changed in the Settings; Alt+E stays the usual one.
- The price to ask is a whole number of the largest orb that comes close to the value, so 2.7 divine is asked in chaos and not as a decimal.
- Price check over the game: with **Price on Alt+E**, which is on from the start, Alt+E in the game opens a panel that shows the item under the mouse as the game draws it, its price and the cheapest listings with the icons of the orbs, the details under the mouse; click a heading to sort the listings, click modifiers to search by them, set lowest rolls, search again or open the trade site. A click beside the panel or another window in front closes it, so it is never over the app itself, and the app stays as it was. It can be dragged. The same item asked again shows the last answer without a new search.

- Tools of the MCP server run at the same time: a price no longer waits for a search that takes minutes, and a second measurement gets an engine of its own.
- `find_upgrades` answers within about two minutes with what it found so far; the same call again goes on with the searches that are left.
- The app learns what each modifier and pair of modifiers adds to a price, per kind of item, from every price and listing it sees. Items get a value score, the promising ones are searched first, and `mod_values` shows the weights and how well they do.
- Price checks are much faster: orbs and items whose price is still kept show it at once, others show an older price or that of similar items while the search runs. Prices are kept for a day, those under 2 exalted for a week; Search asks again.
- Alt+E works for everything: the app presses Ctrl+C once for you, so an item needs no other key, and what you copy yourself is left alone.
- Alt+E with the list of a remnant open shows the price of every choice beside it, the best one lit.
- Alt+E answers much sooner, most of all with the list of a remnant: the program that reads the screen stays running and reads at once, instead of starting again for every press. A price that is still being downloaded has a spinner. When no list is read, it says so.
- What each choice of a remnant is worth is written right of its row in the game, in place of a panel of its own, and moves with the list while you scroll it.
- A list of a remnant in which nothing has a price, such as skills and supports, is recognised. Skill and support gems, which poe.ninja does not price, are asked for on the trade site, each row with a spinner until its price is there. Each choice has its picture beside it.
- Sales and listings keep the whole item: every modifier with prefix or suffix, tier and range, and what the trade site sent for it, to learn rules and weights from later. The listings near the price of a searched item are kept whole too. The sales history of the site names no tiers, so those come from the public tabs, or are worked out from the value and marked so.
- An import or pricing that was cut off, because the app was closed or the computer went off, goes on when you open the app again. What you stopped yourself stays stopped.
- While the app is open the public tabs are imported every two hours and new items are priced. It waits until nothing was searched for ten minutes, stops for a price check and can be switched off in the settings.
- Pricing a tab goes from the most promising item to the least by its value score, and says when only cheap looking ones are left. Items with more than 5000 matches take one request instead of two.
- Tablets are compared with unused ones, and a used one gets the part of their price that it has uses left.
- Every price check counts as an estimate for a later sale, and `sales` says how close the estimates were to what was paid.
- `try_changes` measures any mix of items, runes, passives, supports, skills, gem levels and quality together, with the price and what breaks.
- `check_in` imports the character, says what changed since the last check and lists the next improvements in one call.
- `prices` also knows uniques, and names the tool to use for what poe.ninja does not list.
- **On the game's map** draws the planned explosives over the map in the game. The marks follow the map as you walk, and a new map is read and planned when you open it.
- The Expedition plan keeps explosives out of walls, which are read from the outlines on the map and shaded red on the page.
- Explosives you place in the game are recognised on its map, and the plan goes on from the last one with as little change as possible. They stay drawn in grey when the game hides them, joined to the detonator. How many are left is read from the game, so the count is right also when some were placed unseen. While you walk, the walls are read again from several pictures of the map, and the plan changes when it turns out to go through one. How far apart you place explosives is remembered for the next maps.

### Refactors
- The tools of the assistant are grouped by topic, one function each, and the Expedition page is drawn panel by panel. Nothing changes for the user.
- The app, the assistant and the command line run stash jobs through the same code, with the same progress, time left and stop.
- Removed code, dependencies and an icon that nothing used, and comments that named files of the former Python version.
- Kept existing Path of Exile 2 profiles in place and reserved a separate directory for the first game. Trade links now use consistent URL encoding across the desktop app and CLI.
- Load Expedition, Waystones, Settings and item artwork on demand. Open reports only when visited and keep automatic sales checks available.
- Separated To Do, Wealth, Sales and Settings into individual page modules and corrected the MCP command fallback path.
- Stash now reuses the fitted tab image when filtering or pinning items and skips identical repaints.
- Remnant scrolling reuses resized reward icons until the list closes.
- Grouped the Stash, Expedition and Waystones views with their page state. Waystones reuses normalized modifier text and Expedition skips weak pixels when tracing walls.

### CI & Build
- The Rust checks keep their build between runs and have 30 minutes, so they are no longer cut off before the tests end.
- Renamed Rust packages, binaries, scripts and configuration paths to ExileKit. New profiles use `exilekit.db` and existing databases remain in place.
- Desktop benchmarks now isolate the single-instance port file for each launch.
- Added repeatable Windows startup, memory, idle CPU and offline repaint benchmarks.
- Promoted the Rust workspace (`Cargo.toml`, `Cargo.lock`, `crates/`) to the repository root, removed the superseded Python package, tests, PyInstaller packaging, and stale Python references, moved Path of Building Lua scripts to `lua/`, embedded `waystone_mods.json` in `exilekit`, added `SPDX-License-Identifier: AGPL-3.0-only` headers across all Rust files, and switched launchers, Inno Setup packaging, and GitHub Actions workflows to build and test the Rust binaries directly.

### Fixes
- A choice of a remnant that was read wrong on the first picture is corrected by the next ones, and the frame of the list is left out of the picture.
- A choice of a remnant no longer loses its price when the frame of the list is read as a mark after its name.
- The Temple page reads all cards in hand, calls the rooms as their cards do, and counts as the game does: power reaches one cell less than thought, and every room's bonus is rounded down.
- The prices beside the list of a remnant show as soon as the list is read, with a turning ring at every row whose price is still coming, instead of after the download of all prices. Rows that the first picture missed are read again, and a row that stays unread says so.
- The price panel opens in the middle of the game's screen, whole, can be moved by its title, and opens next time where you left it.
- The price panel over the game no longer closes right after it opens. It took the keyboard from the game when it fitted its size to the item.
- The sliders of the Expedition page go to a second row in a narrow window instead of out of it.
- The menu of a right click in the stash opens at the mouse, also in a large window, and closes with a click beside it.
- The icons of the side menu are in line with their names.
- Waystones in the sales history no longer have "Item Class:" in their name.
- The public tabs are imported every two hours again and new items priced, and a job that was cut off goes on at the next start. The app had lost this, though the setting was still there.
- Stop ends pricing and importing at once, also during a long wait. Before, pricing went on unseen until the end of the tab, and a second job could run beside it.
- Tab 1 shows the prices that the command line, the assistant and the sales history know. The app kept its own in another place.
- A price searched again for an item of a tab is kept in the tab, and the minimum price of the Settings counts for single items too.
- An import that the site answers only in part no longer reports the missing items as gone. What was read is shown at once and kept after a stop.
- **Price all tabs** prices only what has no price yet, the most promising items of all tabs first, and no longer counts twice in the Wealth chart.
- Alt+E shows an older or estimated price while it searches, and a late answer no longer appears on another item or reopens a closed panel.
- The `stash` tool starts pricing and importing itself, as its description says; `exilekit-cli price` does the same from the command line. The app shows the result when it ends.
- Expedition: placing an explosive where the plan has it keeps the rest of the plan. How far apart explosives were placed is learned again, and the plan changes when a newly seen wall is in its way. Pictures of the map no longer hold up the window, and painted areas stay when the walls are read again.
- Moving the Expedition detonator with Shift+click now preserves brush history for Ctrl+Z.
- Late remnant prices no longer reopen a dismissed list. A trade rate limit stops the remaining lookups and clears pending indicators.
- Fixed remnant choice detection when `Skill Level ...` / `Support: ...` rows appear above a single poe.ninja-priced item on the same right edge, and wired live trade-site gem price lookup and icon fetching (with per-row spinners) into the remnant overlay.
- Added a distinct gold `DETONATOR` target reticle cursor when holding Shift on the Expedition map canvas.
- Made hover tooltips compact and properly wrapped so text never overflows the tooltip box.
- Upgraded the Alt+E `PricePanel` overlay and Stash hover `Plate` to match PoE 2 in-game rendering 1:1 with Path of Building tiled headers (`itemsheader{rare,magic,unique,foil,gem,white}`), `itemsseparator*`, Fontin SmallCaps centered text, clickable modifier highlights with inline `min` roll fields directly on the plate, ornate double-bordered Search button with side diamonds, and dynamic content-fitted popup height.
- Hid the automatic red wall shading on Expedition (keeping walls enforced silently when **Keep out of walls** is checked so only user paint-brush strokes are shown), vertically centered sidebar icon labels, and aligned the **Sales** page 1:1 with a clean monospace ledger report.
- The Rust app now resolves the source checkout root when built inside the repository, detects Path of Building 2 in `%APPDATA%` and `pob_dir`, and matches the Python desktop UI styling 1:1 (top hamburger sidebar toggle with Settings pinned at bottom and left-accent active bar, Fluent icon glyphs, inline action-row status bar, rounded pill group chips, Fontin SmallCaps tab strip with crisp vector close buttons and right-aligned orb total summary, dynamically centered stash picture with crisp DirectWrite badges and exact hit-testing, 1:1 Expedition toolbar with Explosives/Most remnants inputs, gold-dot checkbox and draggable sliders, full-height Wealth chart with 5 gridlines and point dots, and native floating hover tooltips instead of a bottom status bar).
- Expedition sliders (`Lines`, `Numbers`, `Icon frames`, `Brush`) now composite cached GPU texture layers via `.opacity(...)` with zero re-rasterization or disk I/O during drag; wall shading now uses `reach = 60` with the detonator included and is decoupled from `Icon frames`; left-drag paints a semi-transparent green priority brush and right-drag paints a semi-transparent red avoid brush with live cursor preview, undo, and automatic re-planning.
- Rust overlays (`PriceTags`, `MapMarks`, Expedition `marks_layer`, and `PricePanel`) now use anti-aliased `tiny-skia` vector drawing + TrueType (`swash`) outlined fonts, choice and orb PNG icons, per-kind Expedition icon colors, PoE bronze double-bordered `PricePanel` with `Plate` and diamond roll toggles, matching Python 1:1.
- Replaced the external Python StashSage dependency in `exilekit::estimates` with a built-in pure-Rust Gradient Boosted Decision Tree (GBDT) price estimator trained automatically from searches, downloaded listings, combinations, and sales in `data/exilekit.db` (stored in `exilekit::store`, self-validated with group holdout Spearman order and median error, zero Python runtime).
- The list of a remnant with a single priced choice below a skill or support is recognised.
- With The Thaumic Draw and Archmage on, attacks show the mana they cost, also Bow Shot, and Mana Tempest counts for it then.
- `best_supports` plans up to five sockets on skills of items and the ascendancy too, not only the sockets that are filled.
- The walls of an Expedition are read again with newer SciPy, as the installed app has; it ended in an error.
- Alloys, such as Cyclonic Alloy in the list of a remnant, have a price: that list of poe.ninja was not read.
- Opening the Expedition page after an update beside the open app no longer ends the app; it asks to be opened again.
- Orbs no longer wait for the currency exchange of the trade site, which gave no usable price and used up requests. What has no price there is said to have none instead of failing.
- Tablets, charms, flasks, waystones and relics get a price: they are compared with others of the same base. A tab is also searched for tablets and charms.
- Prices of few listings that were kept from before 2026-12-29 were far too high and are not used again.
- Plain bases without modifiers are no longer listed as things to look at by hand.
- Stash prices never advise destroying an item because another one like it was cheap, or when you ask much more for it. Few listings that differ a lot are marked to check.
- The rune list marks augments that go in only once and says that the gains of two sockets do not add up.
- An item with few listings is no longer priced too high: the price comes from the cheapest quarter, not from the middle of the first ten.
- The price check says a price in divine and chaos at the rates of that search, not at those saved with the open stash tab.
- Unique flasks, charms and other uniques outside the gear slots get a price; before, they were only marked to be checked by hand.
- A stash tab that was taken away comes back also after the folder of the program was moved or renamed.

## v0.1.0 (2026-12-29)

### Features
- **The app** (`PoE2 Tools`): stash prices, to do list, Expedition planner, wealth, sales and settings in one window. It needs no AI assistant, sends
  nothing to the game, and pricing also works without Path of Building.
- **Installer and portable zip** with the app, the MCP server and all they need; no Python. From the source, `python -m poe2.app.shortcut` makes a
  desktop shortcut and `poe2-tools.bat` starts the app.
- **Stash tabs** come from your public tabs on the trade site, or from one PrintScreen and Ctrl+C on each item. They are drawn like the game's stash
  with a price on every item, side by side or as one list, and can be searched, filtered, reordered, taken away and brought back.
- **Item cards** look like those of the game, with the tier and range of each modifier, the price and how sure it is. Letters and frames are the
  game's when its font and Path of Building are there.
- **Pricing** starts with the items that look valuable, waits out the limits of the trade site, can be stopped at any time and keeps what it found.
  Prices of similar items you sold or that were searched lately save requests; optional StashSage models improve the order.
- **Uniques** also show what else they are good for: Loreweave, the Verisium Anvil, special copies and good bases for unidentified ones.
- **Sales** are marked by hand or read from the trade site's history with a login of the app's own. Rules learned from them correct the estimates,
  and the to do list says what to list, reprice or confirm as sold.
- **MCP server** with 38 tools that measure on your own character in Path of Building, and a Claude Code skill that says how to use them.
- **Upgrades:** `find_upgrades` searches any kind of item or base, `best_set` and `check_set` put items together, `compare_item`, `wear_items` and
  `search_item` help to choose. Comparisons name lost resistances, attributes, spirit, mana and a smaller largest hit.
- **Character:** `what_next` ranks every improvement by gain and price; `polish`, `passive_value`, `passive_swaps`, `instill_value`, `augment_value`,
  `skills`, `best_supports`, `gem_quality`, `spirit_options`, `condition_value`, `affinity_value`, `weapon_set_value`, `timeless_value`, `weak_spots`,
  `campaign_rewards` and `fix_requirements` look at one part each. `import_character` says what each change did.
- **Crafting and selling:** `craft_odds`, `sell_plan`, `corrupt_value`, `price_item`, `combos`, `triage_items`, `stash` and `sales` give odds, net
  profit, risk and when to stop.
- **Guides:** `simulate_set` tries a later stage of a guide with your gear, `rebuild_guide` makes the build from a Maxroll planner.
- **Expedition planner:** finds the icons in a screenshot of the map, plans the chain of explosives around the places you mark and draws it.
- When poe.ninja does not answer, its last rates serve for up to three days, and the app and the reports say how old they are.
- The app says when a new version is out, with a button to its page. It asks GitHub at most once a day and sends nothing about you; the Settings turn it off.

### Fixes
- Pricing goes on when the trade site or poe.ninja answers with a maintenance page or breaks off; before, the whole job ended.
- Programs that work at the same time no longer lose prices, sales or settings the others wrote.
- A `config.json` with a missing setting works, and one that cannot be read is named in a message; before, the app did not open and said nothing.
- The installed app keeps saved calculations in its data folder instead of beside its programs.
- Path of Building no longer leaves an empty folder in the temporary files at every start; old ones are removed.
- `rebuild_guide` uses the Path of Building folder from the settings, and names a stage that the planner does not have.
- A second start on a busy computer waits longer for the open window before it opens one of its own.

### Refactors
- Everything the tools remember is in one SQLite database, `data/poe2.db`, instead of about fifty JSON files. The files of older versions are taken
  over on the first start and moved to `data/backup/json files`. Close the app and restart the MCP server when updating. `config.json` stays a file.
- Sorting items (`triage`) is split into choosing the order, pricing, saving and reporting.
- `Market` is three parts: requests and their limits (`site.py`), currency and unique prices (`rates.py`), searches for gear (`market.py`). Ranking upgrades is
  split into measuring, judging and describing.
- The stash page is made of parts instead of inheriting them: the row of tabs, the list, what runs, the menu and the card.

### CI & Build
- Every change of the app is built, started and installed on GitHub. A release has the installer, the portable zip and their checksums.
- `python tools/release.py --push` makes a release. No personal token has to be kept on GitHub, and nothing is public before the installer was tried.
- The checks of flake8-bugbear and flake8-simplify are on.

### Docs
- Documented per-page startup, memory and CPU measurements and the repaint benchmark results.
- The project is called poe2-tools; it was poe2-build-tools. The README begins with what the app does and how to start.
