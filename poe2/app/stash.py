"""The stash page: a tab with the price on every item, and everything known about the one under the mouse.

Nothing is sent to the game. Collecting a tab: you press PrintScreen once with the stash open (for the picture) and Ctrl+C on each
item; this only reads the clipboard and where the mouse is.
Keys: Ctrl+F search (Enter: in all tabs), arrows the next item, Ctrl+Tab the next tab, Escape lets go of the search and the item.
"""
import os, time

from PyQt6.QtCore import QEvent, QSize, Qt, QTimer
from PyQt6.QtGui import QKeySequence, QShortcut
from PyQt6.QtWidgets import QHBoxLayout, QLineEdit, QSizePolicy, QStackedWidget, QTabBar, QTreeWidget, QVBoxLayout, QWidget

from poe2.app.card import Card
from poe2.app.look import GOLD, Bar, button, explain, icon, label
from poe2.app.stash_menu import Menu
from poe2.app.stash_shown import Shown
from poe2.app.stash_tabs import COLUMNS, Tabs
from poe2.app.stash_work import Work
from poe2.app.tab_view import TabView
from poe2.core import store
from poe2.items import stash_jobs, stash_tab
from poe2.items.stash_grid import picture_beside
from poe2.items.stash_paint import MUTED, tab_picture
from poe2.items.stash_tab import GROUPS, load
from poe2.items.triage import DETAILS

GROUP_HELP = {"All": "Every item of the tab.", "Craft first": "Worth more after a cheap improvement: point at one for the steps.",
              "Sell": "Worth listing as it is.", "Not known yet": "No reliable price, or a base for crafting: check these by hand.",
              "For you": "Better than what your character wears.", "Salvage": "Worth more as salvage than on the trade site.",
              "Disenchant": "Worth more disenchanted than on the trade site.", "Little value": "Not worth listing.", "Not done": "Still waiting for a price."}


class StashPage(Tabs, Work, Menu, Shown, QWidget):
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
        self.wealth_file = os.path.join(os.path.dirname(path), "wealth")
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
        """When what is shown last changed."""
        files = [p for _, path, _ in self.homes() for p in (path, picture_beside(path))]
        return [os.path.getmtime(p) if os.path.exists(p) else 0 for p in files] + [
            store.stamp(p) for p in [prices for _, _, prices in self.homes()] + [stash_jobs.sales.FILE]]  # an agent marks sales too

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
