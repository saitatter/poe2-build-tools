"""The window of the project (PyQt6): stash prices, what to do, Expedition planner, sales and settings, side by side."""
import importlib.util, subprocess

TITLE = "PoE2 tools"


def start(page="stash"):
    """Opens the window in a process of its own, for the MCP server, which does not need PyQt6 itself."""
    from poe2.core import config
    from poe2.items import stash_jobs
    missing = [name for name in ("PyQt6", "PIL", "numpy") if importlib.util.find_spec(name) is None]
    if missing:
        raise ValueError("the window needs packages that are missing (%s): python -m pip install PyQt6 pillow numpy scipy" % ", ".join(missing))
    flags = getattr(subprocess, "DETACHED_PROCESS", 0) | getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
    subprocess.Popen([stash_jobs.python(window=True), "-m", "poe2.app", page], cwd=config.ROOT, creationflags=flags, stdin=subprocess.DEVNULL,
                     stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, close_fds=True)
