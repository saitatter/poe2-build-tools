"""What each choice of a remnant is worth, written beside its row of the list in the game.

A clear window over the game that lets every click through: it only shows. The rows come from poe2.items.remnants.choices(), which says
where each one is on the screen, and moved() tells how far the list was scrolled since, so that the prices move with it.
Nothing is sent to the game.
"""
import html

import numpy
from PyQt6.QtCore import QRect, QRectF, Qt, QTimer, QUrl
from PyQt6.QtGui import QColor, QFont, QGuiApplication, QPainter, QPen, QTextDocument
from PyQt6.QtWidgets import QWidget

from poe2.app.price_panel import BOX, BRONZE, DIM, GOLD, TURN, WORDS, between, spinner
from poe2.items.stash_tab import money

# all as shares of the height of the game's window
TEXT = (0.15, 0.14, 0.50, 0.635)  # left, top, right, bottom of the words of the list: what is compared to see it move
ASIDE = 0.048    # a tag starts this far right of the words, past the scroll bar of the list
MIDDLE = 0.009   # from the top of a line of the list to its middle
LETTERS = 0.0125
FARTHEST = 0.2   # the most the list can have moved between two looks
NOTE = 4         # seconds a word about why there are no prices stays


def strip(box):
    """(left, top, width, height) on the screen of the words of the list. box: the game's window."""
    left, top, _, high = box
    a, b, c, d = TEXT
    return left + round(a * high), top + round(b * high), round((c - a) * high), round((d - b) * high)


