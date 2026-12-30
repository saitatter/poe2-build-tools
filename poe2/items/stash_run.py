"""Prices stash tabs or imports the public ones in the background, for an agent and for "Price all tabs".

Usage: python -m poe2.items.stash_run price [TAB ...]        without a name: every tab with items that are not priced yet
       python -m poe2.items.stash_run import
What it does is on the board (stash_jobs.Board), where the window and the MCP tool follow and stop it.
"""
import argparse, os, subprocess, sys, time

from poe2.core import config, program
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


def new_items(base, public=True):
    """{tab: how many of its items were never priced}, of the public tabs or of all. One whose search failed is not new."""
    count = {}
    for name, (path, prices) in stash_jobs.tabs(base).items():
        if name.startswith("public ") or not public:
            count[name] = sum(i["state"] in ("waiting", "working") for i in stash_tab.load(path, prices or triage.DETAILS)[0])
    return {name: number for name, number in count.items() if number}


def programs(kind, base, names, auto=False):
    """(what it works on, command). Several tabs are priced together, so that the most promising items of all come first.
    auto: started by the app itself: only new items, and no tab that was taken away."""
    if kind == "import":
        account = stash_jobs.settings().get("account")
        if not account:
            raise ValueError("no account name is set: press Import listings or Settings in the stash window once")
        return ["public tabs"], stash_jobs.public_command(account, base, auto)
    found = stash_jobs.tabs(base)
    return names, stash_jobs.price_command([(found[name][0], found[name][1] or triage.DETAILS) for name in names], stash_jobs.options(), new=auto)


def start(kind, names=(), by="an agent", base=triage.OPEN, auto=False):
    """Starts it in a process of its own and returns what it works on. ValueError when something runs already or nothing is to do."""
    running = stash_jobs.running()
    if running:
        raise ValueError("%s already: %s" % (running["by"], stash_jobs.board_words(running)))
    names = to_price(base, names) if kind == "price" else []
    steps, _ = programs(kind, base, names, auto)
    board = Board(by, kind, steps)  # on the board before it runs, so that a second start is refused
    flags = getattr(subprocess, "CREATE_NO_WINDOW", 0) | getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
    try:
        subprocess.Popen(program.command("poe2.items.stash_run", kind, *names, "--base", base, "--by", by, "--id", board.state["id"], *(["--auto"] if auto else [])), cwd=config.ROOT,
                         creationflags=flags, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, close_fds=True)
    except OSError:
        board.end(True, "it could not be started")
        raise
    return steps


def run(board, base, command, pause=0.5):
    """Runs the program and keeps the board up to date. Returns whether it ended well."""
    job, progress, imported = Job(board.state["kind"], command), Progress(), None
    while not job.over:
        for event in job.events():
            if event["phase"] == "imported":
                imported = event
            else:
                progress.take(event)
        if board.asked_to_stop():
            job.stop()
            board.end(True, "stopped; what was done is kept")
            return False
        board.post(done=progress.done, total=progress.total, words=progress.words())
        time.sleep(pause)
    if job.failed:
        board.end(True, "%s failed: %s" % ({"price": "pricing", "import": "the import"}[board.state["kind"]], job.last_line()))
        return False
    said = [imported_words(imported)] if imported else []
    for name in board.state["steps"] if board.state["kind"] == "price" else ():
        path, prices = stash_jobs.tabs(base)[name]
        items = stash_tab.load(path, prices or triage.DETAILS)[0]
        stash_jobs.snapshot(os.path.join(os.path.dirname(base), "wealth"), name, stash_tab.selling(items))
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
    options.add_argument("--auto", action="store_true", help=argparse.SUPPRESS)
    args = options.parse_args()
    running = stash_jobs.running()
    if running and running["id"] != args.id:
        sys.exit("%s already: %s" % (running["by"], stash_jobs.board_words(running)))
    board = Board(args.by, args.kind, args.tabs, args.id)
    try:
        names = to_price(args.base, args.tabs) if args.kind == "price" else []
        board.state["steps"], command = programs(args.kind, args.base, names, args.auto)
        well = run(board, args.base, command)
    except Exception as error:  # whoever follows the board has to learn that it ended
        board.end(True, "%s: %s" % (type(error).__name__, error))
        raise
    print(board.state["says"])
    sys.exit(0 if well else 1)


if __name__ == "__main__":
    main()
