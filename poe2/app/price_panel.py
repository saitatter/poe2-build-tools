"""The panel over the game for a price checked item: the item as the game shows it, the lines to search by, the price and the
cheapest listings.

A click on a modifier lights it up; the number beside it is the lowest roll that counts. A click beside the panel closes it, and
so does another window in front, the app itself included. It can be dragged by any empty place and opens where it was left. It takes
the keyboard only when you click into it. Nothing is sent to the game: a click beside the panel is only noticed, and the game gets it.
"""
import base64, calendar, contextlib, functools, html, re, time

from PyQt6.QtCore import QBuffer, QIODevice, QPoint, QPointF, QRectF, Qt, QTimer, QUrl, QVariantAnimation
from PyQt6.QtGui import QBrush, QColor, QCursor, QFontMetricsF, QGuiApplication, QLinearGradient, QPainter, QPen, QPixmap, QPolygonF, QTextDocument
from PyQt6.QtWidgets import QAbstractButton, QApplication, QFrame, QHBoxLayout, QLabel, QLineEdit, QVBoxLayout, QWidget

from poe2.app import overlay
from poe2.app.look import BAD, GOLD, GOOD, explain, icon
from poe2.app.plate import Plate
from poe2.core import config
from poe2.items import affixes, stash_jobs
from poe2.items.items import parse
from poe2.items.stash_tab import age, money

WIDE, NARROW, FIELD = 560, 440, 62  # of the panel, also without fields, and of the fields on the item
LOOK = 50  # milliseconds between two looks at the mouse, while the panel is open
NIGHT, BOX, LINE, BRONZE, WORDS, DIM = "#0b0a09", "#14120f", "#3b3226", "#8d7446", "#e6dcc6", "#938a7a"
STYLE = """
QLabel { color: %s; background: transparent; }
QLineEdit { background: #1b1916; color: %s; border: 1px solid %s; border-radius: 2px; padding: 0 5px; font-size: 13px; selection-background-color: %s; }
QLineEdit:hover, QLineEdit:focus { border-color: %s; }
QToolTip { background: #1b1916; color: %s; border: 1px solid %s; padding: 6px; }
""" % (WORDS, WORDS, LINE, LINE, BRONZE, WORDS, BRONZE)
SHOWN = 10  # listings
ART = 22    # pixels of the picture of a choice of a remnant
SPIN, STEPS, TURN = "\x01", 12, 80  # stands for the spinner in words; its pictures of one round; milliseconds for each
CURRENCIES = {"exalted": "ex", "divine": "div"}
MODES = (("Exact", 1.0, "Similar items must roll at least what yours rolls."),
         ("-10%", 0.9, "Similar items may roll 10% lower."),
         ("-20%", 0.8, "Similar items may roll 20% lower."))


def _plain(line):
    """A modifier without ranges and marks, to find the same line written two ways."""
    line = re.sub(r"\((?:-?[\d.]+--?[\d.]+|[a-z]+)\)", "", affixes.bare_words(line))
    return line.strip()


def listed_at(offer):
    """Seconds since 1970, or None."""
    try:
        return calendar.timegm(time.strptime(offer["listed"], "%Y-%m-%dT%H:%M:%SZ"))
    except ValueError:
        return None


# of the table of listings: (name, side, what it is sorted by, whether the first click puts the highest first)
COLUMNS = {"price": ("Price", "right", lambda offer: offer["worth"], False), "ilvl": ("ilvl", "right", lambda offer: offer.get("ilvl") or 0, True),
           "seller": ("Seller", "left", lambda offer: offer["seller"].lower(), False), "listed": ("Listed", "right", lambda offer: -(listed_at(offer) or 0), False)}


