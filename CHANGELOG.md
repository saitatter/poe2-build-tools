# Changelog

## Unreleased

### Features
- An installer and a portable zip with the app, the MCP server and all they need; no Python. Settings has the command that adds the tools to Claude Code.
- The app opens without a console: `python -m poe2.app.shortcut` puts it on the desktop. `stash-map.bat` and `expedition.bat` are gone; `poe2-tools.bat expedition` opens that page.
- Without Path of Building the app says so, links to it and lets you name its folder; pricing goes on without upgrades and crafting plans.
- The first start makes `config.json` by itself.
- Tabs of the stash can be dragged into another order and taken away with their "x". A right click on the tabs brings the last one back.
- Items are written in the font of the game when `data/fonts` has it (free, see the README).
- The card of an item is drawn like the one of the game: its frame, colours, underlined words, bands for fractured and desecrated modifiers,
  damage, speed and requirements (after an import), and letters that grow with the window. The app has larger letters on large screens.
- The bar with the name uses the pictures of your installed Path of Building: one for each rarity, for gems, relics and runeforged items, with
  the signs of desecrated and mutated items. Granted skills and the words of uniques are on the card too (after an import).
- Pointing at an item in the stash shows it beside the item as in the game with Alt held, with the tier and range of each modifier and
  its price. A click keeps the card open with all details and buttons; it replaces the panel at the right. The tiers are exact after an import of the public
  tabs or a copy with Ctrl+Alt+C; otherwise worked out from the value and marked with ~.
- The app can record your sales on its own, with the price they brought: log in once on the Sales page (needs `PyQt6-WebEngine`). What left
  the public tabs without a sale is recorded as taken back; the to do list shows it for a week, to be corrected.
- Pricing can start with the items that look valuable, by the StashSage price models (Settings, "Get price models"), and marks the others as
  probably cheap until they are searched. The models only decide the order; every price still comes from the trade site.
- One app for everything (`poe2-tools.bat`, PyQt6): stash, to do list, Expedition planner, wealth, sales and settings, with a menu on
  the left. `stash-map.bat` and `expedition.bat` open it on their page; a second start shows the window that is open already.
- Every button says what it does, beside the mouse and in the line at the bottom of the window.
- The right click menu of an item is in groups: price, sale and taking it off the tab. On an empty place it has the pricing options.
- The settings are in groups, each with an explanation.
- The progress of what runs is a bar on the row of buttons, and in the menu on every page.
- Importing the public tabs shows the items as they are read, lets you look through the tabs meanwhile, reads new listings first and
  keeps what was read when stopped.
- Pricing several tabs works on all of them together and searches the items first that are likely to be worth the most.
- "To do" in the stash window lists what to put up for sale, what is priced too high or too low, and what left the public tabs since the
  last import, to be confirmed as sold with a click. The `stash` tool has the same list as `todo`.
- "All tabs" shows the items of every tab in one list; Enter in the search field searches there, a double click opens the item in its tab.
- The stash window has keys (Ctrl+F, arrows, Ctrl+Tab, Escape), and remembers its place and tab.
- `stash` gives an agent the stash tabs as data, without the window: tables filtered by what is unlisted, over- or underpriced, everything
  known about one item, and marks for what was sold. Pricing and importing run in the background and can be followed and stopped.
- "Price all tabs" prices every tab with unpriced items while the tabs stay open to look at. The window also shows
  what an agent is running, and never runs a second job beside it.
- An import of the public tabs says what is no longer there since the last one, which was probably sold.
- A tab without a screenshot, such as an imported one, is drawn like the game's stash: navy behind items, ornamented empty places
  and a golden frame.
- The tabs of the stash window are side by side above the items, as in the game's stash, with "+" for a new one.
- "Import listings" reads your public stash tabs from the trade site into the stash window, with places, pictures and listed prices,
  also items without a price and tabs with more items than one search names.
- Prices in the stash window are a number and the game's icon of the orb; the icons are fetched once, on the first start.
- The price an item is listed or was sold for is written on it in the stash window.
- The stash window prices one item: open its search on the trade site, choose the modifiers to compare by, search again, copy
  the price note for the game. "Price check" prices every item you copy. Prices say how long ago they were searched.
- Several tabs side by side, a sortable list beside the picture, a search field, a chart of wealth over time and a legend.
- A right click on an item in the stash window marks it salvaged, disenchanted, sold or taken off; it leaves the tab there and
  can be brought back.
- The stash window has filters for what to salvage and what to disenchant.
- Listed for and Sold for ask for a number and an orb from a list, filled in with the estimate.
- `stash_map` (`stash-map.bat`) shows the last scanned stash tab in a window with the price on every item. Pointing at an item shows how sure the
  price is, whether and how to craft on it for profit, and what it lacks for better paid combinations.
