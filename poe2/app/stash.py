"""The stash page: a tab with the price on every item, and everything known about the one under the mouse.

Nothing is sent to the game. Collecting a tab: you press PrintScreen once with the stash open (for the picture) and Ctrl+C on each
item; this only reads the clipboard and where the mouse is.
Keys: Ctrl+F search (Enter: in all tabs), arrows the next item, Ctrl+Tab the next tab, Escape lets go of the search and the item.
"""
import html, json, os, tempfile, time, webbrowser

from PyQt6.QtCore import QEvent, QPoint, QRect, QSize, Qt, QTimer
from PyQt6.QtGui import QColor, QCursor, QGuiApplication, QIcon, QKeySequence, QPainter, QPen, QShortcut
from PyQt6.QtWidgets import (QHBoxLayout, QInputDialog, QLineEdit, QMenu, QSizePolicy, QStackedWidget, QTabBar, QTreeWidget, QTreeWidgetItem, QVBoxLayout,
                             QWidget)

from poe2.app import dialogs
from poe2.app.card import Card
from poe2.app.look import BAD, GOLD, GOOD, Bar, button, explain, icon, label, menu_head, pixmap, with_orbs
from poe2.items import affixes, one, stash_hand, stash_icons, stash_jobs, stash_run, stash_tab
from poe2.items.items import bare, is_item, parse
from poe2.items.stash_grid import picture_beside
from poe2.items.stash_paint import COLOURS, MUTED, RARITY, TEXT, box_of, item_at, paint, tab_picture
from poe2.items.stash_tab import GROUPS, LEGEND, SAYS, details, in_group, listed_price, load, matches, money, total, unsure
from poe2.items.triage import DETAILS
from poe2.trade.market import Market, MarketError

GROUP_HELP = {"All": "Every item of the tab.", "Craft first": "Worth more after a cheap improvement: point at one for the steps.",
              "Sell": "Worth listing as it is.", "Not known yet": "No reliable price, or a base for crafting: check these by hand.",
              "For you": "Better than what your character wears.", "Salvage": "Worth more as salvage than on the trade site.",
              "Disenchant": "Worth more disenchanted than on the trade site.", "Little value": "Not worth listing.", "Not done": "Still waiting for a price."}
QUICK = (("craft", "Check whether crafting first pays", "While pricing, also looks for a cheap improvement that makes an item sell for more. Slower."),
         ("price_after_collecting", "Price right after collecting", "Starts pricing as soon as you press Done collecting."),
         ("reuse_history", "Use learned prices", "Items like ones searched or sold before take that price, so the trade site is asked less."))
COLUMNS = (("price", "Price", 110), ("listed", "Listed for", 100), ("item", "Item", 300), ("tab", "Tab", 90), ("class", "Class", 130), ("verdict", "What to do", 190))


class TabView(QWidget):
    """The picture of the tab. Places are counted in screen pixels, so that it is sharp on a scaled screen."""

    def __init__(self, page):
        super().__init__()
        self.page, self.scale, self.at, self.made, self.size_made = page, None, (0, 0), None, None
        self.setMouseTracking(True)
        self.setFocusPolicy(Qt.FocusPolicy.StrongFocus)
        self.setMinimumSize(360, 360)

    def stale(self):
        self.size_made = None
        self.update()

    def paintEvent(self, _):
        page, ratio = self.page, self.devicePixelRatioF()
        size = round(self.width() * ratio), round(self.height() * ratio)
        pen = QPainter(self)
        if page.picture is None:
            return
        if self.size_made != size:
            view, self.scale, self.at = paint(page.picture, page.grid, page.items, page.rates, size, page.shown, page.pinned, [e[2] for e in page.left], page.orbs())
            self.made, self.size_made = pixmap(view, ratio), size
            QTimer.singleShot(0, page.place)  # the items may lie elsewhere now
        pen.drawPixmap(0, 0, self.made)
        if page.over:
            left, top, right, bottom = (v / ratio for v in box_of(page.over, page.grid, self.scale, self.at))
            pen.setPen(QPen(QColor("#ffffff"), 2))
            pen.drawRect(QRect(round(left), round(top), round(right - left), round(bottom - top)))
        if not page.items:
            pen.fillRect(self.rect(), QColor(10, 11, 13, 190))
            pen.setPen(QColor(TEXT))
            pen.drawText(self.rect(), int(Qt.AlignmentFlag.AlignCenter), "This tab is empty.\n\nImport public tabs: reads what you list on the trade site, nothing to copy.\n"
                         "Collect a tab: for any other tab, you press Ctrl+C on each item in the game.")

    def item(self, place):
        """The shown item at this place of the widget."""
        ratio = self.devicePixelRatioF()
        found = item_at(self.page.items, self.page.grid, self.scale, self.at, place.x() * ratio, place.y() * ratio) if self.scale else None
        return found if found and self.page.shown(found) else None

    def mouseMoveEvent(self, event):
        self.page.look(self.item(event.position()))

    def leaveEvent(self, _):
        self.page.look(None)

    def mousePressEvent(self, event):
        if event.button() == Qt.MouseButton.LeftButton:
            item = self.item(event.position())
            self.page.checked = None
            self.page.keep(None if item is self.page.pinned and self.page.opened else item)

    def contextMenuEvent(self, event):
        self.page.context(self.item(event.pos()), event.globalPos())

    def wheelEvent(self, event):
        slide = self.page.words.verticalScrollBar()
        slide.setValue(slide.value() - event.angleDelta().y())

    def keyPressEvent(self, event):
        step = {Qt.Key.Key_Left: (0, -1), Qt.Key.Key_Right: (0, 1), Qt.Key.Key_Up: (-1, 0), Qt.Key.Key_Down: (1, 0)}.get(event.key())
        if step:
            self.page.step(step)
        else:
            super().keyPressEvent(event)


