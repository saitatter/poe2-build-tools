"""The panel over the game for a price checked item: the item as the game shows it, the lines to search by, the price and the
cheapest listings.

A click on a modifier ticks it; the number beside it is the lowest roll that counts. The panel stays until it is closed or
another item is copied, can be dragged by any empty place and opens where it was left. It takes the keyboard only when you
click into it. Nothing is sent to the game.
"""
import calendar, contextlib, html, re, time

from PyQt6.QtCore import QPoint, Qt
from PyQt6.QtGui import QGuiApplication
from PyQt6.QtWidgets import QApplication, QFrame, QHBoxLayout, QLabel, QLineEdit, QVBoxLayout, QWidget

from poe2.app.look import BAD, GOLD, GOOD, MUTED, button, label
from poe2.app.plate import Plate
from poe2.items import affixes, stash_jobs
from poe2.items.items import parse
from poe2.items.stash_tab import age, money

WIDE, FIELD = 520, 60  # of the panel, and of the fields beside the item
SHOWN = 10  # listings
CURRENCIES = {"exalted": "ex", "divine": "div"}
MODES = (("Exact", 1.0, "Similar items must roll at least what yours rolls."),
         ("-10%", 0.9, "Similar items may roll 10% lower."),
         ("-20%", 0.8, "Similar items may roll 20% lower."))


def _plain(line):
    """A modifier without ranges and marks, to find the same line written two ways."""
    line = re.sub(r"\((?:-?[\d.]+--?[\d.]+|[a-z]+)\)", "", affixes.bare_words(line))
    return line.strip()


def offers_table(offers, now=None):
    """The listings as rich text. Seller names are words of other people: shown as they are, never read as anything else."""
    now, lines = now or time.time(), []
    for offer in offers[:SHOWN]:
        try:
            listed = age(max(0, now - calendar.timegm(time.strptime(offer["listed"], "%Y-%m-%dT%H:%M:%SZ"))))
        except ValueError:
            listed = ""
        cells = ("<b>%g %s</b>" % (offer["amount"], html.escape(CURRENCIES.get(offer["currency"], offer["currency"]))),
                 str(offer.get("ilvl") or ""), html.escape(offer["seller"]), listed)
        lines.append("<tr><td align='right'>%s</td><td align='right'>%s</td><td>%s</td><td align='right'>%s</td></tr>" % cells)
    head = "".join("<td align='%s'><span style='color:%s'>%s</span></td>" % (side, MUTED, name)
                   for name, side in (("Price", "right"), ("ilvl", "right"), ("Seller", "left"), ("Listed", "right")))
    return "<table width='100%%' cellspacing='0' cellpadding='2'><tr>%s</tr>%s</table>" % (head, "".join(lines))


