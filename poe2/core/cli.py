"""What the command line scripts share: UTF-8 output, short error messages and leaving without the Lua teardown."""
import os, sys

from poe2.trade.market import MarketError
from poe2.core.pob_engine import PobError


def show(text):
    sys.stdout.buffer.write((text + "\n").encode("utf-8"))
    sys.stdout.flush()


def leave(failed=False):
    sys.stdout.flush()
    os._exit(1 if failed else 0)  # tearing down the headless Lua state can crash; nothing is left to save


def run(answer):
    """Print what answer() returns, or its error, and end the program."""
    failed = False
    try:
        text = answer()
    except (ValueError, OSError, MarketError, PobError) as error:
        text, failed = str(error), True
    show(text)
    leave(failed)
