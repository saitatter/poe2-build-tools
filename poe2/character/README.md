# character

| Module | MCP tool | What it does |
|---|---|---|
| `pob_sync.py` | `import_character` | replaces the saved build with the live character |
| `passives.py` | `passive_value`, `passive_swaps`, `campaign_rewards` | value of passives, swaps, missing campaign rewards |
| `instills.py` | `instill_value` | notables to instill on the amulet |
| `augments.py` | `augment_value` | runes and soul cores for a slot |
| `spirit.py` | `spirit_options` | heralds and buffs for the free spirit |
| `wear.py` | `wear_items` | a working copy with items and runes put on (`data/working.xml`) |
| `requirements.py` | `fix_requirements` | missing attributes: passives to switch, runes, a spare amulet for equipping |
| `gems.py` | `gem_quality` | gain and price of quality on skill gems |
| `what_next.py` | `what_next` | all of the above in one list, the best steps measured together |
| `simulate.py` | `simulate_set` | a later guide stage with your own gear |
| `build_to_pob.py` | `rebuild_guide` | makes a PoB build from Maxroll's `.build` files |
