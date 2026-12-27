"""Run a Lua script against a saved build with Path of Building (PoE2)'s engine, headless.

Usage: python -m poe2.core.pob_eval SCRIPT.lua BUILD [KEY=VALUE ...]
  BUILD  a PoB .xml file or a text file holding a PoB build code
  SCRIPT.lua is a path, or a name in poe2/lua, and runs with: build (loaded build), out(...) (print a line), recalc(), prepare(), ARGS
"""
import os, sys

from poe2.core import cli
from poe2.core.pob_engine import Engine, LUA, load_build


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    script, build = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
    if not os.path.isfile(script):
        script = os.path.join(LUA, sys.argv[1])
    # paths given in KEY=VALUE pairs are relative to the caller, but the engine changes directory
    args = dict(a.split("=", 1) for a in sys.argv[3:])
    for key in ("out", "keep"):
        if key in args:
            args[key] = os.path.abspath(args[key])
    xml = load_build(build)
    cli.run(lambda: Engine().run(script, xml, args))

if __name__ == "__main__":
    main()