- The `stash_map` window works without an AI agent: you collect a tab with PrintScreen and Ctrl+C on each item, and buttons price the items one by one with progress and time left, import the
  character, edit the settings and plan crafting. It opens before the first scan too.
- Items can be marked in the window as listed, sold or withdrawn. Rules learned from the sales say which items bring more or less than their
  estimate or do not sell; `sales` with `action=rules` gives them with the data.
- The buttons of `stash_map` light up under the mouse, and the ones that cannot be pressed are faded.
- Uniques show what else they are good for: an ingredient for Loreweave, what the Verisium Anvil can make of them and what that sells for, a
  special copy whose price is probably too low, and unidentified ones on a base that the installed NeverSink filter ranks high.
- Pricing asks the trade site less: an item like one you sold or one searched lately takes that price, and items whose modifiers were always
  cheap are not searched (every fifth still is, and none is advised to be destroyed). Settings or `--no-history` turn it off.
- Path of Building MCP server, trade upgrade search ranked by PoB, item triage and a Claude Code skill.
- `check_set` equips several items together and reports the total change and what breaks.
- `find_upgrades` can be limited to a base, required modifiers, energy shield or evasion, waits for rate limits on
  the command line and writes an HTML page with short links.
- `find_upgrades` also weighs every modifier PoB knows for the slot, searches for a strong one missing from the common
  list, and the HTML page links to a search by total value (needs a trade site login in the browser).
- `find_upgrades` can search with the login made in PoB (`trade_login`, `--login`): one search by total value per price
  limit instead of several. Off by default.
- `passive_value`, `campaign_rewards`, `search_item` and `prices` tools.
- `passive_swaps` searches the whole tree near the build: a plan for the next points and swaps of points already spent.
- `instill_value` ranks the notables to instill with their price and the uptime from which each beats the worn one.
- `augment_value` ranks runes and soul cores per socket, `spirit_options` the persistent skills the free spirit allows.
- `craft_odds` says which modifiers of a Rare to keep, the odds and cost to beat the worn item, and when to stop. It searches
  plans that combine orbs, omens, essences, desecration and reforging. The odds use the community spawn weights of craftofexile.com.
- `simulate_set` measures another guide stage with your own gear and found items and names what is still missing.
- `stats` shows augments, empty sockets and the instilled notable, and `import_character` ends with it.
- Conditions that hold part of the time can be given as `sometimes` with an `uptime`.
- `what_next` puts passives, instill, runes, gem quality and found items in one list and measures the best ones together.
- `what_next` lists jewel sockets up to three points away, or allocated and empty, with the modifiers worth having on a jewel there.
- `corrupt_value` measures what a Vaal Orb can add to an item and what it can take away.
- `gem_quality` measures 20% quality on each skill gem and lists the effects PoB does not count.
- `price_item` finds what people ask for an item like yours, with the same special modifiers and corrupted apart from not corrupted.
- `fix_requirements` says which attributes an item or the worn gear lacks and how to get them: passives to switch, runes with price and loss,
  or a spare amulet for the moment of equipping.
- `wear_items` makes a working copy of the build with items and runes that are bought but not imported, or only planned; the other tools
  take it as `build=working`. `import_character` says when the server sent the same character as last time.
- `polish` and `what_next` offer gem levels, quality, runeforged bases (with their Verisium cost) and catalysts for what is worn.
- `find_upgrades` measures every unique in PoB, in all its variants, and searches the trade site for the best ones.
- `best_set` finds the best set of items for a budget among the saved listings, measured together, with the order to buy in.
- `weapon_set_value` says whether a second weapon set pays; `timeless_value` what a Timeless jewel is worth in a socket.
- `craft_odds` takes Normal and Magic items and plans with the Fracturing Orb and Omen of Catalysing Exaltation.
- The MCP server loads changed Python files by itself.
- `condition_value` and `affinity_value` say what fight conditions and affinities add.
- Comparisons warn about worse mana and a smaller largest hit; `stats` shows both.
- `craft_odds` lists what a Bloodvial can add and plans with it when its price is given.
- `craft_odds` and `sell_plan` also plan with Omen of Greater Exaltation, alone or with a side omen.
- `find_upgrades` searches any kind of item (35, from foci to charms) or any base by name, and tries rings two at a time. It replaces `find_bows`, `find_rings` and `find_flasks`.
- Weapon searches start from the DPS of the worn weapon instead of fixed numbers.
- A search for one base no longer replaces the saved results of the whole slot.
- Path of Building calculations take a third of the time or less, with the same numbers; `best_supports` went from about 120 to 15 seconds and `what_next` from 80 to 18.
- A calculation that was already made for the same build is answered from `data/pob_cache` (kept 3 days).
- `instill_value` with a highest price no longer measures notables that cost more.
- `craft_odds` finds its plans about twice as fast and no longer names plans that work in less than 1% of the tries.
- `sell_plan` says whether to sell an item as it is or to improve it cheaply first: net profit, risk, and when to stop.
- `combos` lists the modifier combinations buyers look for in each item class with current asking prices, and can learn new ones from the market.
- `triage_items` points at items that have a well paid combination or are one modifier short of it.
- `find_upgrades` lists the strongest listings it does not offer and why, warns when copies of one item fill the search, and says how many
  attribute points are short while an item is being put on.
