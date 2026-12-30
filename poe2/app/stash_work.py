"""What the stash page runs: collecting, importing, pricing a tab, all of them or one item, and how far it is."""
import contextlib, html, json, os, tempfile, time, webbrowser

from PyQt6.QtCore import QTimer
from PyQt6.QtWidgets import QInputDialog

from poe2.app import dialogs, overlay
from poe2.app.look import explain, with_orbs
from poe2.app.price_panel import PricePanel
from poe2.app.price_tags import PriceTags, moved, shrink, strip
from poe2.app.upkeep import Upkeep
from poe2.items import one, remnants, stash_hand, stash_jobs, stash_run, stash_tab
from poe2.items.items import is_item, parse
from poe2.core import store
from poe2.items.stash_tab import money
from poe2.trade.market import SEARCHED, Market, MarketError


NOTHING = 0.5   # seconds after asking the game for the item until it is clear that none is under the mouse
HELD = 2        # seconds Alt+E may be held; after that it was meant for something else
TICK = 25       # milliseconds between two looks for Alt+E and for what the game answered
FOLLOW = 0.03   # seconds between two pictures of the words of the list while its prices are shown, to follow its scrolling
CHANGED, LOST = 1.5, 14  # how unlike two such pictures are, 0 to 255: read the list again; where its rows are is not known
SOON = 0.1      # seconds after which, without an item from the game, the panel of the choices opens before anything is read
KEPT = 30 * 60  # seconds the answer for a copied item is shown again without a search


