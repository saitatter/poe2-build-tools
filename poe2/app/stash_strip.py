"""The row of tabs of the stash page. It only says what was asked for; the page does it."""
from PyQt6.QtCore import QPoint, QSize, Qt, pyqtSignal
from PyQt6.QtWidgets import QTabBar

from poe2.app.look import button
from poe2.items.stash_jobs import ALL


class Strip(QTabBar):
    opened = pyqtSignal(str)
    closed = pyqtSignal(str)  # its cross was pressed
    arranged = pyqtSignal(list)  # the names in the order they were dragged to
    asked = pyqtSignal(object, QPoint)  # a right click on a tab or on nothing (None), and where on the screen

    def __init__(self):
        super().__init__()
        self.open_name = None
        self.setExpanding(False)
        self.setDrawBase(False)
        self.setUsesScrollButtons(True)
        self.setFocusPolicy(Qt.FocusPolicy.NoFocus)
        self.setMovable(True)
        self.setContextMenuPolicy(Qt.ContextMenuPolicy.CustomContextMenu)
        self.tabMoved.connect(self.moved)
        self.customContextMenuRequested.connect(lambda place: self.asked.emit(self.tabData(self.tabAt(place)), self.mapToGlobal(place)))
        self.currentChanged.connect(lambda n: n >= 0 and self.tabData(n) != self.open_name and self.opened.emit(self.tabData(n)))

    def names(self):
        return [self.tabData(n) for n in range(self.count())]

    def fill(self, names, open_name):
        """Shows these tabs, with the open one marked. The list of all tabs is the first."""
        self.open_name = open_name
        self.blockSignals(True)
        if names != self.names():
            while self.count():
                self.removeTab(0)
            for name in names:
                self.add(name, len(names) > 2)
        self.setCurrentIndex(names.index(open_name) if open_name in names else 0)
        self.blockSignals(False)

    def add(self, name, can_go):
        public = name.startswith("public ")
        n = self.addTab(name[len("public "):] + " (public)" if public else name)
        self.setTabData(n, name)
        self.setTabToolTip(n, "The items of every tab in one list." if name == ALL else "From the trade site; Import public tabs reads it again." if public
                           else "Collected by hand with Ctrl+C.")
        if name != ALL and can_go:
            cross = button("", "withdrawn", "Takes the tab away. A right click on the tabs brings it back.", lambda: self.closed.emit(name))
            cross.setProperty("cross", "true")
            cross.setIconSize(QSize(10, 10))
            cross.setFixedSize(16, 16)
            self.setTabButton(n, QTabBar.ButtonPosition.RightSide, cross)

    def moved(self, *_):
        """A tab was dragged. The list of all tabs stays the first."""
        names = self.names()
        if names[0] != ALL:
            return self.moveTab(names.index(ALL), 0)  # comes back here
        self.arranged.emit(names)
