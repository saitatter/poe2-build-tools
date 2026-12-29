"""Usage: python -m poe2 [PAGE] [FILE]          the window (see poe2/app/window.py)
       python -m poe2 mcp                    the MCP server, for Claude Code and other clients
       python -m poe2 -m poe2.MODULE ...     one of the programs
In the package this is poe2-cli, and "PoE2 Tools" without a word."""
import multiprocessing, os, runpy, sys


def main():
    multiprocessing.freeze_support()
    words = sys.argv[1:]
    if words[:1] == ["-m"] and len(words) > 1 and words[1].startswith("poe2."):
        if sys.stdout:
            sys.stdout.reconfigure(line_buffering=True)
        sys.argv = words[1:]
        runpy.run_module(words[1], run_name="__main__", alter_sys=True)
    elif words == ["mcp"]:
        from poe2.server import pob_mcp
        pob_mcp.main()
    elif words[:1] in (["-h"], ["--help"]) or not words and os.path.basename(sys.executable).lower() == "poe2-cli.exe":
        print(__doc__)
    else:
        from poe2.app.__main__ import main as window
        window()


if __name__ == "__main__":
    main()
