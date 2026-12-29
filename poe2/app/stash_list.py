"""The items of the stash page as a list that can be sorted: of one tab, or of all together."""
from PyQt6.QtCore import QEvent, QPoint, QRect, QSize, Qt, pyqtSignal
from PyQt6.QtGui import QColor, QIcon
from PyQt6.QtWidgets import QTreeWidget, QTreeWidgetItem

from poe2.app.look import pixmap
from poe2.items.stash_paint import COLOURS, MUTED, RARITY, TEXT
from poe2.items.stash_tab import SAYS, listed_price, money, unsure

COLUMNS = (("price", "Price", 110), ("listed", "Listed for", 100), ("item", "Item", 300), ("tab", "Tab", 90), ("class", "Class", 130), ("verdict", "What to do", 190))
KEYS = [key for key, _, _ in COLUMNS]
ORDER = {"tab": lambda i: i["home"][0], "item": lambda i: i["title"].lower(), "class": lambda i: i["class"], "price": lambda i: i["worth"] or -1,
         "listed": lambda i: listed_price(i) or -1, "verdict": lambda i: SAYS[i["verdict"]]}


class ItemList(QTreeWidget):
    pointed = pyqtSignal(object)  # the item under the mouse, or None
    chosen = pyqtSignal(object)
    opened = pyqtSignal(object)  # a double click
    asked = pyqtSignal(object, QPoint)  # a right click on an item or on nothing, and where on the screen

    def __init__(self):
        super().__init__()
        self.sorted_by, self.filled, self.listed = ("price", True), None, []
        self.setRootIsDecorated(False)
        self.setUniformRowHeights(True)
        self.setAlternatingRowColors(True)
        self.setIconSize(QSize(17, 17))
        self.setHeaderLabels([title for _, title, _ in COLUMNS])
        for n, (_, _, width) in enumerate(COLUMNS):
            self.setColumnWidth(n, width)
        self.header().setSectionsClickable(True)
        self.header().setSortIndicatorShown(True)
        self.header().sectionClicked.connect(lambda n: self.sort_by(KEYS[n]))
        self.setMouseTracking(True)
        self.viewport().installEventFilter(self)
        self.setContextMenuPolicy(Qt.ContextMenuPolicy.CustomContextMenu)
        self.itemSelectionChanged.connect(self.picked)
        self.itemEntered.connect(lambda line, _: self.pointed.emit(self.of(line)))
        self.viewportEntered.connect(lambda: self.pointed.emit(None))
        self.itemDoubleClicked.connect(lambda line, _: self.opened.emit(self.of(line)))
        self.customContextMenuRequested.connect(lambda place: self.asked.emit(self.of(self.itemAt(place)), self.viewport().mapToGlobal(place)))

    def of(self, line):
        return self.listed[line.data(0, Qt.ItemDataRole.UserRole)] if line else None

    def eventFilter(self, watched, event):
        if event.type() == QEvent.Type.Leave:
            self.pointed.emit(None)
        return super().eventFilter(watched, event)

    def sort_by(self, key):
        self.sorted_by = key, not self.sorted_by[1] if self.sorted_by[0] == key else key in ("price", "listed")
        if self.filled:
            self.fill(*self.filled)

    def fill(self, items, rates, orbs, pinned):
        """orbs: {name: picture}, drawn in the place of the names; pinned: the item that is marked."""
        self.filled = items, rates, orbs, pinned
        key, down = self.sorted_by
        self.blockSignals(True)
        self.clear()
        self.header().setSortIndicator(KEYS.index(key), Qt.SortOrder.DescendingOrder if down else Qt.SortOrder.AscendingOrder)
        icons = {word: QIcon(pixmap(picture)) for word, picture in orbs.items()}
        lines = []
        self.listed = sorted(items, key=ORDER[key], reverse=down)
        for n, item in enumerate(self.listed):
            line = QTreeWidgetItem()
            line.setData(0, Qt.ItemDataRole.UserRole, n)  # not the item: Qt would make a copy of it
            for column, value in ((0, item["worth"]), (1, listed_price(item))):
                number, _, orb = money(value, rates, True).partition(" ") if value is not None else ("no price" if column == 0 else "", "", "")
                if orb in icons:
                    line.setIcon(column, icons[orb])
                    orb = ""
                line.setText(column, (number + " " + orb).strip() + ("?" if column == 0 and unsure(item) else ""))
            for column, text in enumerate((item["title"], item["home"][0], item["class"], SAYS[item["verdict"]].capitalize()), 2):
                line.setText(column, text)
            line.setForeground(2, QColor(RARITY.get(item["rarity"], TEXT)))
            line.setForeground(5, QColor(COLOURS.get(item["verdict"], MUTED)))
            lines.append(line)
        self.addTopLevelItems(lines)
        for line in lines:
            if self.of(line) is pinned:
                self.setCurrentItem(line)
        self.blockSignals(False)

    def picked(self):
        lines = self.selectedItems()
        if lines:
            self.chosen.emit(self.of(lines[0]))

    def place_of(self, item):
        """Where the line of an item is, on the part of the list that is seen; None when it is scrolled away or not listed."""
        for n in range(self.topLevelItemCount()):
            line = self.topLevelItem(n)
            if self.of(line) is item:
                box = self.visualItemRect(line).intersected(self.viewport().rect())
                return None if box.isEmpty() else QRect(self.viewport().mapTo(self, box.topLeft()), box.size())
        return None
