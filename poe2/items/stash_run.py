"""Prices stash tabs or imports the public ones in the background, one program after the other, for an agent and for "Price all tabs".

Usage: python -m poe2.items.stash_run price [TAB ...]        without a name: every tab with items that are not priced yet
       python -m poe2.items.stash_run import
What it does is on the board (stash_jobs.Board, data/stash_job.json), where the window and the MCP tool follow and stop it.
"""
import argparse, os, subprocess, sys, time

from poe2.core import config
from poe2.items import stash_jobs, stash_tab, triage
from poe2.items.stash_jobs import Board, Job, Progress, imported_words


def waiting(items):
    return sum(i.get("state", "done") != "done" for i in items)


def to_price(base, names=()):
    """The names of the tabs to price: those given, else every one with something not priced yet."""
    found = stash_jobs.tabs(base)
    unknown = [name for name in names if name not in found]
    if unknown:
        raise ValueError("no tab \"%s\"; there are: %s" % (unknown[0], ", ".join(found)))
    items = {name: stash_tab.load(path, prices or triage.DETAILS)[0] for name, (path, prices) in found.items() if not names or name in names}
    chosen = [name for name, have in items.items() if have and (names or waiting(have))]
    if not chosen:
        raise ValueError("nothing to price: " + ("the tab is empty" if names else "every item has been priced; name a tab to price it again"))
    return chosen


def programs(kind, base, names):
    """[(name of the step, command)]"""
    if kind == "import":
        account = stash_jobs.settings().get("account")
        if not account:
            raise ValueError("no account name is set: press Import listings or Settings in the stash window once")
        return [("public tabs", stash_jobs.public_command(account, base))]
    found = stash_jobs.tabs(base)
    return [(name, stash_jobs.price_command(found[name][0], stash_jobs.options(), found[name][1] or triage.DETAILS)) for name in names]


def start(kind, names=(), by="an agent", base=triage.OPEN):
    """Starts it in a process of its own and returns the names of its steps. ValueError when something runs already or nothing is to do."""
    running = stash_jobs.running()
    if running:
        raise ValueError("%s already: %s" % (running["by"], stash_jobs.board_words(running)))
    names = to_price(base, names) if kind == "price" else []
    steps = [name for name, _ in programs(kind, base, names)]
    board = Board(by, kind, steps)  # on the board before it runs, so that a second start is refused
    flags = getattr(subprocess, "CREATE_NO_WINDOW", 0) | getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
    try:
        subprocess.Popen([sys.executable, "-m", "poe2.items.stash_run", kind] + names + ["--base", base, "--by", by, "--id", board.state["id"]], cwd=config.ROOT,
                         creationflags=flags, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, close_fds=True)
    except OSError:
        board.end(True, "it could not be started")
        raise
    return steps


def run(board, base, work, pause=0.5):
    """Runs the programs and keeps the board up to date. Returns whether all of them ended well."""
    said = []
    for number, (name, command) in enumerate(work):
        job, progress, imported = Job(board.state["kind"], command), Progress(), None
        while not job.over:
            for event in job.events():
                if event["phase"] == "imported":
                    imported = event
                else:
                    progress.take(event)
            if board.asked_to_stop():
                job.stop()
                board.end(True, "; ".join(said + ["stopped at %s; what was done is kept" % name]))
                return False
            board.post(step=name, at=number, done=progress.done, total=progress.total, words=progress.words())
            time.sleep(pause)
        if job.failed:
            board.end(True, "; ".join(said + ["%s failed: %s" % (name, job.last_line())]))
            return False
        if imported:
            said.append(imported_words(imported))
        elif board.state["kind"] == "price":
            path, prices = stash_jobs.tabs(base)[name]
            items = stash_tab.load(path, prices or triage.DETAILS)[0]
            stash_jobs.snapshot(os.path.join(os.path.dirname(base), "wealth.json"), name, stash_tab.selling(items))
            left = waiting(items)
            said.append("%s: %d items priced%s" % (name, len(items) - left, ", %d not" % left if left else ""))
    board.end(False, "; ".join(said))
    return True


def main():
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("kind", choices=("price", "import"))
    options.add_argument("tabs", nargs="*")
    options.add_argument("--base", default=triage.OPEN, help=argparse.SUPPRESS)
    options.add_argument("--by", default="a program", help=argparse.SUPPRESS)
    options.add_argument("--id", help=argparse.SUPPRESS)
    args = options.parse_args()
    running = stash_jobs.running()
    if running and running["id"] != args.id:
        sys.exit("%s already: %s" % (running["by"], stash_jobs.board_words(running)))
    board = Board(args.by, args.kind, args.tabs, args.id)
    try:
        names = to_price(args.base, args.tabs) if args.kind == "price" else []
        work = programs(args.kind, args.base, names)
        board.state["steps"] = [name for name, _ in work]
        well = run(board, args.base, work)
    except Exception as error:  # whoever follows the board has to learn that it ended
        board.end(True, "%s: %s" % (type(error).__name__, error))
        raise
    print(board.state["says"])
    sys.exit(0 if well else 1)


if __name__ == "__main__":
    main()
