# Contributing to poe2-tools

Read [AGENTS.md](AGENTS.md) for working rules and [README.md](README.md) for setup.

Work on a branch and open a pull request against `main`. The PR title must be a
conventional commit title (`feat: ...`, `fix: ...`). Add a short user-facing
entry under `Unreleased` in [CHANGELOG.md](CHANGELOG.md). Avoid emoji.

Before opening a PR, run from `rust/`:

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

And if you changed anything in `tools/`, run `python -m ruff check .`.

## Layout
- `rust/crates/poe2/`: core Rust library and offline integration tests.
- `rust/crates/poe2-cli/`: 41-tool MCP server and CLI binary (`poe2-cli`).
- `rust/crates/poe2-app/`: GPUI desktop app and Windows overlays (`poe2-app`).
- `lua/`: Lua scripts executed inside Path of Building's embedded LuaJIT runtime.
- `packaging/`, `tools/`: Windows installer (`installer.iss`), release script (`release.py`), package smoke check (`smoke_package.py`), and RePoE waystone mod exporter (`waystone_mods.py`).
- `.claude/skills/`: instructions for AI assistants using the MCP tools.
- `data/` and `builds/` hold local files.

Every `.rs` file starts with `// SPDX-License-Identifier: AGPL-3.0-only`.

`python tools/release.py` shows the next version and its notes; with `--push` it puts what is under `Unreleased` beneath
the new version, commits and tags that, and sends both to GitHub with your own login. The tag starts the Release workflow,
which runs the tests, builds and tries the installer and only then publishes.

Contributions are distributed under this project's [AGPL-3.0 license](LICENSE).
Only submit code and assets you have the right to contribute.
