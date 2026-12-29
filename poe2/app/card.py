"""The card of an item, over the page beside the item as in the game: short under the mouse, with everything and its buttons after a click."""
from PyQt6.QtCore import QRect, Qt
from PyQt6.QtWidgets import QFrame, QHBoxLayout, QTextBrowser, QVBoxLayout

from poe2.app.look import button

WIDE, GAP = 440, 6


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
        inside.setContentsMargins(1, 1, 1, 1)
        inside.setSpacing(0)
        self.words = QTextBrowser()
        self.words.setOpenLinks(False)
        self.words.document().setDocumentMargin(0)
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

    def show_at(self, anchor, kept, room):
        """anchor: the place of the item on the page, None for one that is in no tab. kept: with buttons, and the mouse can go into it."""
        self.kept = kept
        self.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, not kept)
        self.foot.setVisible(kept)
        self.words.setVerticalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAsNeeded if kept else Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        whole = self.words.document().clone()  # the text itself follows the width that the scroll bar leaves
        whole.setTextWidth(WIDE - 2)
        height = min(room.height(), int(whole.size().height()) + 3 + (self.foot.sizeHint().height() if kept else 0))
        self.setGeometry(spot(anchor, WIDE, height, room) if anchor else QRect(room.center().x() - WIDE // 2, room.center().y() - height // 2, WIDE, height))
        self.show()
        self.raise_()