@functools.lru_cache(maxsize=None)
def _arc(step, size):
    """One picture of the spinner, as rich text."""
    picture = QPixmap(size * 2, size * 2)  # drawn large, shown small: smooth on a scaled screen too
    picture.fill(Qt.GlobalColor.transparent)
    pen = QPainter(picture)
    pen.setRenderHint(QPainter.RenderHint.Antialiasing)
    ring = QRectF(3, 3, size * 2 - 6, size * 2 - 6)
    pen.setPen(QPen(QColor(LINE), 4))
    pen.drawEllipse(ring)
    pen.setPen(QPen(QColor("#d8bd84"), 4, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap))
    pen.drawArc(ring, -step * 360 * 16 // STEPS, 100 * 16)
    pen.end()
    kept = QBuffer()
    kept.open(QIODevice.OpenModeFlag.WriteOnly)
    picture.save(kept, "PNG")
    return "<img src='data:image/png;base64,%s' width='%d' height='%d' style='vertical-align:middle'>" % (base64.b64encode(bytes(kept.data())).decode(), size, size)


def spinner(size=14):
    """The spinner as it stands now."""
    return _arc(int(time.monotonic() * 1000 / TURN) % STEPS, size)


@functools.lru_cache(maxsize=None)
def _nothing():
    """A clear picture, so that a row without one is as high as the others."""
    picture = QPixmap(1, 1)
    picture.fill(Qt.GlobalColor.transparent)
    kept = QBuffer()
    kept.open(QIODevice.OpenModeFlag.WriteOnly)
    picture.save(kept, "PNG")
    return "data:image/png;base64," + base64.b64encode(bytes(kept.data())).decode()


def art(path):
    """The picture of a choice as rich text; a clear one of the same size without it."""
    address = QUrl.fromLocalFile(path).toString() if path else _nothing()
    return "<img src='%s' width='%d' height='%d'>" % (html.escape(address), ART, ART)


def in_order(offers, rates, by, down):
    """The listings sorted by a column. Those kept from before have no value in exalted: it comes from the rates."""
    each = {"exalted": 1.0, "divine": rates.get("divine"), "chaos": rates.get("chaos")}
    known = [offer if "worth" in offer else dict(offer, worth=offer["amount"] * (each.get(offer["currency"]) or 0)) for offer in offers]
    return sorted(known, key=COLUMNS[by][2], reverse=down)


def offers_table(offers, orbs, by="price", down=False, now=None):
    """The listings as rich text, prices with the pictures of orbs() where there are some. Seller names are words of other people: shown as they are, never read as anything else."""
    now, lines = now or time.time(), []
    for offer in offers[:SHOWN]:
        when = listed_at(offer)
        listed = "" if when is None else age(max(0, now - when))
        cells = ("<b>%s</b>" % orbs("%g %s" % (offer["amount"], CURRENCIES.get(offer["currency"], offer["currency"])), 15),
                 str(offer.get("ilvl") or ""), html.escape(offer["seller"]), listed)
        lines.append("<tr><td align='right'>%s</td><td align='right'>%s</td><td>%s</td><td align='right'>%s</td></tr>" % cells)
    head = "".join("<td align='%s'><a href='%s' style='color:%s; text-decoration:none'>%s%s</a></td>" % (
        side, key, WORDS if key == by else DIM, name, ("" if key != by else " \u25bc" if down else " \u25b2")) for key, (name, side, _, _) in COLUMNS.items())
    return "<table width='100%%' cellspacing='0' cellpadding='4'><tr>%s</tr>%s</table>" % (head, "".join(lines))


def between(low, high, worth, rates):
    """Both ends of the listed prices, in the orb the price itself is said in."""
    orb = money(worth, rates, True).rsplit(" ", 1)[1]
    each = rates.get({"div": "divine", "chaos": "chaos"}.get(orb)) or 1.0
    ends = ["%.2g" % (end / each) if end / each < 10 else "%.0f" % (end / each) for end in (low, high) if end]
    return " to ".join(dict.fromkeys(ends)) + " " + orb


def diamond(pen, x, y, size, edge, inside=None):
    pen.setPen(QPen(QColor(edge), 1.2))
    pen.setBrush(QBrush(QColor(inside)) if inside else Qt.BrushStyle.NoBrush)
    pen.drawPolygon(QPolygonF([QPointF(x - size, y), QPointF(x, y - size), QPointF(x + size, y), QPointF(x, y + size)]))


class Drawn(QAbstractButton):
    """A button that is only words, with a diamond before them when it is a choice, or an icon."""

    def __init__(self, words, help, command, glyph=None, choice=False):
        super().__init__()
        self.setText(words)
        self.setCheckable(choice)
        self.choice, self.glyph, self.rich = choice, glyph, None
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.setFocusPolicy(Qt.FocusPolicy.NoFocus)
        self.setAttribute(Qt.WidgetAttribute.WA_Hover)
        self.clicked.connect(lambda _=False: command())
        explain(self, words, help)
        font = self.font()
        font.setPixelSize(13)
        self.setFont(font)
        self.fit(QFontMetricsF(font).horizontalAdvance(words))

    def fit(self, wide):
        self.setFixedSize(round(wide) + (28 if self.text() else 0) + (24 if self.choice or self.glyph else 0), 26)

    def show_rich(self, words):
        """These words, as HTML, in the place of the plain ones; None: the plain ones again."""
        self.rich = None
        wide = QFontMetricsF(self.font()).horizontalAdvance(self.text())
        if words:
            self.rich = QTextDocument()
            self.rich.setDefaultFont(self.font())
            self.rich.setDocumentMargin(0)
            self.words = words
            self.rich.setHtml(words)
            wide = self.rich.idealWidth()
        self.fit(wide)
        self.update()

    def paintEvent(self, _):
        pen = QPainter(self)
        pen.setRenderHint(QPainter.RenderHint.Antialiasing)
        lit = self.isEnabled() and (self.isChecked() or self.underMouse())
        colour = WORDS if lit else DIM if self.isEnabled() else "#4b463d"
        if self.choice:
            diamond(pen, 14, 13, 6.5, BRONZE if not lit else "#d8bd84")
            if self.isChecked():
                diamond(pen, 14, 13, 2.5, "#f4e3b8", "#f4e3b8")
        elif self.glyph:
            icon(self.glyph, colour).paint(pen, 5, 6, 14, 14)
        if self.rich:
            self.rich.setHtml("<span style='color:%s'>%s</span>" % (colour, self.words))
            pen.translate(26, (26 - self.rich.size().height()) / 2)
            self.rich.drawContents(pen)
            pen.end()
            return
        pen.setPen(QColor(colour))
        pen.drawText(QRectF(26 if self.choice or self.glyph else 12, 0, self.width(), 26), int(Qt.AlignmentFlag.AlignLeft | Qt.AlignmentFlag.AlignVCenter), self.text())
        pen.end()


class Ornate(QAbstractButton):
    """The large button: a double bronze frame with a diamond on each end, and a line below that runs while a search does."""

    def __init__(self, words, help, command):
        super().__init__()
        self.setText(words)
        self.setFixedHeight(48)
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.setFocusPolicy(Qt.FocusPolicy.NoFocus)
        self.setAttribute(Qt.WidgetAttribute.WA_Hover)
        self.clicked.connect(lambda _=False: command())
        self.step, self.clock = 0.0, QTimer(self)
        self.clock.timeout.connect(self.go_on)
        explain(self, words, help)

    def busy(self, on):
        if on and not self.clock.isActive():
            self.step = 0.0
            self.clock.start(40)
        elif not on:
            self.clock.stop()
        self.update()

    def go_on(self):
        self.step = (self.step + 0.012) % 1.0
        self.update()

    def paintEvent(self, _):
        pen, wide = QPainter(self), self.width()
        pen.setRenderHint(QPainter.RenderHint.Antialiasing)
        lit = self.underMouse()
        body = QRectF(8.5, 1.5, wide - 17, 37)
        fill = QLinearGradient(0, 0, 0, 40)
        fill.setColorAt(0, QColor("#2b241a" if lit else "#1d1914"))
        fill.setColorAt(1, QColor("#1a150f" if lit else "#110f0c"))
        pen.setPen(QPen(QColor("#d8bd84" if lit else BRONZE), 1))
        pen.setBrush(fill)
        pen.drawRect(body)
        pen.setPen(QPen(QColor(LINE), 1))
        pen.setBrush(Qt.BrushStyle.NoBrush)
        pen.drawRect(body.adjusted(3, 3, -3, -3))
        for x in (8.5, wide - 8.5):
            diamond(pen, x, 20, 8, BRONZE, NIGHT)
            diamond(pen, x, 20, 3, "#d8bd84", BRONZE)
        font = self.font()
        font.setPixelSize(15)
        font.setBold(True)
        pen.setFont(font)
        pen.setPen(QColor("#fff4d8" if lit else WORDS))
        pen.drawText(body, int(Qt.AlignmentFlag.AlignCenter), self.text())
        if self.clock.isActive():
            long = (wide - 17) * 0.3
            x = 8.5 + (wide - 17 + long) * self.step - long
            pen.setClipRect(QRectF(8.5, 42, wide - 17, 4))
            pen.fillRect(QRectF(x, 43, long, 2), QColor("#d8bd84"))
        pen.end()


class OverGame(QFrame):
    """A window over the game that does not take its keyboard. It is closed by a click beside it, and by another window in front."""
    kept = "panel"  # the option with the place where it was left

    def __init__(self, title):
        super().__init__()  # no parent: it stays when the window of the app is minimized
        self.setWindowFlags(Qt.WindowType.Tool | Qt.WindowType.FramelessWindowHint | Qt.WindowType.WindowStaysOnTopHint)
        self.setAttribute(Qt.WidgetAttribute.WA_ShowWithoutActivating)
        self.setStyleSheet(STYLE)
        self.held = None
        self.over, self.down = 0, False  # the window it was opened over; whether a mouse button was down at the last look
        self.eyes = QTimer(self)
        self.eyes.timeout.connect(self.look_around)
        self.inside = QVBoxLayout(self)
        self.inside.setContentsMargins(12, 0, 12, 10)
        self.inside.setSpacing(8)
        head = QHBoxLayout()
        head.setContentsMargins(0, 4, 0, 0)
        name = QLabel("<span style='color:%s'>%s</span> <span style='color:%s'>(%s)</span>" % (DIM, title, WORDS, html.escape(config.LEAGUE)))
        name.setAlignment(Qt.AlignmentFlag.AlignCenter)
        head.addSpacing(26)
        head.addWidget(name, 1)
        head.addWidget(Drawn("", "Closes this panel. A click beside it does the same.", self.hide, "withdrawn"))
        self.inside.addLayout(head)

    def usual(self, room):
        """Where it opens as long as nobody moved it. room: the free part of the screen."""
        return room.topLeft() + QPoint(20, 40)

    def boxed(self):
        """A place for rich text."""
        made = QLabel()
        made.setTextFormat(Qt.TextFormat.RichText)
        made.setWordWrap(True)
        made.setStyleSheet("background: %s; border: 1px solid %s; padding: 8px 10px" % (BOX, LINE))
        self.inside.addWidget(made)
        return made

    def paintEvent(self, _):
        pen, wide, high = QPainter(self), self.width(), self.height()
        shade = QLinearGradient(0, 0, 0, high)
        for at, colour in ((0, "#1a1612"), (0.08, NIGHT), (1, "#100e0c")):
            shade.setColorAt(at, QColor(colour))
        pen.fillRect(self.rect(), shade)
        pen.setPen(QColor(BRONZE))
        pen.drawRect(0, 0, wide - 1, high - 1)
        pen.setPen(QColor("#241f18"))
        pen.drawRect(1, 1, wide - 3, high - 3)
        pen.setPen(QColor(LINE))
        pen.drawLine(1, 33, wide - 2, 33)
        pen.end()

    def open(self):
        if not self.isVisible():
            room = QGuiApplication.primaryScreen().availableGeometry()
            kept = stash_jobs.options().get(self.kept)
            place = QPoint(*kept) if isinstance(kept, list) and len(kept) == 2 else self.usual(room)
            if not any(screen.availableGeometry().contains(place) for screen in QGuiApplication.screens()):
                place = self.usual(room)
            self.move(place)
        self.adjustSize()
        window = overlay.front()[0]
        if window != int(self.winId()):  # else it is in front itself, over the same window as before
            self.over = window
        overlay.pressed()  # a click from before does not count
        self.down = False
        self.show()
        self.raise_()
        self.eyes.start(LOOK)

    def look_around(self):
        """Closes the panel after a click beside it, and when another window comes to the front."""
        if QApplication.activePopupWidget():  # the menu of a field
            return
        window, _ = overlay.front()
        before, self.down = self.down, overlay.pressed()
        beside = self.down and not before and not self.frameGeometry().contains(QCursor.pos()) and not self.belongs(QCursor.pos())
        if beside or window and window not in (self.over, int(self.winId())):
            self.hide()

    def belongs(self, at):
        """Whether a click here, beside the panel, is part of using it."""
        return False

    def hideEvent(self, event):
        self.eyes.stop()
        super().hideEvent(event)

    # -- dragged by any empty place
    def mousePressEvent(self, event):
        self.held = event.globalPosition().toPoint() - self.pos()

    def mouseMoveEvent(self, event):
        if self.held is not None:
            self.move(event.globalPosition().toPoint() - self.held)

    def mouseReleaseEvent(self, _):
        if self.held is not None:
            self.held = None
            with contextlib.suppress(OSError):  # else it opens in the usual place
                stash_jobs.remember(**{self.kept: [self.x(), self.y()]})


class PricePanel(OverGame):
    def __init__(self, search, page, orbs=None):
        """search(text, chosen) and page(text, chosen) get [(modifier, lowest value or None)]. orbs(text, size): the text as HTML with
        the pictures of the orbs."""
        super().__init__("Price check")
        self.setFixedWidth(WIDE)
        self.search, self.page, self.orbs = search, page, orbs or (lambda text, size: html.escape(text))
        self.meanwhile = None  # (entry, rates, words): what was known before the search that runs
        self.item_text, self.rows = None, []  # rows: [modifier, line of the plate, field or None, what it rolls]
        outer = self.inside
        self.words, self.turn = "", QTimer(self)
        self.turn.timeout.connect(self.draw_words)
        self.plate = Plate()
        self.plate.clicked = self.toggle
        outer.addWidget(self.plate)
        self.choice = QWidget()
        modes = QHBoxLayout(self.choice)
        modes.setContentsMargins(0, 0, 0, 0)
        modes.addStretch(1)
        self.modes = {}
        for name, share, help in MODES:
            self.modes[share] = made = Drawn(name, help, lambda share=share: self.lower(share), choice=True)
            modes.addWidget(made)
        modes.addStretch(1)
        outer.addWidget(self.choice)
        self.value, self.listings = self.boxed(), self.boxed()
        self.listings.setToolTip("Click a heading to sort by it, again to turn the order round.")
        self.listings.linkActivated.connect(self.sort_by)
        by = stash_jobs.options().get("offers_by")
        self.by, self.down = by if isinstance(by, list) and len(by) == 2 and by[0] in COLUMNS else ("price", False)
        self.offers, self.rates = [], {}
        self.value.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self.go = Ornate("Search", "Asks the trade site for the price with the lit modifiers.", lambda: self.run(self.search))
        outer.addWidget(self.go)
        foot = QHBoxLayout()
        foot.addStretch(1)
        self.copy = Drawn("Copy price", "Copies the price to ask as a note, to paste in the game.", lambda: QApplication.clipboard().setText(self.note), "copy")
        foot.addWidget(self.copy)
        self.site = Drawn("Open on trade site", "Shows this search in your browser.", lambda: self.run(self.page), "web")
        foot.addWidget(self.site)
        foot.addStretch(1)
        outer.addLayout(foot)

    def show_item(self, text, choices):
        """choices: what poe2.items.one.choices() gives for this item."""
        item = parse(text)
        rows = affixes.rows(text)
        self.item_text = text
        self.plate.marked = set()
        numbered, orb = any(value is not None for _, value, _ in choices), item["rarity"] == "Currency"
        wide = WIDE if numbered else NARROW
        self.setFixedWidth(wide)
        self.plate.show_item(item, rows, affixes.look(item, rows), 1.0, wide - 24, FIELD + 4 if numbered else 0)
        self.choice.setVisible(numbered)
        for made in (self.go, self.site):  # an orb is sold on the currency exchange, not by a search
            made.setVisible(not orb)
        for old in self.plate.findChildren(QLineEdit):
            old.hide()
            old.deleteLater()
        lines = self.plate.lines()
        numbers = {_plain(line): n for n, (line, _, _) in enumerate(lines)}
        self.rows = []
        for mod, value, ticked in choices:
            number = numbers.get(_plain(mod))
            if number is None:
                continue
            least = None
            if value is not None:
                least = QLineEdit(self.plate)
                least.setGeometry(wide - 24 - FIELD, round(lines[number][1]) - 1, FIELD, 22)
                least.setPlaceholderText("min")
                least.show()
            rolled = [float(n) for n in re.findall(r"\d+(?:\.\d+)?", mod)][:2]
            sign = -1 if (value or 0) < 0 else 1
            self.rows.append((mod, number, least, sign * sum(rolled) / len(rolled) if rolled else None))
            if ticked and item["rarity"] != "Unique":  # a unique is first searched by its name alone
                self.plate.marked.add(number)
        self.lower(0.8)
        self.listings.clear()
        self.listings.hide()
        self.copy.setEnabled(False)
        self.copy.show_rich(None)
        self.stack, self.note, self.meanwhile = item["stack"], "", None
        self.searching("Searching the trade site...")
        self.open()

    def toggle(self, number):
        if any(row[1] == number for row in self.rows):
            self.plate.marked ^= {number}
            self.plate.update()

    def lower(self, share):
        """Writes the lowest rolls that count: this share of what the item rolls."""
        for _, _, least, rolled in self.rows:
            if least is not None and rolled is not None:
                least.setText("%g" % round(rolled * (share if rolled > 0 else 2 - share), 2))
        for other, made in self.modes.items():
            made.setChecked(other == share)

    def chosen(self):
        """[(modifier, lowest value or None)] of the ticked ones; ValueError for a field that is not a number."""
        return [(mod, float(least.text().strip().replace(",", ".")) if least is not None and least.text().strip() else None)
                for mod, number, least, _ in self.rows if number in self.plate.marked]

    def run(self, then):
        try:
            chosen = self.chosen()
        except ValueError:
            return self.say("A lowest roll has to be a number.")
        then(self.item_text, chosen)

    def searching(self, words):
        """The same as say(), while an answer is still to come."""
        if self.meanwhile:
            entry, rates, _ = self.meanwhile
            self.show_price(entry, rates, words)
        else:
            self.say("%s %s" % (SPIN, words))
        self.go.busy(True)

    def say(self, words):
        self.go.busy(False)
        self.value.setToolTip("")
        self.words = words
        self.draw_words()
        if SPIN in words:
            self.turn.start(TURN)
        else:
            self.turn.stop()
        self.adjustSize()

    def draw_words(self):
        self.value.setText(self.words.replace(SPIN, spinner()))

    def show_price(self, entry, rates, still=None):
        """still: what is said while a search goes on; the price is then only what was known before it."""
        self.meanwhile = (entry, rates, still) if still else None
        price, worth = entry.get("price") or {}, entry.get("worth")
        offers = price.get("offers") or []
        self.offers, self.rates = offers, rates
        self.fill()
        self.listings.setVisible(bool(offers))
        self.copy.setEnabled(worth is not None)
        if worth is None:
            return self.say("<span style='color:%s'>No price known.</span><br>%s" % (BAD, "Try fewer modifiers." if self.rows else "Check it by hand."))
        self.note = stash_jobs.price_note(worth, rates)
        self.copy.show_rich("Copy " + self.orbs("%d %s" % self.asked(worth, rates), 16))
        parts, matches = [], price.get("matches")
        if self.stack > 1:
            parts.append("%d \u00d7 %s" % (self.stack, self.orbs(money(worth / self.stack, rates, True), 14)))
        if price.get("low"):
            parts.append(self.orbs(between(price["low"], price.get("high"), worth, rates), 14))
        if matches:
            sure = 0 if matches < 4 else 1 if matches < 20 else 2
            parts.append("<span style='color:%s'>%s listings</span>" % ((BAD, GOLD, GOOD)[sure], matches))
        if entry.get("grade"):
            parts.append("score <b>%d</b>" % entry["grade"]["score"])
        if still:
            parts = ["%s <span style='color:%s'>%s</span>" % (SPIN, DIM, html.escape(still))]
        self.say("<span style='font-size:22px; font-weight:600'>%s%s</span>%s" % ("\u2248 " if still else "", self.orbs(money(worth, rates, True), 24), "<br>" + " &nbsp;\u00b7&nbsp; ".join(parts) if parts else ""))
        # what is only looked up now and then waits under the mouse
        self.value.setToolTip("\n".join(filter(None, [
            "List %s for %d %s." % ("the stack of %d" % self.stack if self.stack > 1 else "it", *stash_jobs.ask_in(worth, rates)),
            "Compared by: " + price["how"] if price.get("how") else "", "Searched " + age(time.time() - price["at"]) if price.get("at") else "",
            "The colour of the listings says how sure the price is: green from 20 on, red under 4." if matches else "",
            "The score is what its modifiers were worth so far, 0 to 100." if entry.get("grade") else "",
            "" if offers or self.go.isHidden() else "Press Search for the listings."])))

    def fill(self):
        self.listings.setText(offers_table(in_order(self.offers, self.rates, self.by, self.down), self.orbs, self.by, self.down) if self.offers else "")

    def sort_by(self, column):
        """A click on a heading of the listings. The order is kept for the next items."""
        self.by, self.down = column, not self.down if column == self.by else COLUMNS[column][3]
        self.fill()
        with contextlib.suppress(OSError):
            stash_jobs.remember(offers_by=[self.by, self.down])

    @staticmethod
    def asked(worth, rates):
        count, orb = stash_jobs.ask_in(worth, rates)
        return count, CURRENCIES.get(orb, orb)

    def hideEvent(self, event):
        self.turn.stop()
        self.go.busy(False)
        super().hideEvent(event)

    def text(self):
        return "\n".join([self.plate.text(), self.value.text(), self.listings.text()])


def scrolled_by(old, new):
    """How many rows the list in the game was scrolled between two readings, 0 when that cannot be told."""
    names = lambda rows: [(row["name"], row["count"]) for row in rows]
    old, new = names(old), names(new)
    fits = {}
    for by in range(1 - len(new), len(old)):
        both = [(a, b) for a, b in zip(old[max(by, 0):], new[max(-by, 0):])]
        fits[by] = sum(a == b for a, b in both)
    best = max(fits, key=lambda by: (fits[by], -abs(by)), default=0)
    return best if fits.get(best, 0) >= 2 else 0


class Slide(QWidget):
    """Lies over a table for a moment and moves the rows from where they were to where they are."""

    def __init__(self, table, before, after, by, rows):
        super().__init__(table)
        self.before, self.after, self.done = before, after, 0.0
        high = after.height() / after.devicePixelRatio()
        head = table.fontMetrics().height() + 8  # the headings, with no picture
        line = (high - 18 - head) / max(rows, 1)  # 8 of padding and 1 of border on each side
        self.top, self.way = round(9 + head), by * line
        self.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents)
        self.setGeometry(table.rect())
        self.run = QVariantAnimation(self)
        self.run.setDuration(180)
        self.run.setStartValue(0.0)
        self.run.setEndValue(1.0)
        self.run.valueChanged.connect(self.step)
        self.run.finished.connect(self.deleteLater)
        self.run.start()
        self.show()

    def step(self, done):
        self.done = 1 - (1 - done) ** 3  # it slows down as it arrives
        self.update()

    def paintEvent(self, _):
        pen = QPainter(self)
        pen.drawPixmap(0, 0, self.after)  # the frame and the headings
        pen.setClipRect(1, self.top, self.width() - 2, self.height() - self.top - 1)
        pen.fillRect(self.rect(), QColor(BOX))
        pen.drawPixmap(0, round(-self.way * self.done), self.before)
        pen.drawPixmap(0, round(self.way * (1 - self.done)), self.after)
        pen.end()


