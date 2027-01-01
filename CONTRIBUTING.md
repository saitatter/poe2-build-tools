# Contributing to ExileKit

Read [AGENTS.md](AGENTS.md) for working rules and [README.md](README.md) for setup.

Work on a branch and open a pull request against `main`. The PR title must be a
conventional commit title (`feat: ...`, `fix: ...`). Add a short user-facing
entry under `Unreleased` in [CHANGELOG.md](CHANGELOG.md). Avoid emoji.

Before opening a PR, run from the repository root:

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

And if you changed anything in `tools/`, run `python -m ruff check .`.

## Layout
- `crates/exilekit/`: core Rust library and offline integration tests.
- `crates/exilekit-cli/`: 41-tool MCP server and CLI binary (`exilekit-cli`).
- `crates/exilekit-app/`: GPUI desktop app and Windows overlays (`exilekit-app`).
- `lua/`: Lua scripts executed inside Path of Building's embedded LuaJIT runtime.
- `packaging/`, `tools/`: Windows installer (`installer.iss`), release script (`release.py`), package smoke check (`smoke_package.py`), and RePoE waystone mod exporter (`waystone_mods.py`).
- `.claude/skills/`: instructions for AI assistants using the MCP tools.
- `data/` and `builds/` hold local files.

## Game profiles

The desktop app and CLI use the same integration through `exilekit::games::current`.
Only Path of Exile 2 is supported. Keep its trade routes and Path of Building
folder names in `crates/exilekit/src/games/exile2.rs`. Pass raw league names and
query text to the route helpers so they encode each component once.

`program::home()` resolves the existing installation root and applies the current
game profile. Path of Exile 2 keeps its original root. The path `games/exile1`
under that root is reserved for a future profile. Resolving the path creates
no files. Use the profile directory for all game-specific store keys.

## Desktop features

In `crates/exilekit-app/src`, the `expedition`, `waystones` and `stash_state` modules own
their state and a child `view.rs` with GPUI rendering and page-specific handlers.
`stash_state/remnants.rs` owns the OCR worker and price updates. The `pages/` directory holds separate To Do, Wealth, Sales and Settings modules.
The window owns navigation, focus, shared dialogs and event routing. Keep algorithms that
can run without GPUI in `crates/exilekit`.

The [offline benchmarks](docs/feature-benchmarks.md) cover the Waystone catalog,
modifier filtering and Expedition wall tracing.

## Source and releases

Every `.rs` file starts with `// SPDX-License-Identifier: AGPL-3.0-only`.

`python tools/release.py` shows the next version and its notes; with `--push` it puts what is under `Unreleased` beneath
the new version, commits and tags that, and sends both to GitHub with your own login. The tag starts the Release workflow,
which runs the tests, builds and tries the installer and only then publishes.

Contributions are distributed under this project's [AGPL-3.0 license](LICENSE).
Only submit code and assets you have the right to contribute.