class PricePanel(QFrame):
    def __init__(self, search, page):
        """search(text, chosen) and page(text, chosen) get [(modifier, lowest value or None)]."""
        super().__init__()  # no parent: it stays when the window of the app is minimized
        self.setWindowFlags(Qt.WindowType.Tool | Qt.WindowType.FramelessWindowHint | Qt.WindowType.WindowStaysOnTopHint)
        self.setAttribute(Qt.WidgetAttribute.WA_ShowWithoutActivating)
        self.setObjectName("side")
        self.setFixedWidth(WIDE)
        self.search, self.page = search, page
        self.item_text, self.rows, self.held = None, [], None  # rows: [modifier, line of the plate, field or None, what it rolls]
        outer = QVBoxLayout(self)
        outer.setContentsMargins(10, 8, 10, 10)
        outer.setSpacing(6)
        head = QHBoxLayout()
        head.addWidget(label("Click a modifier to search by it", "quiet"), 1)
        head.addWidget(button("", "withdrawn", "Closes this panel.", self.hide))
        outer.addLayout(head)
        across = QHBoxLayout()
        across.setSpacing(6)
        self.plate = Plate()
        self.plate.clicked = self.toggle
        across.addWidget(self.plate, 0, Qt.AlignmentFlag.AlignTop)
        self.fields = QWidget()
        self.fields.setFixedWidth(FIELD)
        across.addWidget(self.fields)
        outer.addLayout(across)
        modes = QHBoxLayout()
        self.modes = {}
        for name, share, help in MODES:
            made = button(name, None, help, lambda share=share: self.lower(share))
            made.setProperty("chip", "true")
            made.setCheckable(True)
            self.modes[share] = made
            modes.addWidget(made)
        outer.addLayout(modes)
        self.value, self.listings = QLabel(), QLabel()
        for made in (self.value, self.listings):
            made.setTextFormat(Qt.TextFormat.RichText)
            made.setWordWrap(True)
            outer.addWidget(made)
        self.value.setAlignment(Qt.AlignmentFlag.AlignCenter)
        foot = QHBoxLayout()
        foot.addWidget(button("Search", "again", "Asks the trade site for the price with the ticked modifiers.", lambda: self.run(self.search), main=True), 1)
        self.copy = button("Copy price", "copy", "Copies the price to ask as a note, to paste in the game.", lambda: QApplication.clipboard().setText(self.note))
        foot.addWidget(self.copy, 1)
        foot.addWidget(button("Open on trade site", "web", "Shows this search in your browser.", lambda: self.run(self.page)), 1)
        outer.addLayout(foot)

    def show_item(self, text, choices):
        """choices: what poe2.items.one.choices() gives for this item."""
        item = parse(text)
        rows = affixes.rows(text)
        self.item_text = text
        self.plate.marked = set()
        self.plate.show_item(item, rows, affixes.look(item, rows), 1.0, WIDE - FIELD - 26)
        for old in self.fields.findChildren(QLineEdit):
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
                least = QLineEdit(self.fields)
                least.setGeometry(0, round(lines[number][1]) - 1, FIELD, 22)
                least.setStyleSheet("padding: 0 4px")
                least.show()
            rolled = [float(n) for n in re.findall(r"\d+(?:\.\d+)?", mod)][:2]
            sign = -1 if (value or 0) < 0 else 1
            self.rows.append((mod, number, least, sign * sum(rolled) / len(rolled) if rolled else None))
            if ticked and item["rarity"] != "Unique":  # a unique is first searched by its name alone
                self.plate.marked.add(number)
        self.fields.setFixedHeight(self.plate.height())
        self.lower(0.8)
        self.listings.clear()
        self.listings.hide()
        self.copy.setEnabled(False)
        self.stack, self.note = item["stack"], ""
        self.value.setText("Searching the trade site...")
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

    def say(self, words):
        self.value.setText(words)
        self.adjustSize()

    def show_price(self, entry, rates):
        price, worth = entry.get("price") or {}, entry.get("worth")
        offers = price.get("offers") or []
        self.listings.setText(offers_table(offers) if offers else "")
        self.listings.setVisible(bool(offers))
        self.copy.setEnabled(worth is not None)
        if worth is None:
            return self.say("<span style='color:%s'>No price known.</span><br>%s" % (BAD, "Try fewer modifiers." if self.rows else "Check it by hand."))
        lines = ["<span style='color:%s; font-size:20px; font-weight:600'>about %s</span>" % (GOOD, money(worth, rates))]
        self.note = stash_jobs.price_note(worth, rates)
        count, orb = stash_jobs.ask_in(worth, rates)
        lines.append("<b>%s for %d %s</b>" % ("List the stack of %d" % self.stack if self.stack > 1 else "List it", count, orb))
        if price.get("matches"):
            matches = price["matches"]
            lines.append("cheapest %s | %s listings | reliability: %s" % (
                money(price.get("low"), rates), matches, "low" if matches < 4 else "moderate" if matches < 20 else "good"))
        lines.append("<span style='color:%s'>%s</span>" % (GOLD if not offers else MUTED, " | ".join(filter(None, [
            price.get("how"), "searched " + age(time.time() - price["at"]) if price.get("at") else "",
            "" if offers else "press Search for the listings"]))))
        self.say("<br>".join(lines))

    def open(self):
        if not self.isVisible():
            room = QGuiApplication.primaryScreen().availableGeometry()
            kept = stash_jobs.options().get("panel")
            place = QPoint(*kept) if isinstance(kept, list) and len(kept) == 2 else room.topLeft() + QPoint(20, 40)
            if not any(screen.availableGeometry().contains(place) for screen in QGuiApplication.screens()):
                place = room.topLeft() + QPoint(20, 40)
            self.move(place)
        self.adjustSize()
        self.show()
        self.raise_()

    def text(self):
        return "\n".join([self.plate.text(), self.value.text(), self.listings.text()])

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
                stash_jobs.remember(panel=[self.x(), self.y()])
