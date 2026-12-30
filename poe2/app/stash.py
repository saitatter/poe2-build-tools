"""The stash page: a tab with the price on every item, and everything known about the one under the mouse.

Nothing is sent to the game, but for the one Ctrl+C of a price check with Alt+E (overlay.py). Collecting a tab: you press PrintScreen once with the stash open (for the picture) and Ctrl+C on each
item; this only reads the clipboard and where the mouse is.
Keys: Ctrl+F search (Enter: in all tabs), arrows the next item, Ctrl+Tab the next tab, Escape lets go of the search and the item.
"""
import os, time

from PyQt6.QtCore import QRect, Qt, QTimer
from PyQt6.QtGui import QCursor, QGuiApplication, QKeySequence, QShortcut
from PyQt6.QtWidgets import QHBoxLayout, QInputDialog, QLineEdit, QMenu, QSizePolicy, QStackedWidget, QVBoxLayout, QWidget

from poe2.app import dialogs, stash_menu, stash_shown
from poe2.app.card import Card
from poe2.app.look import GOLD, Bar, button, explain, icon, label, with_orbs
from poe2.app.stash_list import ItemList
from poe2.app.stash_strip import Strip
from poe2.app.stash_work import Work
from poe2.app.tab_view import TabView
from poe2.core import store
from poe2.items import stash_icons, stash_jobs, stash_tab
from poe2.items.stash_grid import picture_beside
from poe2.items.stash_paint import MUTED, tab_picture
from poe2.items.stash_tab import GROUPS, in_group, load, matches, total
from poe2.items.triage import DETAILS

GROUP_HELP = {"All": "Every item of the tab.", "Craft first": "Worth more after a cheap improvement: point at one for the steps.",
              "Sell": "Worth listing as it is.", "Not known yet": "No reliable price, or a base for crafting: check these by hand.",
              "For you": "Better than what your character wears.", "Salvage": "Worth more as salvage than on the trade site.",
              "Disenchant": "Worth more disenchanted than on the trade site.", "Little value": "Not worth listing.", "Not done": "Still waiting for a price."}


