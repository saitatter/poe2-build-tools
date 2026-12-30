# The Rust version

A port of poe2-tools, with a window in GPUI at the end. The Python version stays the one to use until this one does the same.
Both read and write the same `config.json` and `data/poe2.db`.

The tests of a part are ported first, then the part is written until they pass. `cargo test` runs them; Path of Building, the game and
the network are not needed.

| Python tests | Here | Still missing |
| --- | --- | --- |
| `test_store` | `tests/store.rs`, `tests/config.rs`, `tests/sales.rs`, `tests/stash.rs` | the folders of Path of Building |
| `test_waystone` | `tests/waystone.rs` | nothing |
| `test_expedition` | `tests/expedition.rs` | everything that reads or draws a picture: icons, walls, the counter, following the map |
| `test_program` | `tests/version.rs`, `tests/config.rs` | the programs and the MCP server |
| `test_market` | `tests/site.rs`, `tests/market.rs`, `tests/remnants.rs` | reading the picture of a remnant, the pictures of its choices |
| `test_worth` | `tests/worth.rs` | nothing |
| `test_tools`, `test_stash_scan` | `tests/items.rs`, `tests/market.rs`, `tests/history.rs`, `tests/sales.rs`, `tests/affixes.rs`, `tests/public_tabs.rs`, `tests/combos.rs`, `tests/stash.rs` | reading and drawing a stash tab picture, crafting and the tools for a build |
| `test_stash` | `tests/stash.rs` | running background programs |
| `test_upgrades`, `test_convert`, `test_app`, `test_engine`, `test_pob_mcp` | | everything |
