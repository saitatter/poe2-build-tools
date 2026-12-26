"""Run a Lua script against a saved build with Path of Building (PoE2)'s engine, headless.

Usage: python pob_eval.py SCRIPT.lua BUILD [KEY=VALUE ...]
  BUILD  a PoB .xml file or a text file holding a PoB build code
  SCRIPT.lua runs with: build (loaded build), out(...) (print a line), recalc(), prepare(), ARGS
"""
import os, sys

from pob_engine import Engine, PobError, load_build


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    script, build = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
    # paths given in KEY=VALUE pairs are relative to the caller, but the engine changes directory
    args = dict(a.split("=", 1) for a in sys.argv[3:])
    for key in ("out", "keep"):
        if key in args:
            args[key] = os.path.abspath(args[key])
    xml = load_build(build)
    failed = False
    try:
        text = Engine().run(script, xml, args)
    except PobError as error:
        text, failed = str(error), True
    sys.stdout.buffer.write((text + "\n").encode("utf-8"))
    sys.stdout.flush()
    os._exit(1 if failed else 0)  # skip Lua teardown; PoB never saves from here


if __name__ == "__main__":
    main()
