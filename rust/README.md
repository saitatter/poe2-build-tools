# Rust workspace

`poe2-tools` is implemented in Rust across three workspace crates:

- `crates/poe2`: core library (`store`, `config`, `pob_engine` LuaJIT FFI, `character`, `crafting`, `trade`, `items`, `affixes`, `triage`, `estimates`, `expedition`, `stash_*`, `waystone`, `remnants`, `version`).
- `crates/poe2-cli`: concurrent JSON-RPC 2.0 MCP server (41 tools) and standalone CLI subcommands (`mcp`, `triage`, `prices`, `search`, `one`, `public-tabs`, `expedition`, `build-to-pob`, `stash`).
- `crates/poe2-app`: native GPUI desktop application with Windows overlays (`PricePanel`, `PriceTags`, `MapMarks`), interactive Stash & Expedition canvases, embedded WebView2 Sales login, and PoB `Plate` rendering.

## Checks

Run from `rust/`:

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

All tests run offline without Path of Building, the game, or the network. Every `.rs` source file carries the `// SPDX-License-Identifier: AGPL-3.0-only` header.
