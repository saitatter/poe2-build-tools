# lua

Scripts that run inside the headless Path of Building. `crates/exilekit/src/pob_engine.rs` loads a build, sets `ARGS` and runs one of them; `out(...)`
returns a line. The comment at the top of each file lists its arguments and the lines it returns, and helpers shared by all of them
(`prepare`, `recalc`, `buildNumbers`, `finish`, ...) are in `crates/exilekit/src/pob_bootstrap.lua`.

| Used by | Scripts |
|---|---|
| core | `stats`, `item`, `supports`, `upgrades` |
| character | `sync`, `nodes`, `combos`, `campaign`, `instills`, `augments`, `spirit`, `fit_attributes`, `gems`, `requirements`, `polish`, `conditions`, `affinities`, `timeless`, `sockets`, `together`, `wear` |
| trade | `mods`, `set`, `sets`, `bases`, `pairs`, `uniques`, `notables`, `flasks`, `trade`, `login` |
| crafting | `craft`, `craft_measure`, `corruption`, `worn` |
| items | `triage` |

Nothing is written to PoB's folders, except the character import, which PoB's own code prepares.

## Speed
- Use `quick()` or `buildNumbers()` to compare. `recalc()` also fills PoB's Calcs tab and costs about five times as much: only for
  scripts that read `mainOutput` or `mainEnv`, or that go on with `calculator()`.
- The LuaJIT limits at the top of `BOOTSTRAP` (`crates/exilekit/src/pob_bootstrap.lua`) matter most: with the usual ones everything is three times slower.
- Answers of the scripts in `PURE` (`crates/exilekit/src/pob_bootstrap.lua`) are kept in `data/pob_cache`. A script that writes, logs in or reads the network must not be in it.
