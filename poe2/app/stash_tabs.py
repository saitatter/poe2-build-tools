"""The tabs of the stash page, and their items as a list."""
from PyQt6.QtCore import QSize, Qt
from PyQt6.QtGui import QColor, QIcon
from PyQt6.QtWidgets import QInputDialog, QMenu, QTabBar, QTreeWidgetItem

from poe2.app.look import button, icon, pixmap
from poe2.items import stash_jobs, stash_tab
from poe2.items.stash_paint import COLOURS, MUTED, RARITY, TEXT
from poe2.items.stash_tab import SAYS, listed_price, money, unsure

COLUMNS = (("price", "Price", 110), ("listed", "Listed for", 100), ("item", "Item", 300), ("tab", "Tab", 90), ("class", "Class", 130), ("verdict", "What to do", 190))


class Tabs:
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
