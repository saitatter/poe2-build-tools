"""The window of the project (PyQt6): stash prices, what to do, Expedition planner, sales and settings, side by side."""
import importlib.util, subprocess

TITLE = "PoE2 tools"


def missing_packages():
    """What to do when packages are missing, or None."""
    missing = [name for name in ("PyQt6", "PIL", "numpy") if importlib.util.find_spec(name) is None]
    return "The window needs packages that are missing (%s). Install them once with:\n\npython -m pip install -r requirements.txt" % ", ".join(missing) if missing else None


def start(page="stash"):
    """Opens the window in a process of its own, for the MCP server, which does not need PyQt6 itself."""
    from poe2.core import config, program
    missing = missing_packages()
    if missing:
        raise ValueError(missing)
    flags = getattr(subprocess, "DETACHED_PROCESS", 0) | getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
    subprocess.Popen(program.command("poe2.app", page, window=True), cwd=config.ROOT, creationflags=flags, stdin=subprocess.DEVNULL,
                     stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, close_fds=True)