class Work:
    """One job at a time, a price search of a single item beside it, and collecting by hand. It reads and shows through the page."""

    def __init__(self, page):
        self.page, self.message = page, ""
        self.job, self.progress, self.board = None, None, None  # what this window runs
        self.outside = None  # a job of stash_run beside the window
        self.asking, self.imported = None, None  # the item a plan was asked for; what the import found
        self.single, self.single_of, self.waiting_single = None, None, None
        self.hand, self.checking, self.copied = None, False, None  # collecting by hand, pricing on Alt+E, and the clipboard seen last
        self.again = False  # whether price checking goes on after collecting
        self.watched = None  # the copied item whose price is waited for
        orbs = lambda words, size: with_orbs(words, page.icon_folder, page.orbs(), size)
        self.panel, self.choices = PricePanel(self.search_chosen, self.open_chosen, orbs), PriceTags(orbs)
        self.held_down, self.wanted = False, None  # Alt+E: the keys are down; when they were pressed, until they are let go
        self.sight = None  # (when, picture) of the screen when the game was asked for the item
        self.reader = None  # the program that reads pictures of a remnant's list; it stays, so that no Alt+E waits for its start
        self.reading, self.listed = None, False  # the picture whose answer is wanted, and whether the last one had a list
        self.pictures = set()  # those the reader has not answered yet
        self.waiting = False  # whether the panel of the choices is open with nothing in it yet
        self.follows, self.seen, self.looked, self.missed = False, None, 0.0, 0  # the list on the screen, while its prices are shown
        self.drift, self.since, self.stale = 0, 0, False  # pixels it moved since the shown rows were read, and since the picture being read
        self.listing = [], {}, False  # the last list as it was read: rows, rates, whether newer prices come
        self.found, self.looking, self.not_before = {}, None, 0.0  # choice -> (price of a gem, file of its picture); the program that asks
        self.asked_for = []
        self.answers = {}  # text of a searched item -> (when, what was found)
        self.ears = QTimer(page)  # the clipboard, only while collecting or price checking
        self.ears.timeout.connect(self.listen)
        self.upkeep = Upkeep(self)

    def set_key(self):
        """Takes the price check key from the options, at the start and when the settings are saved."""
        self.key, overlay.KEYS = stash_jobs.price_key()
        self.held_down, self.wanted = False, None
        explain(self.page.actions["check"], "Price on " + self.key,
                "While this is on, %s in the game prices the item under the mouse and shows it over the game; with the list of a remnant open it shows "
                "what each choice is worth. For that the app sends the game one Ctrl+C for each press. It is on when the app starts. The key can be changed in the Settings." % self.key)
        self.controls()

    def say(self, text):
        self.message = text
        self.controls()

    def pricing(self):
        """Whether this tab is being priced, by the window or beside it."""
        beside = self.outside
        return bool(self.job and self.job.kind == "price" or beside and beside["kind"] == "price" and (self.page.tab == stash_jobs.ALL or self.page.tab in beside["steps"]))

    def start(self, kind, command):
        if self.job:
            return False
        self.outside = stash_jobs.running()
        if self.outside:
            self.controls()
            return False
        self.board = stash_jobs.Board("the stash window", kind, [self.page.tab])
        self.job, self.progress, self.message = stash_jobs.Job(kind, command), stash_jobs.Progress(), ""
        self.controls()
        return True

    def collect(self):
        """Starts and ends collecting by hand."""
        if self.job or self.outside:
            return
        if self.hand:
            return self.collected()
        if self.page.tab == stash_jobs.ALL:
            return self.say("open the tab to collect first, or a new one with +")
        self.checking, self.again = False, self.checking
        self.hand = stash_hand.Collector(self.page.path, stash_hand.screen())
        self.copied, self.page.stamp, self.page.pinned = stash_hand.clipboard_change(), None, None
        self.say("In the game, with the stash open: press PrintScreen (for the picture), then Ctrl+C on each item.")
        self.ears.start(100)

    def listen(self):
        """What the user copies while collecting, and Alt+E while price checking. One key press is one read of the clipboard."""
        if not (self.hand or self.checking):
            return self.ears.stop()
        self.follow_reading()
        self.follow_look_up()
        if self.single:  # sooner than the page does it
            self.follow_single()
        if self.checking:
            self.look()
            self.follow_list()
        change = stash_hand.clipboard_change()
        if change == self.copied:
            if self.sight and time.time() - self.sight > NOTHING:  # no item under the mouse
                self.sight = None
            elif self.sight and self.reading and not (self.listed or self.waiting) and time.time() - self.sight > SOON:
                self.waiting = True
                self.choices.show_reading()
            return
        if not (self.hand or self.sight):  # copied by the user for something else: not read
            self.copied = change
            return
        content = stash_hand.clipboard()
        if content is None:  # another program holds it: try again
            return
        self.copied = change
        if self.hand:
            said = self.hand.take(content, stash_hand.cursor())
            if said:
                self.say(said)
            return
        self.sight = None
        text = content.replace("\r\n", "\n").strip() if isinstance(content, str) else ""
        if not is_item(text):
            return
        self.note_alt_e("item of class %s" % parse(text)["class"])
        if self.waiting and not self.listed:
            self.waiting = False
            self.choices.hide()
        if parse(text)["class"] in SEARCHED:
            self.reading = None  # it is the item that was asked about, whatever else is on the screen
            self.price_copied(text)
        elif not self.listed:  # an orb may be one of the choices, under the mouse: the list, once read, takes the place of its price
            self.price_copied(text)

    def look(self):
        """Alt+E in the game: once the keys are let go, keeps how the side of the screen with the list of a remnant looks and asks the game
        for the item under the mouse, one time."""
        before, self.held_down = self.held_down, overlay.key_pressed()
        if self.held_down and not before and overlay.game():
            self.wanted = time.time()
            self.panel.hide()  # they may cover the list, and are gone from the screen at the next look
            self.choices.hide()
            self.warm()  # while the keys are still down
            self.follows = False
            return
        if not self.wanted or overlay.key_held():  # with Alt still down it would be another key
            return
        late, self.wanted = time.time() - self.wanted > HELD, None
        box = overlay.game()
        if late or not box:
            return
        picture = overlay.picture((box[0], box[1], min(box[2], round(box[3] * remnants.LEFT)), box[3]))
        self.copied = stash_hand.clipboard_change()  # only what the game answers now
        if picture and overlay.copy():
            self.sight = time.time()
            self.read_choices(picture)  # at once, beside the answer of the game, which drops it for an item with a price

    def warm(self):
        """Starts the reader of pictures, when none is there."""
        if self.reader is None or self.reader.over:
            self.reader = stash_jobs.Job("choices", stash_jobs.remnants_command(), listens=True)
            self.reader.tell("")

    def list_box(self):
        """The part of the screen in which the game draws the list, or None when the game is not in front."""
        box = overlay.game()
        return box and (box[0], box[1], min(box[2], round(box[3] * remnants.LEFT)), box[3])

    def follow_list(self):
        """While the prices are shown: moves them with the list when it is scrolled, and reads it again. Only pictures, nothing is sent."""
        if not self.follows or time.time() - self.looked < FOLLOW:
            return
        box = self.choices.isVisible() and overlay.game()
        if not box:  # another window is in front, or an item was priced
            self.follows = False
            self.choices.hide()
            return
        self.looked = time.time()
        picture = overlay.picture(strip(box))
        if not picture:
            return
        now = shrink(picture)
        if self.seen is None or self.seen.shape != now.shape:
            self.stale = True
        else:
            by, unlike = moved(self.seen, now, box[3])
            self.drift, self.since = self.drift + by, self.since + by
            self.stale = self.stale or bool(by) or unlike > CHANGED
            self.choices.move_to(self.drift, self.choices.lost or unlike > LOST)
        self.seen = now
        if self.stale and not self.reading:
            whole = overlay.picture(self.list_box())
            if whole:
                self.stale = False
                self.read_choices(whole, again=True)

    def read_choices(self, picture, again=False):
        """When the list of a remnant is on it, what each choice is worth is shown beside it. again: to follow a list that is shown."""
        self.warm()
        handle, path = tempfile.mkstemp(suffix=".png")
        with os.fdopen(handle, "wb") as f:
            remnants.part_of(picture).save(f, "PNG", compress_level=1)
        self.pictures.add(path)
        self.reading, self.waiting, self.since = path, False, 0
        if not again:
            self.listed, self.follows, self.seen, self.missed, self.stale = False, False, None, 0, False
            box = overlay.game()
            if box:
                self.choices.place(box)
        self.reader.tell(path)

    def forget(self, path):
        self.pictures.discard(path)
        with contextlib.suppress(OSError):
            os.remove(path)

    def show_list(self, rows, rates, more):
        """Shows a list with what is known of its choices, and asks for what is not: their pictures, and the prices of gems."""
        self.listing = rows, rates, more
        shown, missing = [], []
        for row in rows:
            known = self.found.get(row["name"])
            gem = row["low"] is None and remnants.gem_of(row["name"])
            if known:
                price, picture = known
                row = dict(row, icon=picture, **({"low": price, "high": price} if gem else {}))
            elif time.time() >= self.not_before:
                row = dict(row, gathering=bool(gem))
                missing.append(row["name"])
            shown.append(row)
        self.choices.show_choices(shown, rates, more, self.drift)
        if missing and not self.looking:
            self.upkeep.give_way()
            self.asked_for = missing
            self.looking = stash_jobs.Job("choices", stash_jobs.look_up_command(missing))

    def follow_look_up(self):
        job = self.looking
        if not job:
            return
        news = False
        for event in job.events():
            if event["phase"] == "found":
                self.found[event["name"]], news = (event["value"], event["icon"]), True
            elif event["phase"] == "limit":
                self.not_before, news = time.time() + event["wait"], True
                self.say("waiting %s for the trade site limit" % stash_jobs.clock(event["wait"]))
        if job.over:
            self.looking, news = None, True
            if time.time() >= self.not_before:  # also what it said nothing about: else it would be asked again and again
                for name in self.asked_for:
                    self.found.setdefault(name, (None, None))
            if job.failed:
                self.say("the choices were not looked up: " + job.last_line())
        if news and self.choices.isVisible():
            self.show_list(*self.listing)

    def note_alt_e(self, what):
        """Keeps what the last presses of Alt+E led to, to find out why one showed nothing. No text of the screen or of an item."""
        with contextlib.suppress(store.StoreError, OSError):
            store.put(os.path.join(os.path.dirname(stash_jobs.OPTIONS), "alt_e"), {str(time.time_ns()): what}, keep=50)

    def follow_reading(self):
        job = self.reader
        if not job:
            return
        for event in job.events():
            if event["phase"] != "choices":
                continue
            wanted = event["picture"] == self.reading  # not the answer about an older press, or one about an item
            if not event.get("more"):
                self.forget(event["picture"])
            if not wanted:
                continue
            closed = (self.listed or self.waiting) and not self.choices.isVisible()  # by the user, before the rest came
            if not event.get("more"):
                self.reading = None
            empty, self.waiting = self.waiting, False
            if self.follows:  # the list again, after it moved
                if event.get("rows"):
                    self.missed, self.drift = 0, self.since
                    self.show_list(event["rows"], event["rates"], bool(event.get("more")))
                elif self.missed:  # twice without a list: the game has closed it
                    self.follows = False
                    self.choices.hide()
                else:
                    self.missed, self.stale = 1, True
                continue
            self.note_alt_e("failed: %s" % event["failed"] if event.get("failed") else "%d choices%s" % (len(event["rows"]), ", by then closed" if closed else ""))
            if closed:
                continue
            if event.get("failed"):
                why = "the picture was not read: " + event["failed"]
                self.say(why)
            elif event["rows"]:
                self.listed = self.follows = True
                self.drift = self.since
                self.panel.hide()
                self.show_list(event["rows"], event["rates"], bool(event.get("more")))
                self.say("%d choices of a remnant priced" % len(event["rows"]))
                continue
            else:
                why = "no list of a remnant on the screen"
                self.say(why)
            if empty:  # the panel is open already: it says why it stays empty
                self.choices.show_nothing(why)
        if job.over:
            self.reader = None
            for path in list(self.pictures):
                self.forget(path)
            if self.reading:
                self.reading = None
                self.say("the picture was not read: " + job.last_line())

    def collected(self):
        hand, self.hand, self.page.stamp = self.hand, None, None
        if self.again:  # it was only set aside for the collecting
            self.price_check(quiet=True)
        if not hand.finish():
            return self.say("nothing was copied; the earlier list is back")
        self.say("%d items collected" % len(hand.items))
        if stash_jobs.options()["price_after_collecting"] and self.page.read():
            self.price()

    def import_listings(self):
        """What is in the public tabs, from the trade site."""
        if self.job or self.hand or self.outside:
            return
        account = stash_jobs.settings().get("account")
        if not account:
            account = QInputDialog.getText(self, "Import public tabs", "Your account name, as the site shows it (Name#1234).\nOnly public tabs can be seen.")[0].strip()
            if not account:
                return
            try:
                stash_jobs.save_account(account)
            except (ValueError, OSError) as error:
                return self.say(str(error))
        self.imported = None
        self.start("public", stash_jobs.public_command(account, self.page.base))

    def listings_read(self, job):
        found = self.imported
        if job.failed or not found:
            self.message = "import failed: " + job.last_line()
        elif not found["tabs"]:
            self.message = "the site shows no listing of this account: is a tab public, and is the league right?"
        else:
            if self.page.tab not in found["tabs"]:
                self.page.open_tab(sorted(found["tabs"])[0])
            self.message = stash_jobs.imported_words(found)

    def price(self):
        if self.page.tab == stash_jobs.ALL:
            return self.price_all()
        if not self.page.items:
            return self.say("nothing to price: import or collect a tab first")
        self.start("price", stash_jobs.price_command(self.page.path, stash_jobs.options(), self.page.file))

    def price_all(self):
        """Every tab with items that are not priced yet, together, beside the window: the tabs can be looked at meanwhile."""
        if self.job or self.hand or self.single:
            return
        try:
            stash_run.start("price", by="Price all tabs", base=self.page.base)
        except (ValueError, OSError) as error:
            return self.say(str(error))
        self.message = ""
        self.beside()
        self.controls()

    def beside(self):
        """Follows a job that an agent or Price all tabs started."""
        before, self.outside = self.outside, None if self.job else stash_jobs.running()
        if before and not self.outside:
            state = stash_jobs.last_board()
            self.message = (state.get("says") or "it ended without a message") if state.get("id") == before["id"] else ""
            self.page.fill_tabs()
            self.page.stamp = None
            self.upkeep.ended(state if state.get("id") == before["id"] else {})
        return bool(before or self.outside)

    def refresh(self):
        self.start("import", stash_jobs.import_command())

    def get_estimates(self):
        self.start("estimates", stash_jobs.estimates_command())

    def ask(self):
        """sell_plan for the kept item: it loads Path of Building and waits for the limits of the trade site."""
        item = self.page.current()
        if not item or self.job:
            return
        handle, name = tempfile.mkstemp(suffix=".txt")
        with os.fdopen(handle, "w", encoding="utf-8") as f:
            f.write(item["text"])
        command = ["poe2.crafting.sell_plan", name, "--max-cost", "%g" % stash_jobs.options()["max_cost"]]
        self.asking = item["text"], name
        if not self.start("plan", command + (["--price", "%g" % item["worth"]] if item["worth"] else [])):
            os.remove(name)

    def stop(self):
        if self.job:
            self.job.stop()
            reading, models = self.job.kind == "public", self.job.kind == "estimates"
            self.job, self.message = None, ("stopped; what was read is kept, the next import reads the rest first" if reading
                                            else "stopped; the price models are not ready, get them again" if models
                                            else "stopped; what was priced is kept, pricing goes on from there")
            self.board.end(True, "stopped in the window; " + ("what was read is kept" if reading else "the price models are not ready" if models else "what was priced is kept"))
            self.page.stamp = None
            self.controls()
        elif self.outside:
            self.upkeep.stopped()
            stash_jobs.ask_to_stop()

    def follow(self):
        self.follow_single()
        job = self.job
        if not job:
            if self.beside():
                self.controls()
            return
        if self.board.asked_to_stop():
            return self.stop()
        self.board.post(done=self.progress.done, total=self.progress.total, words=self.progress.words())
        for event in job.events():
            if event["phase"] == "imported":
                self.imported = event
            elif event["phase"] == "saved":
                self.page.fill_tabs()  # a tab may be new
            else:
                self.progress.take(event)
        if job.over:
            self.job = None
            self.finished(job)
            self.board.end(job.failed, self.message)
        self.controls()

    def finished(self, job):
        self.page.stamp = None  # read the files again, also to settle items left as "working"
        if job.kind == "price" and not job.failed and self.page.read():
            stash_jobs.snapshot(self.page.wealth_file, self.page.tab, stash_tab.selling(self.page.items))
        if job.kind == "price":
            self.message = "pricing failed: " + job.last_line() if job.failed else "all items are done"
        elif job.kind == "public":
            self.page.fill_tabs()
            self.listings_read(job)
        elif job.kind == "import":
            self.message = "import failed: " + job.last_line() if job.failed else "character imported"
            self.page.dialog = dialogs.text_dialog(self.page.window(), "Import character", job.text)
        elif job.kind == "estimates":
            self.message = ("no price models: " if job.failed else "") + job.last_line()
        else:
            text, name = self.asking
            os.remove(name)
            self.page.plans[text] = "No plan: " + job.last_line() if job.failed else job.text
            self.message = "crafting plan ready" if not job.failed else "no plan"
            self.page.opened = True
            self.page.tell()

    def controls(self):
        """Which buttons can be pressed now, and what the progress says."""
        job, runs = self.job, bool(self.job or self.outside)
        for name in ("price", "all", "import"):
            self.page.actions[name].setEnabled(not runs and not self.hand)
        self.page.actions["collect"].setEnabled(not runs)
        self.page.actions["collect"].setText("Done collecting" if self.hand else "Collect a tab")
        self.page.actions["check"].setEnabled(not self.hand)
        self.page.actions["check"].setText(("Stop price on " if self.checking else "Price on ") + self.key)
        self.page.actions["stop"].setEnabled(runs)
        done = total_ = 0
        if job:
            done, total_ = self.progress.done, self.progress.total
            words = self.progress.words() if job.kind in ("price", "public", "estimates") else {"import": "importing the character", "plan": "planning, the trade site is asked slowly"}[
                job.kind] + " | " + stash_jobs.clock(time.time() - self.progress.began)
        elif self.outside and not self.single:
            done, total_ = self.outside["done"], self.outside["total"]
            words = "%s: %s" % (self.outside["by"], stash_jobs.board_words(self.outside))
        elif self.hand or self.single:
            words = self.message
        else:
            priced = sum(i.get("state", "done") == "done" for i in self.page.items)
            words = " | ".join(filter(None, ["%d of %d priced" % (priced, len(self.page.items)) if self.page.items else "", self.message]))
        self.page.bar.show_progress(words, done, total_)
        self.page.told(words, done, total_, runs)
        self.page.planning()

    # -- one item
    def open_page(self, chosen=None):
        item = self.page.current()
        if item:
            try:
                webbrowser.open(one.link(Market(), parse(item["text"]), chosen))
            except (MarketError, OSError) as error:
                self.say(str(error))

    def choose_mods(self):
        item = self.page.current()
        if not item:
            return
        try:
            choices = one.choices(Market(), parse(item["text"]))
        except (MarketError, OSError) as error:
            return self.say(str(error))
        if not choices:
            return self.say("the trade site cannot search for any modifier of this item")
        self.page.dialog = dialogs.mods_dialog(self.page.window(), item["title"], choices, lambda chosen: self.price_one(item, chosen), self.open_page)

    def search_again(self):
        item = self.page.current()
        if item:
            self.price_one(item)

    def price_one(self, item, chosen=None, fresh=True, over=False):
        """item: one of the tab, or what was copied ({"text"} is enough). One search at a time; the last one asked waits.
        fresh=False: a price that was searched in the last hours will do.
        over: asked over the game, so the answer is shown there and the page stays as the user left it."""
        self.upkeep.give_way()
        if self.single:
            self.waiting_single = item, chosen, fresh, over
            return
        files = []
        for content in (item["text"], None if chosen is None else json.dumps(chosen)):
            if content is None:
                files.append(None)
                continue
            handle, name = tempfile.mkstemp(suffix=".txt")
            with os.fdopen(handle, "w", encoding="utf-8") as f:
                f.write(content)
            files.append(name)
        inside = next((i["home"][2] for i in self.page.items if i["text"] == item["text"]), None)  # the file its price is written in
        self.single = stash_jobs.Job("one", stash_jobs.one_command(files[0], files[1], inside, fresh))
        self.single_of = inside, [f for f in files if f], item["text"], over
        self.say("searching the trade site for %s" % item.get("title", "the copied item"))

    def follow_single(self):
        job = self.single
        if not job:
            return
        inside, files, asked, over = self.single_of
        for event in job.events():
            if event["phase"] == "limit":
                self.message = "waiting %s for the trade site limit" % stash_jobs.clock(event["wait"])
                if asked == self.watched:
                    self.panel.searching(self.message.capitalize())
            elif event["phase"] == "result":
                entry = event["item"]
                self.answers[asked] = time.time(), entry
                if inside:
                    self.page.read()
                    self.page.stamp = self.page.saved()
                else:
                    stash_jobs.learn([entry], self.page.rates)
                if not over:  # show it, also when it was only copied and not the one in the panel
                    self.page.checked = None if inside else entry
                    self.page.pinned = next((i for i in self.page.items if i["text"] == asked), self.page.pinned) if inside else None
                    self.page.opened = True
                self.message = "%s: %s" % (entry["title"], money(entry["worth"], self.page.rates) if entry["worth"] is not None else "no price")
                if asked == self.watched:
                    self.show_over(entry)
                self.page.choose(self.page.group)
        if job.over:
            self.single = None
            if job.failed:
                self.message = "no price: " + job.last_line()
                if asked == self.watched:
                    self.panel.say(html.escape(self.message))
            for name in files:
                os.remove(name)
            if self.waiting_single:
                waiting, self.waiting_single = self.waiting_single, None
                self.price_one(*waiting)
        self.controls()

    def price_copied(self, text):
        """The item under the mouse at Alt+E: the answer of a moment ago is shown again, else it is searched once."""
        self.choices.hide()
        same = text == self.panel.item_text
        if same:
            self.panel.open()  # as it was left, with its ticks
        else:
            self.panel.show_item(text, self.choices_of(text))
        known = self.answers.get(text)
        if known and time.time() - known[0] < KEPT:
            self.watched = None
            if not same:
                self.panel.show_price(known[1], self.page.rates)
            return
        entry, sure = (None, False) if same else self.glance(text)
        if entry:
            self.panel.show_price(entry, entry.get("rates") or self.page.rates, None if sure else "From before or from similar items. Searching...")
        if sure:
            self.watched, self.answers[text] = None, (time.time(), entry)
            self.message = "%s: %s" % (entry["title"], money(entry["worth"], self.page.rates))
            return self.controls()
        self.watched = text
        running = self.single and self.single_of[2] == text
        if not (running or self.waiting_single and self.waiting_single[0]["text"] == text):
            self.panel.searching("Searching..." if not entry else "From before or from similar items. Searching...")
            self.price_one({"text": text}, fresh=False, over=True)

    def glance(self, text):
        """What is known of an item without a request."""
        try:
            return one.glance(text, stash_jobs.options()["min_sell"])
        except (MarketError, OSError):
            return None, False

    def show_over(self, entry):
        """The price of a price checked item, in the panel over the game."""
        self.panel.show_price(entry, entry.get("rates") or self.page.rates)  # a tab keeps the rates of its own day
        self.watched = None

    def choices_of(self, text):
        """What the item can be searched by; nothing when the trade site does not answer."""
        try:
            return one.choices(Market(), parse(text))
        except (MarketError, OSError):
            return []

    def search_chosen(self, text, chosen):
        if not chosen and parse(text)["rarity"] != "Unique":
            return self.panel.say("Tick at least one modifier.")
        self.watched, self.panel.meanwhile = text, None  # what was known is not about these modifiers
        self.panel.searching("Searching the trade site...")
        self.price_one({"text": text}, chosen or None, over=True)

    def open_chosen(self, text, chosen):
        try:
            webbrowser.open(one.link(Market(), parse(text), chosen or None))
        except (MarketError, OSError) as error:
            self.panel.say(html.escape(str(error)))

    def price_check(self, quiet=False):
        """Switches it: while on, as it is from the start of the app, Alt+E in the game prices the item under the mouse, or the list of a remnant."""
        if self.hand:
            return
        self.checking, self.wanted, self.sight = not self.checking, None, None
        if self.checking:
            self.copied = stash_hand.clipboard_change()  # not what was copied before
            self.ears.start(TICK)
        if not self.checking:
            self.watched = None
            self.panel.hide()
            self.choices.hide()
        self.controls() if quiet else self.say("hover an item in the game and press %s: its price is shown there" % self.key if self.checking else "price on %s is off" % self.key)

    def close(self):
        self.ears.stop()
        self.upkeep.close()
        self.panel.hide()
        self.choices.hide()
        if self.reader:
            self.reader.stop()
        if self.looking:
            self.looking.stop()
        for path in list(self.pictures):
            self.forget(path)
        if self.hand:
            self.hand.finish()
        if self.single:
            self.single.stop()
        if self.job:
            self.job.stop()
            self.board.end(True, "the window was closed; what was done is kept")

    def busy(self):
        """Whether what runs keeps the tab open. An import of the public tabs does not: its items can be looked at as they come."""
        return bool(self.job and self.job.kind != "public" or self.hand or self.single)

    def free(self):
        """Whether another job can start."""
        return not (self.job or self.outside)

    def writes(self, name):
        """Whether a job that runs now writes into this tab."""
        if self.job and self.job.kind == "public" or self.outside and self.outside.get("kind") == "import":
            return name.startswith("public ")
        return bool(self.busy() and name == self.page.tab or self.outside and name in self.outside.get("steps", []))
