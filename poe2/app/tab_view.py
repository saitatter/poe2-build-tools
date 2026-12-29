"""The picture of a tab on the stash page: it is drawn at the size of the window, and says which item is under the mouse."""
from PyQt6.QtCore import QRect, Qt, QTimer
from PyQt6.QtGui import QColor, QPainter, QPen
from PyQt6.QtWidgets import QWidget

from poe2.app.look import pixmap
from poe2.items.stash_paint import TEXT, box_of, item_at, paint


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

    def place_of(self, item):
        """Where an item is on this widget."""
        if not self.scale:
            return None
        ratio = self.devicePixelRatioF()
        left, top, right, bottom = (round(v / ratio) for v in box_of(item, self.page.grid, self.scale, self.at))
        return QRect(left, top, right - left, bottom - top)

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
