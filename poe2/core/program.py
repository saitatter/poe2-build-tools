"""How the programs of the project start each other, and where their files are: the same from the source and from the packaged app.

The package has two programs that share everything: "PoE2 Tools.exe", the window, and "poe2-cli.exe", which has a console. The second one
does what "python" does for the source: poe2-cli -m poe2.items.triage ..., and poe2-cli mcp is the MCP server.
"""
import os, sys

NAME = "PoE2 Tools"
FROZEN = bool(getattr(sys, "frozen", False))  # started from the package
FILES = getattr(sys, "_MEIPASS", None) or os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))  # what comes with the project
CLI = "poe2-cli.exe"
PORTABLE = "portable.txt"  # beside the programs: keep config.json, data and builds there too


def home():
    """The folder with config.json, data and builds. An installed app must not write beside its programs."""
    chosen = os.environ.get("POE2_TOOLS_HOME")
    if chosen:
        if not FROZEN and FILES not in os.environ.get("PYTHONPATH", "").split(os.pathsep):  # programs are started in that folder and must find the modules
            os.environ["PYTHONPATH"] = os.pathsep.join(filter(None, [FILES, os.environ.get("PYTHONPATH")]))
        return os.path.abspath(chosen)
    if not FROZEN:
        return FILES
    beside = os.path.dirname(sys.executable)
    return beside if os.path.exists(os.path.join(beside, PORTABLE)) else os.path.join(os.environ.get("LOCALAPPDATA") or os.path.expanduser("~"), NAME)


def python(window=False):
    """The Python to start a program with. The app runs in pythonw, which has no console; its programs need the one with a (hidden) console,
    or everything they start in turn would open a console window of its own."""
    folder, name = os.path.split(sys.executable)
    if FROZEN:
        return os.path.join(folder, NAME + ".exe" if window else CLI)
    path = os.path.join(folder, ({"python.exe": "pythonw.exe"} if window else {"pythonw.exe": "python.exe"}).get(name.lower(), name))
    return path if os.path.exists(path) else sys.executable


def command(module, *arguments, window=False, live=False):
    """The command that runs a module of the project. live: what it prints arrives at once."""
    return [python(window)] + (["-u"] if live and not FROZEN else []) + ["-m", module] + list(arguments)