class StashPage(QWidget):
    def __init__(self, path, image=None, details_file=DETAILS, told=None):
        """told(words, done, total, busy): what runs, for the rest of the window."""
        super().__init__()
        self.setObjectName("page")
        self.path, self.given, self.file, self.told = path, image, details_file, told or (lambda *_: None)
        self.items, self.rates, self.notes, self.left, self.picture, self.grid = [], {}, [], [], None, None
        self.group, self.over, self.pinned, self.checked = "All", None, None, None  # checked: priced, but in no tab
        self.opened = False  # whether the card of the pinned item stays open; after a right click it does not
        self.stamp, self.plans, self.written = None, {}, None  # the files as they were read; crafting plans by item; the text of the card
        self.base, self.tab, self.files = path, "Tab 1", (path, details_file)  # the tab of the command line, and the file of its prices
        self.wealth_file = os.path.join(os.path.dirname(path), "wealth")
        self.icon_folder, self.icons = os.path.join(os.path.dirname(path), "icons"), {}
        self.listing = False
        self.changed = lambda: None  # called when the items were read again
        self.dialog, self.menu = None, None
        self.work = Work(self)
        self.build()
        self.fill_tabs()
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
                ("import", "Import public tabs", "import", False, self.work.import_listings, "Reads the items and prices of your public tabs from the trade site. Nothing to copy; takes minutes, because the site allows few requests."),
                ("collect", "Collect a tab", "collect", False, self.work.collect, "For a tab that is not public: press PrintScreen in the game with the stash open, then Ctrl+C on each item. Press the button again when done."),
                ("price", "Price this tab", "price", True, self.work.price, "Looks up every item of the open tab on the trade site, one after the other. What was priced is kept when you stop."),
                ("all", "Price all tabs", "all", False, self.work.price_all, "Prices what has no price yet in every tab, the most promising items first. You can look through the tabs meanwhile."),
                ("check", "Price on Alt+E", "copy", False, self.work.price_check, "While this is on, Alt+E in the game prices the item under the mouse and shows it over the game; with the list of a remnant open it shows what each choice is worth. For that the app sends the game one Ctrl+C for each Alt+E. It is on when the app starts."),
                ("stop", "Stop", "stop", False, self.work.stop, "Ends what runs now. Everything done so far is kept.")):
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
        for name, _ in GROUPS:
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
        row.addWidget(button("", "help", "What the colours and marks on the items mean.", lambda: stash_shown.legend(self).popup(QCursor.pos())))
        everything.addWidget(chips)

        below = QHBoxLayout()
        below.setSpacing(0)
        everything.addLayout(below, 1)
        left = QVBoxLayout()
        left.setContentsMargins(10, 8, 10, 10)
        left.setSpacing(0)
        below.addLayout(left, 1)
        strip = QHBoxLayout()
        self.strip = Strip()
        self.strip.opened.connect(self.open_tab)
        self.strip.closed.connect(self.remove_tab)
        self.strip.arranged.connect(lambda names: stash_jobs.arrange(self.base, names))
        self.strip.asked.connect(lambda name, place: self.tab_menu(name).popup(place))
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
        self.rows = ItemList()
        self.rows.pointed.connect(self.look)
        self.rows.chosen.connect(self.picked)
        self.rows.opened.connect(self.show_in_tab)
        self.rows.asked.connect(self.context)
        self.rows.verticalScrollBar().valueChanged.connect(lambda _: self.place())
        self.views.addWidget(self.canvas)
        self.views.addWidget(self.rows)
        left.addWidget(self.views, 1)

        self.card = Card(self, (
            (("again", "Search", "again", False, "Asks the trade site for the price of this item again.", self.work.search_again),
              ("mods", "Compare by", "filter", False, "Choose which modifiers and lowest rolls a similar item must have, then search with those.", self.work.choose_mods),
              ("page", "Open", "web", False, "Opens the search for similar items on the trade site, in your browser.", self.work.open_page),
              ("note", "Copy", "copy", False, "Copies the price as a note such as \"~price 2 chaos\", to paste as the price of the item in the game.", self.copy_note)),
            (("listed", "Listed", "listed", False, "Records the price you listed it for. The app then says when it is far off.", lambda: self.note("listed")),
              ("sold", "Sold", "sold", False, "Records what it sold for. Prices of similar items are learned from your sales.", lambda: self.note("sold")),
              ("withdrawn", "Withdrawn", "withdrawn", False, "Records that you took it off sale without selling it.", lambda: self.note("withdrawn")),
              ("undo", "Undo", "undo", False, "Takes back what you recorded for this item.", lambda: self.note("undo"))),
            (("plan", "Plan crafting", "craft", True, "Works out whether a cheap improvement pays, with steps, costs and when to stop. Takes a minute or more.", self.work.ask),)), self.let_go_item)
        self.words, self.tools = self.card.words, self.card.tools
        for keys, command in (("Ctrl+F", self.to_search), ("Escape", self.let_go), ("Ctrl+Tab", lambda: self.next_tab(1)), ("Ctrl+Shift+Tab", lambda: self.next_tab(-1))):
            QShortcut(QKeySequence(keys), self, command, context=Qt.ShortcutContext.WidgetWithChildrenShortcut)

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
        if not self.work.pricing():  # left behind by a pricing that was stopped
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
        self.work.follow()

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
        self.work.close()

    def say(self, text):
        """Words beside the buttons."""
        self.work.say(text)

    # -- tabs
    def open_tab(self, name):
        if self.work.busy():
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
        self.stamp, self.work.message = None, ""
        if self.read():
            self.stamp = self.saved()
        self.choose(self.group)

    def names(self):
        return self.strip.names()

    def fill_tabs(self):
        """All tabs, then one for each, the open one marked."""
        self.strip.fill([stash_jobs.ALL] + list(stash_jobs.tabs(self.base)), self.tab)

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

    def remove_tab(self, name):
        if self.work.writes(name):
            return self.say("%s is being worked on now: press Stop first, or wait until it has ended" % name)
        others = [n for n in self.names() if n not in (name, stash_jobs.ALL)]
        if name == self.tab and self.work.busy():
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
        if self.work.busy():
            return self.say("wait until what is running has ended")
        try:
            name = stash_jobs.restore_tab(self.base)
        except (ValueError, OSError) as error:
            return self.say(str(error))
        self.open_tab(name)
        stash_jobs.snapshot(self.wealth_file, name, stash_tab.selling(self.items))

    def new_tab(self):
        if self.work.busy():
            return self.say("wait until what is running has ended")
        name, given = QInputDialog.getText(self, "New tab", "A name for the tab:")
        if given:
            try:
                self.open_tab(stash_jobs.new_tab(self.base, name))
            except (ValueError, OSError) as error:
                self.say(str(error))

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

    # -- the picture and the card
    def choose(self, group):
        self.group = group
        for name, chip in self.chips.items():
            chip.setText("%s  %d" % (name, sum(in_group(i, name) for i in self.items)))
            chip.setChecked(name == group)
        words = " | ".join(([total(self.items, self.rates)] if self.items else []) + self.notes)
        self.sum.setText(with_orbs(words, self.icon_folder, self.orbs()))
        self.work.controls()
        self.redraw()
        self.tell()

    def shown(self, item):
        return in_group(item, self.group) and matches(item, self.find.text())

    def redraw(self):
        if self.as_list():
            self.rows.fill([item for item in self.items if self.shown(item)], self.rates, self.orbs(), self.pinned)
        else:
            self.canvas.stale()

    def look(self, item):
        if item is not self.over:
            self.over = item
            self.canvas.update()
            self.tell()

    def current(self):
        """The item that is worked with: the kept one, or one that was only price checked."""
        return self.pinned or self.checked

    def carded(self):
        """(the item the card shows, whether everything about it): the kept or price checked one, else the one under the mouse."""
        kept = self.current() if self.opened or not self.pinned else None
        return kept or self.over, bool(kept)

    def tell(self):
        """Writes the card."""
        item, kept = self.carded()
        if not item:
            self.written = None
            self.words.clear()
            self.card.hide()
            return self.planning()
        text = stash_shown.words(item, self.rates, kept, self.plans.get(item["text"]), self.zoom(), self.icon_folder, self.orbs())
        if text != self.written:  # writing the same again would scroll back to the top
            self.written = text
            self.words.setHtml(text)
        self.planning()
        self.place()

    def place(self):
        """Puts the card beside its item."""
        item, kept = self.carded()
        if item and self.written:
            top = self.bar.parentWidget().height()  # the buttons and the progress stay free
            self.card.show_at(self.where(item), kept, QRect(0, top, self.width(), self.height() - top), item, *stash_shown.rows(self.base, item), self.zoom())

    def where(self, item):
        """The place of an item on this page, None when it is not to be seen."""
        if not any(item is one for one in self.items):
            return None
        view = self.rows if self.as_list() else self.canvas
        found = view.place_of(item)
        return found and QRect(view.mapTo(self, found.topLeft()), found.size())

    def possible(self, item):
        """{tool: whether it can be used on this item now}"""
        busy = self.work.single is not None or bool(self.work.pricing() and item is self.pinned)  # a tab that is being priced is written by that job
        return stash_shown.possible(item, busy, self.work.free())

    def picked(self, item):
        """A line of the list was chosen."""
        if item is not self.pinned:
            self.pinned, self.checked, self.opened = item, None, True
            self.tell()

    def zoom(self):
        """How large the letters of the card are: as in the game, whose text grows with the height of the window."""
        return max(1.0, min(1.6, self.height() / 850))

    def planning(self):
        for key, possible in self.possible(self.current()).items():
            self.tools[key].setEnabled(possible)
        self.tools["plan"].setText("Planning..." if self.work.job and self.work.job.kind == "plan" else "Plan crafting" if self.current() else "Click an item first")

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
        self.stamp, self.work.message = self.saved(), message
        self.choose(self.group)
        self.changed()

    def copy_note(self):
        item = self.current()
        value = item and ((item.get("learned") or {}).get("price") or item.get("worth"))
        if value is not None:
            self.copy_text(stash_jobs.price_note(value, self.rates))

    def copy_text(self, note):
        QGuiApplication.clipboard().setText(note)
        self.say("copied \"%s\": paste it in the price field of the item" % note)

    def context(self, item, place):
        if item:
            self.checked = self.over = None
            self.keep(item, opened=False)  # the menu is beside it
        self.menu = stash_menu.menu_for(self, item)
        self.menu.popup(place)

    # -- the icons of the orbs
    def orbs(self):
        """The pictures of the orbs, looked for again while some are missing."""
        if len(self.icons) < len(stash_icons.ORBS):
            self.icons = stash_icons.load(self.icon_folder)
        return self.icons