- `python -m poe2.items.expedition` reads a screenshot of an Expedition and draws where to place the explosives for the most value;
  `expedition.bat` opens the map in a window to mark what is important, what must not be blasted and where nothing can be placed.

- `price_item` and `triage_items` price blank (Normal) bases, Exceptional ones by their quality and sockets, and items with a fractured
  modifier as something to craft on; `sell_plan` also plans blank items.
- `triage_items` with `plan` answers for a whole tab with one table: sell, craft first or destroy, with prices.
- `sales` keeps what was listed and what it sold for; after five sales `sell_plan` counts your real share of the asking price instead of 80%.
- `what_next` also says for every worn item whether a bone or the Reforging Bench is worth a try, with the chance of better and worse.
- `augment_value` also judges the sockets of an item to buy, counts augments you own as free and names the best for its price; `what_next` picks by price too.
- The Expedition planner has a new look, sliders that fade its lines, numbers and icon frames, and plans in about 2 seconds instead of 7.
- `stats` warns about skills that cannot be used while riding a Rhoa, flasks that cost life and skills that use up the Runic Ward.
- `find_upgrades` compares the best listings and the worn item in their final form: with quality, catalysts, runes, the instilled notable and
  runeforging that pay for themselves, the total price, and the odds of a bone or the Reforging Bench.
- `import_character` says how much damage and EHP the changes gave or cost and which change did it, with a warning when one made the build worse.
- `skills` compares all skills of the build on a boss and a normal enemy, with cost, reach and what PoB leaves out.
- `weak_spots` says why the character dies, worst first with a fix, and which numbers are wasted.
- `best_supports` works for skills that hold others (Mirage Deadeye): both damages, duration, cooldown and supports for a free socket.

### Fixes
- Pricing no longer fails altogether when Path of Building or the chosen build is missing.
- An import says how many of your items it has found while it still searches, instead of "0 of 277" for minutes.
- Importing the public tabs marks which modifiers are fractured, desecrated or crafted, so that crafting advice does not count on changing them.
- Pricing gives the memory of Path of Building back while it waits for the trade site: 670 MB or more before.
- Pricing no longer spends most of its requests on the currency exchange, which answers only with a login now: a refused price is
  asked for again after an hour, and poe.ninja's is used meanwhile.
- No console window stays open beside the app.
- Imported items are priced again: the current Path of Building lists its bases in another way, so most of them had a class that no
  price search knew. Import once more to correct tabs that were imported before.
- The list of the stash window follows typing in the search field without delay.
- Narrow items show the icon of the orb instead of a squeezed name.
- An import says when it is waiting for the limit of the trade site, and fetches the pictures of the items several at a time.
- A sale or listing marked in the stash window while a tab is being priced is no longer lost when the pricing ends.
- An item whose price note changed keeps the price that was found for it, and is not searched again.
- `triage_items` with the file of another stash tab no longer writes over the prices of Tab 1.
- A price check of an item that is in the open tab now shows it.
- The small windows of the stash window open over its middle instead of the corner of the screen.
- A unique that costs under 10 ex on poe.ninja is asked on the trade site, where it can be listed for many times more. The stash
  window names prices in the nearest orb: exalted, chaos or divine.
- Magic jewels are priced, whatever their item level. An item without a price says why instead of a question mark, and is under
  "Not known yet" rather than "Little value".
- The triage says "not tried" instead of "no" when no combination price is known to judge crafting by, and also tries cheap items.
- Items marked "Unidentified (Tier 3)" are recognised as unidentified.
- `find_upgrades` names much better items that only lack a few attribute points or a resistance, instead of saying that nothing beats the worn one.
- `find_upgrades` no longer lists mana flasks that take part of the mana they give from life.
- The Thaumic Draw is measured with what it does: the damage buffs of Archmage and Mana Tempest count for attacks, so upgrade searches no
  longer make it look far worse than it is. A skill of an item without enough Spirit is left out, and `stats` says so and shows the level the attributes allow.
- `import_character` no longer counts a skill granted by an item twice.
- `find_upgrades` for jewels searches Megalomaniac by the passives that are worth most to the build, and counts the damage of companions,
  which it did not know.