def shrink(picture):
    """A picture of strip() as moved() compares it: every line of pixels, a quarter of the columns."""
    return numpy.asarray(picture.convert("L").resize((max(picture.width // 4, 1), picture.height)), dtype=numpy.float32)


def moved(before, now, high):
    """(how many pixels the list moved down, how unlike the two still are, 0 to 255). high: of the game's window."""
    most = min(round(FARTHEST * high), len(now) // 2)

    def unlike(by, step=1):
        a, b = (before[:len(before) - by], now[by:]) if by >= 0 else (before[-by:], now[:by])
        return float(numpy.abs(a[::step] - b[::step]).mean())
    if unlike(0) < 1:  # it stands, which is the usual
        return 0, unlike(0)
    best = min(range(-most, most + 1), key=lambda by: (unlike(by, 5), abs(by)))  # every shift, on a fifth of the lines
    return best, unlike(best)


class PriceTags(QWidget):
    def __init__(self, orbs=None):
        """orbs(text, size): the text as HTML with the pictures of the orbs."""
        super().__init__()
        self.setWindowFlags(Qt.WindowType.Tool | Qt.WindowType.FramelessWindowHint | Qt.WindowType.WindowStaysOnTopHint
                            | Qt.WindowType.WindowTransparentForInput | Qt.WindowType.WindowDoesNotAcceptFocus)
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground)
        self.setAttribute(Qt.WidgetAttribute.WA_ShowWithoutActivating)
        self.orbs = orbs or (lambda text, size: html.escape(text))
        self.rows, self.rates, self.loading = [], {}, False  # loading: newer prices are still to come
        self.shift, self.lost, self.note = 0, False, ""  # pixels the list moved since the rows were read; it cannot be told where they are
        self.game = (0, 0, 2560, 1440)
        self.turn, self.going = QTimer(self), QTimer(self)
        self.turn.timeout.connect(self.update)
        self.going.setSingleShot(True)
        self.going.timeout.connect(self.hide)

    def place(self, box):
        """Lies over the game's window. box: (left, top, width, height) in screen pixels."""
        self.game = left, top, wide, high = box
        for screen in QGuiApplication.screens():
            at, ratio = screen.geometry(), screen.devicePixelRatio()
            if 0 <= left + wide / 2 - at.x() < at.width() * ratio and 0 <= top + high / 2 - at.y() < at.height() * ratio:
                self.setGeometry(QRect(round(at.x() + (left - at.x()) / ratio), round(at.y() + (top - at.y()) / ratio), round(wide / ratio), round(high / ratio)))

    def show_choices(self, rows, rates, loading=False, shift=0):
        """rows: what poe2.items.remnants.choices() gives. loading: their prices are being read again."""
        self.rows, self.rates, self.loading, self.shift, self.lost, self.note = rows, rates, loading, shift, False, ""
        self.going.stop()
        self.draw()

    def show_reading(self):
        """Before anything is known."""
        self.rows, self.loading, self.note, self.shift, self.lost = [], True, "", 0, False
        self.going.stop()
        self.draw()

    def show_nothing(self, words):
        """Says for a moment why there are no prices."""
        self.rows, self.loading, self.note, self.shift, self.lost = [], False, words, 0, False
        self.going.start(NOTE * 1000)
        self.draw()

    def move_to(self, shift, lost=False):
        if (shift, lost) != (self.shift, self.lost):
            self.shift, self.lost = shift, lost
            self.update()

    def draw(self):
        turning = self.loading or any(row.get("gathering") for row in self.rows)
        if turning and not self.turn.isActive():
            self.turn.start(TURN)
        elif not turning:
            self.turn.stop()
        self.show()
        self.update()

    def hideEvent(self, event):
        self.turn.stop()
        super().hideEvent(event)

    def price(self, row, size=15):
        """What the tag of a row says, as rich text."""
        if row["low"] is None:
            return spinner(size) if self.loading or row.get("gathering") else "<span style='color:%s'>no price</span>" % DIM
        said = "%.2f ex" % row["low"] if row["high"] < 0.1 else money(row["low"], self.rates, True) if row["low"] == row["high"] else between(row["low"], row["high"], row["low"], self.rates)
        return self.orbs(said, size) + (" each" if row["count"] is None else "") + (" " + spinner(size - 3) if self.loading else "")

    def tags(self):
        """[(x, y of the middle, rich text, whether it is the best one)] in the pixels of the game's window, of the rows that are in the list."""
        high = self.game[3]
        if self.lost:
            return []
        if not self.rows:
            words = self.note and "<span style='color:%s'>%s</span>" % (DIM, html.escape(self.note))
            said = words or (spinner(20) if self.loading else "")
            return [(round((TEXT[2] + ASIDE) * high), round((TEXT[1] + 0.02) * high), said, False)] if said else []
        best = max((row["low"] for row in self.rows if row["low"] is not None), default=None)
        found, size = [], round(LETTERS * high / self.devicePixelRatioF())
        for row in self.rows:
            y = round(row["top"] + MIDDLE * high) + self.shift
            if not TEXT[1] * high <= y <= TEXT[3] * high:
                continue
            picture = "<img src='%s' width='%d' height='%d' style='vertical-align:middle'>&nbsp;" % (
                html.escape(QUrl.fromLocalFile(row["icon"]).toString()), size + 5, size + 5) if row.get("icon") else ""
            found.append((round(row["edge"] + ASIDE * high), y, picture + self.price(row, size), row["low"] is not None and row["low"] == best))
        return found

    def text(self):
        return "\n".join(words for _, _, words, _ in self.tags())

    def paintEvent(self, _):
        ratio = self.devicePixelRatioF()
        pen = QPainter(self)
        pen.setRenderHint(QPainter.RenderHint.Antialiasing)
        font = QFont(self.font())
        font.setPixelSize(max(round(LETTERS * self.game[3] / ratio), 11))
        font.setBold(True)
        for x, y, words, best in self.tags():
            said = QTextDocument()
            said.setDefaultFont(font)
            said.setDocumentMargin(0)
            said.setHtml("<span style='color:%s'>%s</span>" % (GOLD if best else WORDS, words))
            wide, tall = said.idealWidth(), said.size().height()
            said.setTextWidth(wide)
            back = QRectF(x / ratio, y / ratio - tall / 2 - 4, wide + 16, tall + 8)
            fill = QColor(BOX)
            fill.setAlpha(235)
            pen.setPen(QPen(QColor(GOLD if best else BRONZE), 2 if best else 1))
            pen.setBrush(fill)
            pen.drawRoundedRect(back, 3, 3)
            pen.save()
            pen.translate(back.x() + 8, back.y() + 4)
            said.drawContents(pen)
            pen.restore()
        pen.end()
