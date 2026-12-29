# Contributing to poe2-tools

Read [AGENTS.md](AGENTS.md) for working rules and [README.md](README.md) for setup.

Work on a branch and open a pull request against `main`. The PR title must be a
conventional commit title (`feat: ...`, `fix: ...`). Add a short user-facing
entry under `Unreleased` in [CHANGELOG.md](CHANGELOG.md). Avoid emoji.

Before opening a PR, run:

```powershell
python -m ruff check .
python -m pip install -r requirements.txt
python tests/run.py
```

`tests/test_pob_mcp.py` needs Path of Building, your own `config.json`, build
and `data/current_gear.txt`; say in the PR whether you ran it.

## Layout
- `poe2/`: the Python package, one folder per subject, each with a README ([overview](poe2/README.md)).
- `poe2/lua/`: the parts that run inside Path of Building.
- `packaging/`, `tools/`: the installer and the check of what it installs.
- `tests/`: `test_pob_mcp.py` needs Path of Building, the others run offline.
- `.claude/skills/`: how an assistant should use the tools.
- `data/` and `builds/` hold local files.

`python tools/release.py` shows the next version and its notes; with `--push` it puts what is under `Unreleased` beneath
the new version, commits and tags that, and sends both to GitHub with your own login. The tag starts the Release workflow,
which runs the tests, builds and tries the installer and only then publishes. If it fails for a reason outside the code,
run it again on GitHub. The Package workflow builds and starts the same
files for each change of the app. To build them yourself: `python -m pip install pyinstaller`, then
`pyinstaller --noconfirm packaging/poe2-tools.spec`.

Contributions are distributed under this project's [AGPL-3.0 license](LICENSE).
Only submit code and assets you have the right to contribute.
