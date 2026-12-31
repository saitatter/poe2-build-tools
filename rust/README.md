# The Rust version

A complete Rust port of poe2-tools (`poe2` library, `poe2-cli` MCP server and CLI, and `poe2-app` GPUI desktop window with native Windows overlays).
Both the Python and Rust versions read and write the same `config.json` and `data/poe2.db`.

The tests of a part are ported first, then the part is written until they pass. `cargo test` runs them; Path of Building, the game and
the network are not needed.

| Python tests | Here | Still missing |
| --- | --- | --- |
| `test_store` | `tests/store.rs`, `tests/config.rs`, `tests/sales.rs`, `tests/stash.rs`, `tests/engine_and_crafting.rs` | nothing |
| `test_waystone` | `tests/waystone.rs`, `crates/poe2-app/tests/app.rs` | nothing |
| `test_expedition` | `tests/expedition.rs`, `tests/vision.rs`, `crates/poe2-app/tests/app.rs` | nothing |
| `test_program` | `tests/version.rs`, `tests/config.rs`, `crates/poe2-cli/tests/mcp_and_cli.rs` | nothing |
| `test_market` | `tests/site.rs`, `tests/market.rs`, `tests/remnants.rs` | nothing |
| `test_worth` | `tests/worth.rs` | nothing |
| `test_tools`, `test_stash_scan` | `tests/items.rs`, `tests/market.rs`, `tests/history.rs`, `tests/sales.rs`, `tests/affixes.rs`, `tests/public_tabs.rs`, `tests/combos.rs`, `tests/stash.rs`, `tests/vision.rs`, `tests/engine_and_crafting.rs`, `tests/upgrades_and_convert.rs` | nothing |
| `test_stash` | `tests/stash.rs`, `crates/poe2-app/tests/app.rs` | nothing |
| `test_upgrades`, `test_convert` | `tests/upgrades_and_convert.rs` | nothing |
| `test_app`, `test_engine`, `test_pob_mcp` | `crates/poe2-cli/tests/mcp_and_cli.rs`, `crates/poe2-app/tests/app.rs` | nothing |
