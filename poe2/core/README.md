# core

| Module | What it does |
|---|---|
| `config.py` | settings from `config.json`: league, character, build, skills, budgets |
| `store.py` | what is remembered between runs: the SQLite database `data/poe2.db`, with documents, collections and transactions |
| `old_files.py` | takes over the JSON files of versions before the database |
| `version.py` | which version this is, and whether a newer one was released |
| `program.py` | where the files are and how programs start each other, from the source and from the package |
| `builds.py` | finds, reads and combines saved PoB builds |
| `pob_engine.py` | loads the installed Path of Building without a window and runs scripts from `poe2/lua` |
| `pob_worker.py` | the same engine in a program of its own, which ends while there is nothing to calculate |
| `pob_eval.py` | runs one Lua script on a build from the command line |
| `measure.py` | puts items on in PoB: damage, EHP, score, what breaks, conditions that hold part of the time |
| `cli.py` | output and error handling of the command line programs |

Score = damage % (average of the skills in `config.json`) + `ehp_weight` x EHP %.