- `find_upgrades` with a high `max_price` also searches the prices between the usual limits and that price, instead of only the top.
- `find_upgrades` also measures armour with the runes of the worn item, so a strong rune no longer hides better armour.
- `triage_items` goes on with the items that have no price yet when it is called again, instead of starting over with the same ones.
- `sell_plan` and `craft_odds` no longer read an item as having more prefixes or suffixes than it can have.
- An item list that gives the size of each item keeps two equal items side by side apart.
- `passive_swaps` and `what_next` no longer miss a swap because the first refunds tried for it cost spirit or attributes; `what_next` also shows the swap with the most EHP.
- `what_next` no longer lists found items that were compared with something you have replaced since, or that you wear by now.
- Every comparison respects how many of a unique jewel may be worn: `best_set` and `check_set` could suggest two that are limited to one.
- `find_upgrades` marks bows with reduced Projectile Range as broken, and `best_set` leaves them out: Path of Building counts nothing for it.
- `spirit_options` shows each skill at the highest level the character's attributes allow, not only its level.
- `find_upgrades` no longer asks quivers and jewels to repair a resistance, and goes on when one slot finds nothing.
- `passive_swaps`, `instill_value`, `what_next` and the uniques in `find_upgrades` count only the EHP that is left after a hit.
- `craft_odds` counts resistances for EHP only up to 75%, so its odds are no longer too high for items with several resistances.
- `what_next` drops steps that make the total worse when measured together.
- `best_supports` no longer plans more sockets for skills granted by an item or the ascendancy, where Jeweller's Orbs do not work.
- `augment_value` no longer offers an augment limited to one that is already worn, and marks a rune whose extra arrow PoB counts as nothing.
- Attributes needed by a skill that is only left out of the damage numbers count again as required.
- Bow searches leave out uniques: copies of a single one filled the results and hid better rare bows.
- `craft_odds` reads the advanced item copy (Ctrl+Alt+C) and warns when a normal copy can be read in two ways.
- Ring searches ask for the resistance of the ring that is easier to replace, not of the first one.
- Bow searches with a login also use the site's own bow DPS.
- Requests sent by several programs in the same clock tick are all counted against the rate limit.
- Jewel searches ask for three useful modifiers of any size, and each socket has its own results.
- A listing with clearly more damage is no longer hidden behind a cheaper one with a similar total score.
- `best_supports` says when PoB has no DPS for a skill instead of ranking zeros.
- `stats` and `best_supports` warn when a support blocks another one, and `stats` when PoB does not count a modifier.
- `search_item` gives one short link and a page of links instead of a very long link per listing.
- `stats` leaves out the skills that `config.json` disables, like the other tools.
- `passive_swaps` marks refunds that look free only because their condition (shocked enemy, recent critical hit) is off.
- `best_supports` names the supports PoB does not calculate instead of showing them as worth 0%, and answers in about half the time.
- `price_item` and `triage_items` no longer price a Rare by items that lack its skill levels, and leave weak rolls out of the comparison:
  gloves with +2 to Melee Skills were priced at 10 exalted while the cheapest similar ones cost 11 divine.
- Trade searches ask for the right Spirit, critical hit chance and attribute modifier: the site has two of each name, and the rare one was
  used, which found nothing.
- The Expedition planner recognises a detonator partly covered by a label, plans as soon as you mark one and shows its progress above the map.

### Refactors
- The stash page is split by subject, programs are started from one place, and `python tests/run.py` runs the offline tests together.
- The windows are in `poe2/app` and use PyQt6 instead of tkinter; `python -m poe2.items.stash_map` is now `python -m poe2.app stash`.
- What the stash window knows and what it draws are modules of their own, apart from the window.
- The stash scanner that moved the mouse and pressed Ctrl+C is gone: GGG allows one action per key press. No tool sends input to the game.
- The programs are in the package `poe2`, one folder per subject with a README each. Run them from the project folder as
  `python -m poe2.trade.find_upgrades boots`; restart the MCP server after updating.
- Lua scripts and tests have their own folders.
- The tool definitions are apart from the MCP protocol.
- Build loading, scoring and command line handling are shared by all programs.

### CI & Build
- Every change of the app is built, started and installed on GitHub. A release has the installer, the portable zip and their checksums, and
  keeps the notes written here instead of a list of commits.

### Docs
- The skill says what to check before advising on an item, with dated notes on Mirage Deadeye, Electrocuting Arrow and the Vaal Orb.
- Wrong advice has to become a test or a tool check, not only a note.
- The skill lists what PoB does not calculate and how to report conditional bonuses.
- Build knowledge notes for the skill, example questions in the README.
- Crafting reference for the skill: orbs, essences, omens, desecration, reforging and where to read odds.
