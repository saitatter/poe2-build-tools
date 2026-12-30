# character

| Module | MCP tool | What it does |
|---|---|---|
| `pob_sync.py` | `import_character` | replaces the saved build with the live character |
| `effects.py` | (used by `import_character`) | what each change of an import did to damage and EHP |
| `skills.py` | `skills` | every skill side by side, on a boss and on a normal enemy |
| `weak_spots.py` | `weak_spots` | why the character dies, worst first, and which numbers are wasted |
| `supports.py` | `best_supports` | supports for a skill, also for one inside another skill |
| `passives.py` | `passive_value`, `passive_swaps`, `campaign_rewards` | value of passives, swaps, missing campaign rewards |
| `instills.py` | `instill_value` | notables to instill on the amulet |
| `augments.py` | `augment_value` | runes and soul cores for a slot |
| `spirit.py` | `spirit_options` | heralds and buffs for the free spirit |
| `wear.py` | `wear_items` | a working copy with items and runes put on (`data/working.xml`) |
| `requirements.py` | `fix_requirements` | missing attributes: passives to switch, runes, a spare amulet for equipping |
| `gems.py` | `gem_quality` | gain and price of quality on skill gems |
| `polish.py` | `polish` | gem levels, quality, runeforged bases and catalysts for the worn things, with prices |
| `weapon_sets.py` | `weapon_set_value` | passives and weapons that suit one skill only, for a second weapon set |
| `sockets.py` | (used by `what_next`) | jewel sockets nearby and the modifiers worth having on a jewel there |
| `timeless.py` | `timeless_value` | average, best and exact value of a Timeless jewel in a socket |
| `extras.py` | `condition_value`, `affinity_value` | what fight conditions and affinities add |
| `changes.py` | `try_changes` | any changes of the build measured together, and saved as the working copy on request (`steps.lua` applies them) |
| `what_next.py` | `what_next` | the improvements in one list; the best steps are measured together and those that hurt the total are dropped |
| `simulate.py` | `simulate_set` | a later guide stage with your own gear |
| `build_to_pob.py` | `rebuild_guide` | makes a PoB build from Maxroll's `.build` files |
