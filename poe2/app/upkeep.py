"""Keeps the public tabs up to date while the app is open: imports them every two hours and prices what is new.

It gives way to the user: nothing starts within ten minutes of a search, and a price check ends what runs here. The trade site
allows about 15 requests in 5 minutes, and an import takes one for every ten items.
"""
import contextlib, threading, time

from PyQt6.QtCore import QTimer

from poe2.items import stash_jobs, stash_run
from poe2.trade.rates import Rates
from poe2.trade.site import MarketError

BY = "Automatic update"
EVERY = 2 * 3600  # seconds between two imports
QUIET = 10 * 60   # and since the last search, of the app or an agent
RETRY = 30 * 60   # after an import that failed
MOST = 50         # more items without a price are a stash that was never priced: hours of searches, so the user starts that


class Upkeep:
    def __init__(self, work, now=time.time):
        self.work, self.now = work, now
        self.later = 0  # nothing starts before this time
        self.clock = QTimer(work.page)
        self.clock.timeout.connect(self.due)

    def begin(self):
        self.clock.start(60 * 1000)
        self.warm()

    def warm(self):
        """Keeps the prices of poe.ninja fresh in the background; most of the time there is nothing to do."""
        def read():
            with contextlib.suppress(MarketError, OSError):  # the old prices still serve
                Rates().renew()
        threading.Thread(target=read, daemon=True).start()

    def runs(self):
        return bool(self.work.outside and self.work.outside["by"] == BY)

    def due(self):
        """Starts what is due, if nobody needs the trade site now."""
        self.warm()
        work, now = self.work, self.now()
        if not stash_jobs.options()["auto_import"] or not stash_jobs.settings().get("account"):
            return
        if work.hand or work.single or not work.free() or stash_jobs.running() or now < self.later or now - stash_jobs.last_search() < QUIET:
            return
        if now - stash_jobs.last_import(work.page.base) >= EVERY:
            self.start("import")
        else:
            self.price()

    def price(self):
        """Prices the new items of the public tabs, if there are some and not a whole stash of them."""
        new = stash_run.new_items(self.work.page.base)
        if new and sum(new.values()) <= MOST:
            self.start("price", list(new))

    def start(self, kind, names=()):
        try:
            stash_run.start(kind, names, BY, self.work.page.base, auto=True)
        except (ValueError, OSError) as error:
            self.later = self.now() + RETRY
            return self.work.say("the public tabs were not updated: %s" % error)
        self.work.beside()
        self.work.controls()

    def ended(self, state):
        """What ran beside the window has ended. After an import the new items follow at once."""
        if state.get("by") != BY or self.now() < self.later:  # it was made to wait
            return
        if state["failed"]:
            self.later = self.now() + RETRY
        elif state["kind"] == "import" and not self.work.single:
            self.price()

    def give_way(self):
        """The user wants a price now; the rest is done when it is quiet again."""
        if self.runs():
            self.later = self.now() + QUIET
            stash_jobs.ask_to_stop()

    def stopped(self):
        """The user pressed Stop."""
        self.later = self.now() + EVERY

    def close(self):
        self.clock.stop()
        if self.runs():
            stash_jobs.ask_to_stop()
