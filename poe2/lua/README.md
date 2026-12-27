# lua

Scripts that run inside the headless Path of Building. `core/pob_engine.py` loads a build, sets `ARGS` and runs one of them; `out(...)`
returns a line. The comment at the top of each file lists its arguments and the lines it returns, and helpers shared by all of them
(`prepare`, `recalc`, `buildNumbers`, `finish`, ...) are in `pob_engine.py`.

| Used by | Scripts |
|---|---|
| core | `stats`, `item`, `supports`, `upgrades` |
| character | `sync`, `nodes`, `combos`, `campaign`, `instills`, `augments`, `spirit`, `fit_attributes`, `gems`, `requirements`, `together`, `wear` |
| trade | `mods`, `set`, `bows`, `rings`, `flasks`, `trade`, `login` |
| crafting | `craft`, `craft_measure`, `corruption` |
| items | `triage` |

Nothing is written to PoB's folders, except the character import, which PoB's own code prepares.