class ChoicesPanel(OverGame):
    """What each choice of a remnant is worth, beside the list in the game. It has the order of the game until a heading is clicked."""
    kept = "choices_panel"

    def __init__(self, orbs=None):
        super().__init__("Remnant choices")
        self.setFixedWidth(NARROW)
        self.orbs = orbs or (lambda text, size: html.escape(text))
        self.rows, self.rates, self.loading = [], {}, False  # loading: newer prices are still to come
        self.sorted = bool(stash_jobs.options().get("choices_by_price"))
        self.table = self.boxed()
        self.table.setToolTip("Prices of poe.ninja, for the whole stack. Click a heading to sort.\n"
                              "The list in the game does not say the level of a gem: the range is that of the levels which drop in maps.")
        self.table.linkActivated.connect(self.sort_by)
        self.turn = QTimer(self)
        self.turn.timeout.connect(self.fill)

    def usual(self, room):
        """Right of the list, which the game draws as wide as half the height of the screen."""
        screen = QGuiApplication.primaryScreen().geometry()
        return screen.topLeft() + QPoint(round(screen.height() * 0.55), 40)

    def show_reading(self):
        """Before anything is known."""
        self.rows, self.loading = [], True
        self.fill()
        self.open()

    def show_choices(self, rows, rates, loading=False):
        """rows: what poe2.items.remnants.choices() gives. loading: their prices are being read again."""
        by = scrolled_by(self.rows, rows) if self.isVisible() and not self.sorted else 0
        for old in self.table.findChildren(Slide):
            old.hide()
            old.deleteLater()
        before = self.table.grab() if by else None
        self.rows, self.rates, self.loading = rows, rates, loading
        self.fill()
        self.open()
        if by:
            self.layout().activate()
            Slide(self.table, before, self.table.grab(), by, len(rows))

    def belongs(self, at):
        """The list in the game, where the user drags to scroll it: it takes the left of the screen, a little over half as wide as that is high."""
        screen = QGuiApplication.primaryScreen().geometry()
        return at.x() - screen.left() < screen.height() * 0.55

    def show_nothing(self, words):
        """Says why there are no choices, instead of going away."""
        self.rows, self.loading = [], False
        self.turn.stop()
        self.table.setText("<span style='color:%s'>%s</span>" % (DIM, html.escape(words)))
        self.open()

    def hideEvent(self, event):
        self.turn.stop()
        super().hideEvent(event)

    def sort_by(self, column):
        self.sorted = column == "price"
        self.fill()
        with contextlib.suppress(OSError):
            stash_jobs.remember(choices_by_price=self.sorted)

    def price(self, row):
        if row["low"] is None:
            return spinner() if self.loading or row.get("gathering") else "<span style='color:%s'>no price</span>" % DIM
        said = "%.2f ex" % row["low"] if row["high"] < 0.1 else money(row["low"], self.rates, True) if row["low"] == row["high"] else between(row["low"], row["high"], row["low"], self.rates)
        return self.orbs(said, 15) + (" each" if row["count"] is None else "") + (" " + spinner(12) if self.loading else "")

    def fill(self):
        turning = self.loading or any(row.get("gathering") for row in self.rows)
        if turning and not self.turn.isActive():
            self.turn.start(TURN)
        elif not turning:
            self.turn.stop()
        if self.loading and not self.rows:  # nothing is read yet
            self.table.setText("<p align='center'>%s</p>" % spinner(28))
            return self.adjustSize()
        numbered = list(enumerate(self.rows, 1))
        best = max((row["low"] for row in self.rows if row["low"] is not None), default=None)
        if self.sorted:
            numbered.sort(key=lambda pair: -1 if pair[1]["low"] is None else pair[1]["low"], reverse=True)
        lines = []
        for number, row in numbered:
            colour = GOLD if row["low"] is not None and row["low"] == best else WORDS
            cell = "<td style='vertical-align:middle; color:%s'%s>%s</td>"
            lines.append("<tr>%s%s%s%s</tr>" % (cell % (DIM, " align='right'", number), cell % (colour, "", art(row.get("icon"))),
                                               cell % (colour, "", html.escape("%s\u00d7 %s" % (row["count"] or "?", row["name"]))),
                                               cell % (colour, " align='right'", "<b>%s</b>" % self.price(row))))
        head = "".join("<td align='%s'><a href='%s' style='color:%s; text-decoration:none'>%s</a></td>" % (side, key, WORDS if lit else DIM, name + (mark if lit else ""))
                       for key, name, side, lit, mark in (("game", "#", "right", not self.sorted, ""), ("game", "", "left", False, ""), ("game", "Reward", "left", False, ""),
                                                          ("price", "Price", "right", self.sorted, " \u25bc")))
        self.table.setText("<table width='100%%' cellspacing='0' cellpadding='4'><tr>%s</tr>%s</table>" % (head, "".join(lines)))
        self.adjustSize()
