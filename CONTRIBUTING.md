# Contributing to poe2-build-tools

Read [AGENTS.md](AGENTS.md) for working rules and [README.md](README.md) for setup.

Work on a branch and open a pull request against `main`. The PR title must be a
conventional commit title (`feat: ...`, `fix: ...`). Add a short user-facing
entry under `Unreleased` in [CHANGELOG.md](CHANGELOG.md). Avoid emoji.

Before opening a PR, run:

```powershell
python -m ruff check .
python tests/test_market.py
python tests/test_upgrades.py
python tests/test_tools.py
```

`tests/test_pob_mcp.py` needs Path of Building, your own `config.json`, build
and `data/current_gear.txt`; say in the PR whether you ran it.

## Layout
- `scripts/*.py`: one program per task; `tools.py` offers them to `pob_mcp.py`, the MCP server.
- `scripts/lua/`: the parts that run inside Path of Building, started by `pob_engine.py`.
- Shared: `builds.py` (finding and combining builds), `measure.py` (numbers, scores, conditions), `market.py` and
  `listings.py` (trade site), `cli.py`, `report.py`, `config.py`.
- `tests/`: `test_pob_mcp.py` needs Path of Building, the others run offline.

Releases are prepared by the manual Release workflow on `main`.

Contributions are distributed under this project's [AGPL-3.0 license](LICENSE).
Only submit code and assets you have the right to contribute.
