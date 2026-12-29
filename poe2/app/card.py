"""The card of an item, over the page beside the item as in the game: short under the mouse, with everything and its buttons after a click."""
from PyQt6.QtCore import QRect, Qt
from PyQt6.QtGui import QColor, QPainter
from PyQt6.QtWidgets import QFrame, QHBoxLayout, QTextBrowser, QVBoxLayout

from poe2.app.look import button
from poe2.app.plate import Plate

GAP, WIDEST, SMALLEST = 6, 640, 0.7


def spot(anchor, width, height, room):
    """Where a card goes: above the item, else below, right or left of it, never over it. room: the part of the page it may cover."""
    height = min(height, room.height())
    across = max(room.left(), min(anchor.center().x() - width // 2, room.right() + 1 - width))
    down = max(room.top(), min(anchor.center().y() - height // 2, room.bottom() + 1 - height))
    over, under = anchor.top() - GAP - room.top(), room.bottom() - anchor.bottom() - GAP
    if height <= over:
        return QRect(across, anchor.top() - GAP - height, width, height)
    if height <= under:
        return QRect(across, anchor.bottom() + GAP, width, height)
    if anchor.right() + GAP + width <= room.right() + 1:
        return QRect(anchor.right() + GAP, down, width, height)
    if anchor.left() - GAP - width >= room.left():
        return QRect(anchor.left() - GAP - width, down, width, height)
    # nowhere whole: the larger side, and the text scrolls
    return QRect(across, room.top(), width, over) if over >= under else QRect(across, anchor.bottom() + GAP, width, under)


class Card(QFrame):
    def __init__(self, page, groups, close):
        """groups: rows of (key, text, glyph, main, help, command)"""
        super().__init__(page)
        self.setObjectName("item")
        self.kept = False
        inside = QVBoxLayout(self)
        inside.setContentsMargins(0, 0, 0, 0)
        inside.setSpacing(0)
        self.plate = Plate()
        inside.addWidget(self.plate)
        self.words = QTextBrowser()
        self.words.setOpenLinks(False)
        self.words.document().setDocumentMargin(8)
        self.words.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        inside.addWidget(self.words, 1)
        self.foot = QFrame()
        rows = QVBoxLayout(self.foot)
        rows.setContentsMargins(8, 6, 8, 8)
        rows.setSpacing(5)
        self.tools = {}
        for group in groups:
            row = QHBoxLayout()
            row.setSpacing(5)
            for key, text, glyph, main, help, command in group:
                self.tools[key] = button(text, glyph, help, command, main)
                self.tools[key].setStyleSheet("padding: 5px 6px")
                row.addWidget(self.tools[key], 1)
            rows.addLayout(row)
        row.addWidget(button("Close", "stop", "Lets go of the item. Escape or a click on an empty place does the same.", close))
        inside.addWidget(self.foot)
        self.hide()

    def text(self):
        return self.plate.text() + "\n" + self.words.toPlainText()

    def paintEvent(self, _):
        pen = QPainter(self)
        pen.fillRect(self.rect(), QColor(5, 6, 7, 240))  # what is under it shines through a little, as in the game
        pen.end()

    def show_at(self, anchor, kept, room, item, rows, look, scale):
        """anchor: the place of the item on the page, None for one that is in no tab. kept: with buttons, and the mouse can go into it.
        rows, look: affixes.rows() and look() of the item; scale: of its letters, smaller when it would not fit."""
        self.kept = kept
        self.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, not kept)
        self.foot.setVisible(kept)
        self.words.setVerticalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAsNeeded if kept else Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        while True:
            self.plate.show_item(item, rows, look, scale, min(room.width(), round(WIDEST * scale)))
            wide = max(self.plate.width(), self.foot.sizeHint().width() if kept else 0)
            whole = self.words.document().clone()  # the text itself follows the width that the scroll bar leaves
            whole.setTextWidth(wide)
            text = int(whole.size().height()) + 2
            fixed = self.plate.height() + (self.foot.sizeHint().height() if kept else 0)
            if fixed + min(text, 160 if kept else text) <= room.height() or scale <= SMALLEST:
                break
            scale *= 0.92
        if wide > self.plate.width():
            self.plate.setFixedWidth(wide)
        height = min(room.height(), fixed + text)
        self.setGeometry(spot(anchor, wide, height, room) if anchor else QRect(room.center().x() - wide // 2, room.center().y() - height // 2, wide, height))
        self.show()
        self.raise_()