class StashPage(QWidget):
    def __init__(self, path, image=None, details_file=DETAILS, told=None):
        """told(words, done, total, busy): what runs, for the rest of the window."""
        super().__init__()
        self.setObjectName("page")
        self.path, self.given, self.file, self.told = path, image, details_file, told or (lambda *_: None)
        self.items, self.rates, self.notes, self.left, self.picture, self.grid = [], {}, [], [], None, None
        self.group, self.over, self.pinned, self.checked = "All", None, None, None  # checked: priced, but in no tab
        self.opened = False  # whether the card of the pinned item stays open; after a right click it does not
        self.stamp, self.job, self.progress, self.board, self.outside = None, None, None, None, None  # outside: a job of stash_run beside the window
        self.message, self.plans, self.asking, self.written, self.imported = "", {}, None, None, None
        self.base, self.tab, self.files = path, "Tab 1", (path, details_file)  # the tab of the command line, and the file of its prices
        self.wealth_file = os.path.join(os.path.dirname(path), "wealth.json")
        self.single, self.single_of, self.waiting_single, self.checking = None, None, None, False
        self.icon_folder, self.icons = os.path.join(os.path.dirname(path), "icons"), {}
        self.listing, self.sorted_by = False, ("price", True)
        self.hand, self.copied = None, None  # collecting by hand, and the clipboard seen last
        self.changed = lambda: None  # called when the items were read again
        self.dialog = None
        self.build()
        self.fill_tabs()
        self.ears = QTimer(self)  # the clipboard, only while collecting or price checking
        self.ears.timeout.connect(self.listen)
        self.clock = QTimer(self)
        self.clock.timeout.connect(self.watch)
        self.clock.start(500)
        self.watch()
        if self.tab not in self.names():  # the first tab was taken away
            self.open_tab(self.names()[1])

    # -- what is on the page
    def build(self):
        everything = QVBoxLayout(self)
        everything.setContentsMargins(0, 0, 0, 0)
        everything.setSpacing(0)
        bar = QWidget()
        bar.setObjectName("bar")
        row = QHBoxLayout(bar)
        row.setContentsMargins(10, 8, 10, 8)
        row.setSpacing(6)
        self.actions = {}
        for name, text, glyph, main, command, help in (
                ("import", "Import public tabs", "import", False, self.import_listings, "Reads the items and prices of your public tabs from the trade site. Nothing to copy; takes minutes, because the site allows few requests."),
                ("collect", "Collect a tab", "collect", False, self.collect, "For a tab that is not public: press PrintScreen in the game with the stash open, then Ctrl+C on each item. Press the button again when done."),
                ("price", "Price this tab", "price", True, self.price, "Looks up every item of the open tab on the trade site, one after the other. What was priced is kept when you stop."),
                ("all", "Price all tabs", "all", False, self.price_all, "Prices what has no price yet in every tab, the most promising items first. You can look through the tabs meanwhile."),
                ("check", "Price on Ctrl+C", "copy", False, self.price_check, "While this is on, every item you copy in the game with Ctrl+C is priced and shown here, also one that is in no tab."),
                ("stop", "Stop", "stop", False, self.stop, "Ends what runs now. Everything done so far is kept.")):
            self.actions[name] = button(text, glyph, help, command, main)
            row.addWidget(self.actions[name])
        self.bar = Bar()
        row.addWidget(self.bar, 1)
        everything.addWidget(bar)

        chips = QWidget()
        chips.setObjectName("bar")
        row = QHBoxLayout(chips)
        row.setContentsMargins(10, 0, 10, 8)
        row.setSpacing(5)
        self.chips = {}
        for name, kinds in GROUPS:
            chip = button(name, None, GROUP_HELP[name], lambda name=name: self.choose(name))
            chip.setProperty("chip", "true")
            chip.setCheckable(True)
            self.chips[name] = chip
            row.addWidget(chip)
        row.addStretch(1)
        self.find = QLineEdit()
        self.find.setPlaceholderText("Search")
        self.find.addAction(icon("show", MUTED), QLineEdit.ActionPosition.LeadingPosition)
        self.find.setClearButtonEnabled(True)
        self.find.setMinimumWidth(110)
        self.find.setMaximumWidth(260)
        self.find.textChanged.connect(lambda _: self.redraw())
        self.find.returnPressed.connect(lambda: self.find.text().strip() and self.open_tab(stash_jobs.ALL))
        explain(self.find, "Search", "Shows only items with these words in the name, class or modifiers. Enter searches in all tabs.", "Ctrl+F")
        self.shape = button("List", "list", "Switches between the picture of the tab and a list that can be sorted.", self.toggle_list)
        row.addWidget(self.find, 3)
        row.addWidget(self.shape)
        row.addWidget(button("", "help", "What the colours and marks on the items mean.", self.legend))
        everything.addWidget(chips)

        below = QHBoxLayout()
        below.setSpacing(0)
        everything.addLayout(below, 1)
        left = QVBoxLayout()
        left.setContentsMargins(10, 8, 10, 10)
        left.setSpacing(0)
        below.addLayout(left, 1)
        strip = QHBoxLayout()
        self.strip = QTabBar()
        self.strip.setExpanding(False)
        self.strip.setDrawBase(False)
        self.strip.setUsesScrollButtons(True)
        self.strip.setFocusPolicy(Qt.FocusPolicy.NoFocus)
        self.strip.setMovable(True)
        self.strip.tabMoved.connect(self.moved)
        self.strip.setContextMenuPolicy(Qt.ContextMenuPolicy.CustomContextMenu)
        self.strip.customContextMenuRequested.connect(lambda place: self.tab_menu(self.strip.tabData(self.strip.tabAt(place))).popup(self.strip.mapToGlobal(place)))
        self.strip.currentChanged.connect(lambda n: n >= 0 and self.strip.tabData(n) != self.tab and self.open_tab(self.strip.tabData(n)))
        self.new = button("", "add", "Makes an empty tab to collect items in.", self.new_tab)
        self.sum = label("")
        self.sum.setStyleSheet("color: %s" % GOLD)
        self.sum.setAlignment(Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)
        self.sum.setSizePolicy(QSizePolicy.Policy.Ignored, QSizePolicy.Policy.Preferred)  # cut off before the window has to grow
        strip.addWidget(self.strip)
        strip.addWidget(self.new)
        strip.addWidget(self.sum, 1)
        left.addLayout(strip)
        self.views = QStackedWidget()
        self.canvas = TabView(self)
        self.rows = QTreeWidget()
        self.rows.setRootIsDecorated(False)
        self.rows.setUniformRowHeights(True)
        self.rows.setAlternatingRowColors(True)
        self.rows.setIconSize(QSize(17, 17))
        self.rows.setHeaderLabels([title for _, title, _ in COLUMNS])
        for n, (_, _, width) in enumerate(COLUMNS):
            self.rows.setColumnWidth(n, width)
        self.rows.header().setSectionsClickable(True)
        self.rows.header().setSortIndicatorShown(True)
        self.rows.header().sectionClicked.connect(lambda n: self.sort_by(COLUMNS[n][0]))
        self.rows.itemSelectionChanged.connect(self.picked)
        self.rows.setMouseTracking(True)
        self.rows.itemEntered.connect(lambda line, _: self.look(self.items[line.data(0, Qt.ItemDataRole.UserRole)]))
        self.rows.viewportEntered.connect(lambda: self.look(None))
        self.rows.viewport().installEventFilter(self)
        self.rows.verticalScrollBar().valueChanged.connect(lambda _: self.place())
        self.rows.itemDoubleClicked.connect(lambda *_: self.show_in_tab())
        self.rows.setContextMenuPolicy(Qt.ContextMenuPolicy.CustomContextMenu)
        self.rows.customContextMenuRequested.connect(self.context_row)
        self.views.addWidget(self.canvas)
        self.views.addWidget(self.rows)
        left.addWidget(self.views, 1)

        self.tiers = 0, {}  # when the file was written, {text of an item: the item as the site sent it}
        self.card = Card(self, (
            (("again", "Search", "again", False, "Asks the trade site for the price of this item again.", self.search_again),
              ("mods", "Compare by", "filter", False, "Choose which modifiers and lowest rolls a similar item must have, then search with those.", self.choose_mods),
              ("page", "Open", "web", False, "Opens the search for similar items on the trade site, in your browser.", self.open_page),
              ("note", "Copy", "copy", False, "Copies the price as a note such as \"~price 2 chaos\", to paste as the price of the item in the game.", self.copy_note)),
            (("listed", "Listed", "listed", False, "Records the price you listed it for. The app then says when it is far off.", lambda: self.note("listed")),
              ("sold", "Sold", "sold", False, "Records what it sold for. Prices of similar items are learned from your sales.", lambda: self.note("sold")),
              ("withdrawn", "Withdrawn", "withdrawn", False, "Records that you took it off sale without selling it.", lambda: self.note("withdrawn")),
              ("undo", "Undo", "undo", False, "Takes back what you recorded for this item.", lambda: self.note("undo"))),
            (("plan", "Plan crafting", "craft", True, "Works out whether a cheap improvement pays, with steps, costs and when to stop. Takes a minute or more.", self.ask),)), self.let_go_item)
        self.words, self.tools = self.card.words, self.card.tools
        for keys, command in (("Ctrl+F", self.to_search), ("Escape", self.let_go), ("Ctrl+Tab", lambda: self.next_tab(1)), ("Ctrl+Shift+Tab", lambda: self.next_tab(-1))):
            QShortcut(QKeySequence(keys), self, command, context=Qt.ShortcutContext.WidgetWithChildrenShortcut)

    def eventFilter(self, watched, event):
        if event.type() == QEvent.Type.Leave:
            self.look(None)
        return False

    def resizeEvent(self, event):
        super().resizeEvent(event)
        self.look(None)
        QTimer.singleShot(0, self.place)

    # -- what is on disk
    def homes(self):
        """[(name, scan file, file of its prices)] of the tabs that are shown: the open one or all."""
        if self.tab != stash_jobs.ALL:
            return [(self.tab, self.path, self.file)]
        return [(name, path, prices or self.files[1]) for name, (path, prices) in stash_jobs.tabs(self.base).items()]

    def saved(self):
        files = [p for _, path, prices in self.homes() for p in (path, prices, picture_beside(path))] + [stash_jobs.sales.FILE]  # an agent marks sales too
        return [os.path.getmtime(p) if os.path.exists(p) else 0 for p in files]

    def read(self):
        try:
            items, rates, notes, left = [], {}, [], []
            for home in self.homes():
                inside, known, said = load(*home[1:])
                items += [dict(item, home=home) for item in inside]
                rates, notes = rates if rates.get("divine") else known, notes + said
                left += [entry + (home[1],) for entry in stash_tab.gone(home[1])]
            if self.tab == stash_jobs.ALL:
                notes = []  # the list says it for each item
                picture, grid = self.picture, self.grid
            else:
                picture, grid = tab_picture(self.path, items, self.given)
            stash_jobs.learn(items, rates)
        except (OSError, ValueError, KeyError) as error:
            self.notes = ["cannot read the scan: %s" % error]
            return False
        if not self.pricing():  # left behind by a pricing that was stopped
            for item in items:
                item["state"] = "waiting" if item["state"] == "working" else item["state"]
        if self.checked:
            stash_jobs.learn([self.checked], rates)
        same = lambda old: next((i for i in items if old and (i["cell"], i["text"], i["home"][0]) == (old["cell"], old["text"], old.get("home", ("",))[0])), None)
        self.items, self.rates, self.notes, self.left, self.picture, self.grid = items, rates, notes, sorted(left), picture, grid
        self.pinned, self.over = same(self.pinned), same(self.over)
        return True

    def watch(self):
        """Reads the files again when a scan or a price job has written them, and follows the running job."""
        now = self.saved()
        if now != self.stamp and time.time() - max(now) > 0.5:
            if self.read():
                self.stamp = now
            self.choose(self.group)
            self.changed()
        self.follow()

    # -- jobs
    def say(self, text):
        self.message = text
        self.controls()

    def pricing(self):
        """Whether this tab is being priced, by the window or beside it."""
        beside = self.outside
        return bool(self.job and self.job.kind == "price" or beside and beside["kind"] == "price" and (self.tab == stash_jobs.ALL or self.tab in beside["steps"]))

    def start(self, kind, command):
        if self.job:
            return False
        self.outside = stash_jobs.running()
        if self.outside:
            self.controls()
            return False
        self.board = stash_jobs.Board("the stash window", kind, [self.tab])
        self.job, self.progress, self.message = stash_jobs.Job(kind, command), stash_jobs.Progress(), ""
        self.controls()
        return True

    def collect(self):
        """Starts and ends collecting by hand."""
        if self.job or self.outside:
            return
        if self.hand:
            return self.collected()
        if self.tab == stash_jobs.ALL:
            return self.say("open the tab to collect first, or a new one with +")
        self.checking = False
        self.hand = stash_hand.Collector(self.path, stash_hand.screen())
        self.copied, self.stamp, self.pinned = stash_hand.clipboard_change(), None, None
        self.say("In the game, with the stash open: press PrintScreen (for the picture), then Ctrl+C on each item.")
        self.ears.start(100)

    def listen(self):
        """One change of the clipboard is one key press of the user; it is read once."""
        if not (self.hand or self.checking):
            return self.ears.stop()
        change = stash_hand.clipboard_change()
        if change == self.copied:
            return
        content = stash_hand.clipboard()
        if content is None:  # another program holds it: try again
            return
        self.copied = change
        if self.hand:
            said = self.hand.take(content, stash_hand.cursor())
            if said:
                self.say(said)
        elif isinstance(content, str) and is_item(content.replace("\r\n", "\n").strip()):
            self.price_one({"text": content.replace("\r\n", "\n").strip()})

    def collected(self):
        hand, self.hand, self.stamp = self.hand, None, None
        if not hand.finish():
            return self.say("nothing was copied; the earlier list is back")
        self.say("%d items collected" % len(hand.items))
        if stash_jobs.options()["price_after_collecting"] and self.read():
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
        self.start("public", stash_jobs.public_command(account, self.base))

    def listings_read(self, job):
        found = self.imported
        if job.failed or not found:
            self.message = "import failed: " + job.last_line()
        elif not found["tabs"]:
            self.message = "the site shows no listing of this account: is a tab public, and is the league right?"
        else:
            if self.tab not in found["tabs"]:
                self.open_tab(sorted(found["tabs"])[0])
            self.message = stash_jobs.imported_words(found)

    def price(self):
        if self.tab == stash_jobs.ALL:
            return self.price_all()
        if not self.items:
            return self.say("nothing to price: import or collect a tab first")
        self.start("price", stash_jobs.price_command(self.path, stash_jobs.options(), self.file))

    def price_all(self):
        """Every tab with items that are not priced yet, together, beside the window: the tabs can be looked at meanwhile."""
        if self.job or self.hand or self.single:
            return
        try:
            stash_run.start("price", by="Price all tabs", base=self.base)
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
            self.fill_tabs()
            self.stamp = None
        return bool(before or self.outside)

    def refresh(self):
        self.start("import", stash_jobs.import_command())

    def get_estimates(self):
        self.start("estimates", stash_jobs.estimates_command())

    def ask(self):
        """sell_plan for the kept item: it loads Path of Building and waits for the limits of the trade site."""
        item = self.current()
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
            self.stamp = None
            self.controls()
        elif self.outside:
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
                self.fill_tabs()  # a tab may be new
            else:
                self.progress.take(event)
        if job.over:
            self.job = None
            self.finished(job)
            self.board.end(job.failed, self.message)
        self.controls()

    def finished(self, job):
        self.stamp = None  # read the files again, also to settle items left as "working"
        if job.kind == "price" and not job.failed and self.read():
            stash_jobs.snapshot(self.wealth_file, self.tab, stash_tab.selling(self.items))
        if job.kind == "price":
            self.message = "pricing failed: " + job.last_line() if job.failed else "all items are done"
        elif job.kind == "public":
            self.fill_tabs()
            self.listings_read(job)
        elif job.kind == "import":
            self.message = "import failed: " + job.last_line() if job.failed else "character imported"
            self.dialog = dialogs.text_dialog(self.window(), "Import character", job.text)
        elif job.kind == "estimates":
            self.message = ("no price models: " if job.failed else "") + job.last_line()
        else:
            text, name = self.asking
            os.remove(name)
            self.plans[text] = "No plan: " + job.last_line() if job.failed else job.text
            self.message = "crafting plan ready" if not job.failed else "no plan"
            self.opened = True
            self.tell()

    def controls(self):
        """Which buttons can be pressed now, and what the progress says."""
        job, runs = self.job, bool(self.job or self.outside)
        for name in ("price", "all", "import"):
            self.actions[name].setEnabled(not runs and not self.hand)
        self.actions["collect"].setEnabled(not runs)
        self.actions["collect"].setText("Done collecting" if self.hand else "Collect a tab")
        self.actions["check"].setEnabled(not self.hand)
        self.actions["check"].setText("Stop price on Ctrl+C" if self.checking else "Price on Ctrl+C")
        self.actions["stop"].setEnabled(runs)
        done = total_ = 0
        if job:
            done, total_ = self.progress.done, self.progress.total
            words = self.progress.words() if job.kind in ("price", "public", "estimates") else {"import": "importing the character", "plan": "planning, the trade site is asked slowly"}[
                job.kind] + " | " + stash_jobs.clock(time.time() - self.progress.began)
        elif self.outside and not self.single:
            done, total_ = self.outside["done"], self.outside["total"]
            words = "%s: %s" % (self.outside["by"], stash_jobs.board_words(self.outside))
        elif self.hand or self.checking or self.single:
            words = self.message
        else:
            priced = sum(i.get("state", "done") == "done" for i in self.items)
            words = " | ".join(filter(None, ["%d of %d priced" % (priced, len(self.items)) if self.items else "", self.message]))
        self.bar.show_progress(words, done, total_)
        self.told(words, done, total_, runs)
        self.planning()

    # -- sales
    def note(self, state, item=None, leaves=False):
        item = item or self.current()
        if not item:
            return
        if state not in ("listed", "sold"):
            return self.marked(item, state)
        suggested = (item.get("mark") or {}).get("asked") or item["worth"]
        self.dialog = dialogs.price_dialog(self.window(), "%s for" % state.title(), item["title"], suggested, self.rates,
                                           lambda price: self.marked(item, state, price) and leaves and self.gone(item, "sold"))

    def marked(self, item, state, price=None, rates=None):
        try:
            stash_jobs.mark(rates or self.rates, item, state, price)
        except ValueError as error:
            self.say(str(error))
            return False
        self.reread("%s: %s" % (item["title"], "mark removed" if state == "undo" else "marked " + state))
        return True

    def gone(self, item, how):
        if stash_tab.take_out(item["home"][1], item["cell"], how):
            self.pinned = self.over = None
            self.reread("%s: %s, off the tab" % (item["title"], how))

    def bring_back(self):
        if not self.left:
            return
        _, how, cell, path = self.left[-1]
        if not stash_tab.bring_back(path):
            return
        self.reread("brought back")
        item = next((i for i in self.items if tuple(i["cell"][:2]) == cell[:2] and i["home"][1] == path), None)
        if how == "sold" and item and item.get("mark"):  # it was not sold after all
            self.marked(item, "undo")

    def reread(self, message=""):
        self.read()
        self.stamp, self.message = self.saved(), message
        self.choose(self.group)
        self.changed()

    # -- the menu of the right mouse button
    def context(self, item, place):
        if item:
            self.checked = self.over = None
            self.keep(item, opened=False)  # the menu is beside it
        self.menu_for(item).popup(place)

    def menu_for(self, item):
        """Of an item: its price, what happened to it, where it goes. Of an empty place: the tab and the pricing options."""
        menu = self.menu = QMenu(self)
        menu.setToolTipsVisible(True)

        def add(into, text, glyph, help, command, possible=True):
            action = into.addAction(icon(glyph), text)
            action.triggered.connect(lambda _=False: command())
            action.setEnabled(bool(possible))
            action.setStatusTip(help)
            action.setToolTip(help)
            return action

        if self.hand:  # the list is being written
            menu_head(menu, "Press Done collecting first", "quiet")
            return menu
        if item:
            worth = with_orbs(money(item["worth"], self.rates) + ("?" if unsure(item) else ""), self.icon_folder, self.orbs()) if item["worth"] is not None else "no price"
            menu_head(menu, "<span style='color:%s; font-size:14px; font-weight:600'>%s</span><br>%s &nbsp; <span style='color:%s'>%s</span>" % (
                RARITY.get(item["rarity"], TEXT), html.escape(item["title"]), worth, COLOURS.get(item["verdict"], MUTED), SAYS[item["verdict"]].capitalize()), None)
            can = self.possible(item)
            menu.addSeparator()
            menu_head(menu, "PRICE")
            add(menu, "Search again", "again", "Asks the trade site for the price of this item again.", lambda: self.price_one(item), can["again"])
            add(menu, "Compare by modifiers...", "filter", "Choose which modifiers a similar item must have.", self.choose_mods, can["mods"])
            add(menu, "Open on trade site", "web", "Shows similar items in your browser.", self.open_page, can["page"])
            add(menu, "Copy price note", "copy", "To paste as the price of the item in the game.", self.copy_note, can["note"])
            add(menu, "Plan crafting", "craft", "Whether a cheap improvement pays before selling.", self.ask, can["plan"])
            menu.addSeparator()
            menu_head(menu, "SALE")
            add(menu, "Listed for...", "listed", "Records the price you listed it for.", lambda: self.note("listed", item))
            add(menu, "Sold for...", "sold", "Records the sale and takes the item off the tab.", lambda: self.note("sold", item, leaves=True))
            if item.get("mark"):
                add(menu, "Withdrawn", "withdrawn", "You took it off sale without selling it.", lambda: self.note("withdrawn", item))
                add(menu, "Undo what was recorded", "undo", "Forgets the sale or listing recorded for it.", lambda: self.note("undo", item))
            menu.addSeparator()
            menu_head(menu, "TAKE OFF THE TAB")
            for text, how, help in (("Salvaged", "salvaged", "You salvaged it."), ("Disenchanted", "disenchanted", "You disenchanted it."),
                                    ("Moved or used", "removed", "It is no longer in this tab.")):
                add(menu, text, "off", help + " It leaves the list and can be brought back.", lambda how=how: self.gone(item, how))
            if self.tab == stash_jobs.ALL:
                menu.addSeparator()
                add(menu, "Show it in its tab", "show", "Opens the tab it is in.", lambda: self.show_in_tab(item))
        else:
            free = not (self.job or self.outside)
            menu_head(menu, "THIS TAB")
            add(menu, "Price this tab", "price", "Looks up every item on the trade site.", self.price, free and self.items)
            if self.tab != stash_jobs.ALL:
                add(menu, "Collect it again", "collect", "PrintScreen, then Ctrl+C on each item in the game.", self.collect, free)
                add(menu, "Show the picture" if self.listing else "Show as list", "picture" if self.listing else "list", "Switches the view.", self.toggle_list)
            menu.addSeparator()
            menu_head(menu, "PRICING OPTIONS")
            chosen = stash_jobs.options()
            for key, text, help in QUICK:
                action = menu.addAction(text)
                action.setCheckable(True)
                action.setChecked(bool(chosen[key]))
                action.setStatusTip(help)
                action.setToolTip(help)
                action.toggled.connect(lambda on, key=key: stash_jobs.remember(**{key: on}))
        if self.left:
            menu.addSeparator()
            add(menu, "Bring back the last one taken off", "back", "Undoes the last item that left the tab.", self.bring_back)
        return menu

    # -- the icons of the orbs
    def orbs(self):
        """The pictures of the orbs, looked for again while some are missing."""
        if len(self.icons) < len(stash_icons.ORBS):
            self.icons = stash_icons.load(self.icon_folder)
        return self.icons

    # -- one item
    def current(self):
        return self.pinned or self.checked

    def open_page(self, chosen=None):
        item = self.current()
        if item:
            try:
                webbrowser.open(one.link(Market(), parse(item["text"]), chosen))
            except (MarketError, OSError) as error:
                self.say(str(error))

    def choose_mods(self):
        item = self.current()
        if not item:
            return
        try:
            choices = one.choices(Market(), parse(item["text"]))
        except (MarketError, OSError) as error:
            return self.say(str(error))
        if not choices:
            return self.say("the trade site cannot search for any modifier of this item")
        self.dialog = dialogs.mods_dialog(self.window(), item["title"], choices, lambda chosen: self.price_one(item, chosen), self.open_page)

    def search_again(self):
        item = self.current()
        if item:
            self.price_one(item)

    def price_one(self, item, chosen=None):
        """item: one of the tab, or what was copied ({"text"} is enough). One search at a time; the last one asked waits."""
        if self.single:
            self.waiting_single = item, chosen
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
        inside = next((i["home"][2] for i in self.items if i["text"] == item["text"]), None)  # the file its price is written in
        self.single = stash_jobs.Job("one", stash_jobs.one_command(files[0], files[1], inside))
        self.single_of = inside, [f for f in files if f], item["text"]
        self.say("searching the trade site for %s" % item.get("title", "the copied item"))

    def follow_single(self):
        job = self.single
        if not job:
            return
        inside, files, asked = self.single_of
        for event in job.events():
            if event["phase"] == "limit":
                self.message = "waiting %s for the trade site limit" % stash_jobs.clock(event["wait"])
            elif event["phase"] == "result":
                entry = event["item"]
                if inside:
                    self.read()
                    self.stamp = self.saved()
                    # show it, also when it was only copied and not the one in the panel
                    self.checked = None
                    self.pinned = next((i for i in self.items if i["text"] == asked), self.pinned)
                else:
                    self.pinned, self.checked = None, entry
                    stash_jobs.learn([entry], self.rates)
                self.opened = True
                self.message = "%s: %s" % (entry["title"], money(entry["worth"], self.rates) if entry["worth"] is not None else "no price")
                self.choose(self.group)
        if job.over:
            self.single = None
            if job.failed:
                self.message = "no price: " + job.last_line()
            for name in files:
                os.remove(name)
            if self.waiting_single:
                (item, chosen), self.waiting_single = self.waiting_single, None
                self.price_one(item, chosen)
        self.controls()

    def price_check(self):
        """While on, every item copied with Ctrl+C is priced."""
        if self.hand:
            return
        self.checking = not self.checking
        if self.checking:
            self.copied = stash_hand.clipboard_change()  # not what was copied before
            self.ears.start(100)
        self.say("hover an item in the game and press Ctrl+C: its price is shown here" if self.checking else "price on Ctrl+C is off")

    def copy_note(self):
        item = self.current()
        value = item and ((item.get("learned") or {}).get("price") or item.get("worth"))
        if value is not None:
            self.copy_text(stash_jobs.price_note(value, self.rates))

    def copy_text(self, note):
        QGuiApplication.clipboard().setText(note)
        self.say("copied \"%s\": paste it in the price field of the item" % note)

    # -- tabs
    def busy(self):
        """Whether what runs keeps the tab open. An import of the public tabs does not: its items can be looked at as they come."""
        return bool(self.job and self.job.kind != "public" or self.hand or self.single)

    def open_tab(self, name):
        if self.busy():
            self.fill_tabs()
            return self.say("wait until what is running has ended")
        if name == stash_jobs.ALL:
            self.tab = name
        else:
            path, prices = stash_jobs.tabs(self.base)[name]
            self.tab, self.path, self.file = name, path, prices or self.files[1]
        self.fill_tabs()
        self.lay()
        self.pinned = self.over = self.checked = None
        self.stamp, self.message = None, ""
        if self.read():
            self.stamp = self.saved()
        self.choose(self.group)

    def names(self):
        return [self.strip.tabData(n) for n in range(self.strip.count())]

    def fill_tabs(self):
        """All tabs, then one for each, the open one marked."""
        names = [stash_jobs.ALL] + list(stash_jobs.tabs(self.base))
        self.strip.blockSignals(True)
        if names != self.names():
            while self.strip.count():
                self.strip.removeTab(0)
            for name in names:
                public = name.startswith("public ")
                n = self.strip.addTab(name[len("public "):] + " (public)" if public else name)
                self.strip.setTabData(n, name)
                self.strip.setTabToolTip(n, "The items of every tab in one list." if name == stash_jobs.ALL else "From the trade site; Import public tabs reads it again." if public
                                         else "Collected by hand with Ctrl+C.")
                if name != stash_jobs.ALL and len(names) > 2:
                    cross = button("", "withdrawn", "Takes the tab away. A right click on the tabs brings it back.", lambda name=name: self.remove_tab(name))
                    cross.setProperty("cross", "true")
                    cross.setIconSize(QSize(10, 10))
                    cross.setFixedSize(16, 16)
                    self.strip.setTabButton(n, QTabBar.ButtonPosition.RightSide, cross)
        self.strip.setCurrentIndex(names.index(self.tab) if self.tab in names else 0)
        self.strip.blockSignals(False)

    def moved(self, *_):
        """A tab was dragged. The list of all tabs stays the first."""
        names = self.names()
        if names[0] != stash_jobs.ALL:
            return self.strip.moveTab(names.index(stash_jobs.ALL), 0)  # comes back here
        stash_jobs.arrange(self.base, names)

    def tab_menu(self, name):
        menu = self.menu = QMenu(self)
        last = stash_jobs.removed_tab(self.base)
        for text, glyph, command, possible in (
                ("Take this tab away", "withdrawn", lambda: self.remove_tab(name), name and name != stash_jobs.ALL and len(self.names()) > 2),
                ("Bring back \"%s\"" % last if last else "Bring back a tab", "back", self.restore_tab, last)):
            action = menu.addAction(icon(glyph), text)
            action.triggered.connect(lambda _=False, command=command: command())
            action.setEnabled(bool(possible))
        return menu

    def writes(self, name):
        """Whether a job that runs now writes into this tab."""
        public = name.startswith("public ")
        if self.job and self.job.kind == "public" or self.outside and self.outside.get("kind") == "import":
            return public
        return bool(self.busy() and name == self.tab or self.outside and name in self.outside.get("steps", []))

    def remove_tab(self, name):
        if self.writes(name):
            return self.say("%s is being worked on now: press Stop first, or wait until it has ended" % name)
        others = [n for n in self.names() if n not in (name, stash_jobs.ALL)]
        if name == self.tab and self.busy():
            return self.say("wait until what is running has ended")
        try:
            stash_jobs.remove_tab(self.base, name, self.files[1])
        except (ValueError, OSError) as error:
            return self.say("the tab is still there: %s" % error)
        stash_jobs.snapshot(self.wealth_file, name, 0.0)
        if name == self.tab:
            self.open_tab(others[0])
        else:
            self.fill_tabs()
            self.reread()
        self.say("%s was taken away; a right click on the tabs brings it back" % name)

    def restore_tab(self):
        if self.busy():
            return self.say("wait until what is running has ended")
        try:
            name = stash_jobs.restore_tab(self.base)
        except (ValueError, OSError) as error:
            return self.say(str(error))
        self.open_tab(name)
        stash_jobs.snapshot(self.wealth_file, name, stash_tab.selling(self.items))

    def new_tab(self):
        if self.busy():
            return self.say("wait until what is running has ended")
        name, given = QInputDialog.getText(self, "New tab", "A name for the tab:")
        if given:
            try:
                self.open_tab(stash_jobs.new_tab(self.base, name))
            except (ValueError, OSError) as error:
                self.say(str(error))

    # -- the list
    def as_list(self):
        return self.listing or self.tab == stash_jobs.ALL  # there is no picture of all tabs together

    def toggle_list(self):
        self.listing = not self.listing
        self.lay()
        self.redraw()

    def lay(self):
        """Shows the list or the picture."""
        everything, listed = self.tab == stash_jobs.ALL, self.as_list()
        self.views.setCurrentWidget(self.rows if listed else self.canvas)
        self.rows.setColumnHidden(3, not everything)
        self.shape.setText("Picture" if listed else "List")
        self.shape.setIcon(icon("picture" if listed else "list"))
        self.shape.setEnabled(not everything)

    def show_in_tab(self, item=None):
        """Opens the tab an item of the list is in, with the item kept."""
        item = item or self.pinned
        if not item or self.tab != stash_jobs.ALL:
            return
        self.open_item(item["home"][0], item)

    def open_item(self, tab, item):
        self.open_tab(tab)
        if self.tab == tab:  # not while something runs
            self.keep(next((i for i in self.items if (i["cell"], i["text"]) == (item["cell"], item["text"])), None))

    def sort_by(self, key):
        self.sorted_by = key, not self.sorted_by[1] if self.sorted_by[0] == key else key in ("price", "listed")
        self.redraw()

    def fill_list(self):
        key, down = self.sorted_by
        order = {"tab": lambda i: i["home"][0], "item": lambda i: i["title"].lower(), "class": lambda i: i["class"], "price": lambda i: i["worth"] or -1,
                 "listed": lambda i: listed_price(i) or -1, "verdict": lambda i: SAYS[i["verdict"]]}[key]
        found = sorted((n for n, item in enumerate(self.items) if self.shown(item)), key=lambda n: order(self.items[n]), reverse=down)
        self.rows.blockSignals(True)
        self.rows.clear()
        self.rows.header().setSortIndicator([c[0] for c in COLUMNS].index(key), Qt.SortOrder.DescendingOrder if down else Qt.SortOrder.AscendingOrder)
        icons = {word: QIcon(pixmap(picture)) for word, picture in self.orbs().items()}
        lines = []
        for n in found:
            item, line = self.items[n], QTreeWidgetItem()
            line.setData(0, Qt.ItemDataRole.UserRole, n)
            for column, value in ((0, item["worth"]), (1, listed_price(item))):
                number, _, orb = money(value, self.rates, True).partition(" ") if value is not None else ("no price" if column == 0 else "", "", "")
                if orb in icons:
                    line.setIcon(column, icons[orb])
                    orb = ""
                line.setText(column, (number + " " + orb).strip() + ("?" if column == 0 and unsure(item) else ""))
            for column, text in enumerate((item["title"], item["home"][0], item["class"], SAYS[item["verdict"]].capitalize()), 2):
                line.setText(column, text)
            line.setForeground(2, QColor(RARITY.get(item["rarity"], TEXT)))
            line.setForeground(5, QColor(COLOURS.get(item["verdict"], MUTED)))
            lines.append(line)
        self.rows.addTopLevelItems(lines)
        for line in lines:
            if self.items[line.data(0, Qt.ItemDataRole.UserRole)] is self.pinned:
                self.rows.setCurrentItem(line)
        self.rows.blockSignals(False)

    def picked(self):
        chosen = self.rows.selectedItems()
        item = self.items[chosen[0].data(0, Qt.ItemDataRole.UserRole)] if chosen else None
        if item and item is not self.pinned:
            self.pinned, self.checked, self.opened = item, None, True
            self.tell()

    def context_row(self, place):
        line = self.rows.itemAt(place)
        self.context(self.items[line.data(0, Qt.ItemDataRole.UserRole)] if line else None, self.rows.viewport().mapToGlobal(place))

    # -- keys
    def to_search(self):
        self.find.setFocus()
        self.find.selectAll()

    def let_go(self):
        if self.find.text():
            self.find.setText("")
        else:
            self.let_go_item()
        self.canvas.setFocus()

    def let_go_item(self):
        self.checked = None
        self.rows.clearSelection()
        self.keep(None)

    def next_tab(self, by):
        names = self.names()
        self.open_tab(names[(names.index(self.tab) + by) % len(names)])

    def step(self, step):
        """An arrow key on the picture: the nearest item in that direction."""
        middle = lambda item: (item["cell"][0] + item["cell"][2] / 2, item["cell"][1] + item["cell"][3] / 2)
        found = [i for i in self.items if self.shown(i)]
        if self.pinned:
            row, column = middle(self.pinned)
            away = {id(i): (middle(i)[0] - row, middle(i)[1] - column) for i in found}
            along = lambda i: away[id(i)][0] * step[0] + away[id(i)][1] * step[1]
            aside = lambda i: abs(away[id(i)][0] * step[1]) + abs(away[id(i)][1] * step[0])
            found = sorted((i for i in found if along(i) > 0.25), key=lambda i: along(i) + 2 * aside(i))
        if found:
            self.checked = None
            self.keep(found[0])

    def keep(self, item, opened=True):
        self.pinned, self.opened = item, opened
        self.redraw()
        self.tell()

    # -- the picture and the card
    def choose(self, group):
        self.group = group
        for name, chip in self.chips.items():
            chip.setText("%s  %d" % (name, sum(in_group(i, name) for i in self.items)))
            chip.setChecked(name == group)
        words = " | ".join(([total(self.items, self.rates)] if self.items else []) + self.notes)
        self.sum.setText(with_orbs(words, self.icon_folder, self.orbs()))
        self.controls()
        self.redraw()
        self.tell()

    def shown(self, item):
        return in_group(item, self.group) and matches(item, self.find.text())

    def redraw(self):
        if self.as_list():
            self.fill_list()
        else:
            self.canvas.stale()

    def look(self, item):
        if item is not self.over:
            self.over = item
            self.canvas.update()
            self.tell()

    def legend(self):
        menu = self.menu = QMenu(self)
        for style, words in LEGEND:
            menu_head(menu, words, "head" if style == "head" else None)
        menu.popup(QCursor.pos())

    def tell(self):
        """Writes the card: everything about the kept or price checked item, else in short the one under the mouse."""
        kept = self.current() if self.opened or not self.pinned else None
        item = kept or self.over
        if not item:
            self.written = None
            self.words.clear()
            self.card.hide()
            return self.planning()
        parts = [part for part in details(item, self.rates)[2:] if part[0] != "item"]  # without the title and the line under it
        if not kept:
            end = next((n for n, part in enumerate(parts) if part[0] == "head" and part[1] != "PRICE"), len(parts))
            parts = [part for part in parts[:end] if part[0] not in ("head", "quiet")]
        elif item["text"] in self.plans:
            parts[1:1] = [("head", "CRAFTING PLAN, ASKED NOW"), ("plain", self.plans[item["text"]])]
        looks = {"big": (COLOURS.get(item["verdict"], TEXT), 14, 600, 0), "plain": (TEXT, 13, 400, 3), "head": (GOLD, 11, 600, 14), "good": (GOOD, 13, 400, 3),
                 "bad": (BAD, 13, 400, 3), "quiet": (MUTED, 13, 400, 3)}
        zoom = self.zoom()
        looks = {style: (colour, round(size * (1 + (zoom - 1) * 0.7)), weight, gap) for style, (colour, size, weight, gap) in looks.items()}
        text = "".join("<p style='color:%s; font-size:%dpx; font-weight:%d; margin:%dpx 0 0 0' align='%s'>%s</p>" % (
            looks[style] + ("left" if kept else "center", with_orbs(words.strip("\n"), self.icon_folder, self.orbs()))) for style, words in parts)
        if text != self.written:  # writing the same again would scroll back to the top
            self.written = text
            self.words.setHtml(text)
        self.planning()
        self.place()

    def place(self):
        """Puts the card beside its item."""
        kept = self.current() if self.opened or not self.pinned else None
        item = kept or self.over
        if item and self.written:
            top = self.bar.parentWidget().height()  # the buttons and the progress stay free
            self.card.show_at(self.where(item), bool(kept), QRect(0, top, self.width(), self.height() - top), item, *self.shown_rows(item), self.zoom())

    def where(self, item):
        """The place of an item on this page, None when it is not to be seen."""
        if not any(item is one for one in self.items):
            return None
        if not self.as_list():
            if not self.canvas.scale:
                return None
            ratio = self.canvas.devicePixelRatioF()
            left, top, right, bottom = (round(v / ratio) for v in box_of(item, self.grid, self.canvas.scale, self.canvas.at))
            return QRect(self.canvas.mapTo(self, QPoint(left, top)), QSize(right - left, bottom - top))
        for n in range(self.rows.topLevelItemCount()):
            line = self.rows.topLevelItem(n)
            if self.items[line.data(0, Qt.ItemDataRole.UserRole)] is item:
                box = self.rows.visualItemRect(line)
                inside = box.intersected(self.rows.viewport().rect())
                return QRect(self.rows.viewport().mapTo(self, inside.topLeft()), inside.size()) if not inside.isEmpty() else None
        return None

    def zoom(self):
        """How large the letters of the card are: as in the game, whose text grows with the height of the window."""
        return max(1.0, min(1.6, self.height() / 850))

    def shown_rows(self, item):
        """What is written on the item, with the tiers and ranges of its modifiers, and how its frame looks."""
        file = affixes.file_of(self.base)
        changed = os.path.getmtime(file) if os.path.exists(file) else 0
        if changed != self.tiers[0]:
            self.tiers = changed, Market._load(file)
        sent = self.tiers[1].get(bare(item["text"]))
        known = affixes.of_listing(sent) if sent else None
        rows = affixes.rows(item["text"], known)
        return rows, affixes.look(item, rows, known)

    def possible(self, item):
        """{tool: whether it can be used on this item now}"""
        searchable = bool(item) and not item["unidentified"]
        priced = bool(item) and (item.get("worth") is not None or bool((item.get("learned") or {}).get("price")))
        busy = self.single is not None or bool(self.pricing() and item is self.pinned)  # a tab that is being priced is written by that job
        return {"page": searchable, "mods": searchable and not busy, "again": searchable and not busy, "note": priced,
                "listed": bool(item), "sold": bool(item), "withdrawn": bool(item), "undo": bool(item and item.get("mark")),
                "plan": searchable and not self.job and not self.outside and not item["corrupted"] and item["rarity"] in ("Normal", "Magic", "Rare")}

    def planning(self):
        for key, possible in self.possible(self.current()).items():
            self.tools[key].setEnabled(possible)
        self.tools["plan"].setText("Planning..." if self.job and self.job.kind == "plan" else "Plan crafting" if self.current() else "Click an item first")

    # -- opening and closing
    def restore(self, kept):
        """The tab and view the window was closed with."""
        if kept.get("tab") in self.names():
            self.open_tab(kept["tab"])
        if kept.get("list"):
            self.toggle_list()

    def close_jobs(self):
        self.clock.stop()
        self.ears.stop()
        if self.hand:
            self.hand.finish()
        if self.single:
            self.single.stop()
        if self.job:
            self.job.stop()
            self.board.end(True, "the window was closed; what was done is kept")
