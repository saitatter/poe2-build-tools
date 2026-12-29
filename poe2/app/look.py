"""How the app looks: colours, style sheet, icons, and the small widgets that every page uses."""
import functools, html, os, re

from PyQt6.QtCore import QRectF, QSize, Qt, QUrl
from PyQt6.QtGui import QColor, QFont, QFontDatabase, QFontMetrics, QIcon, QImage, QPainter, QPixmap
from PyQt6.QtWidgets import QFrame, QLabel, QPushButton, QSizePolicy, QWidget, QWidgetAction

from poe2.core import config
from poe2.items.stash_paint import BACK, MUTED, PRICE, TEXT  # noqa: F401 - the style sheet takes its colours from here

SIDE, PANEL, FIELD, EDGE, GOLD, INK = "#0e0f12", "#1c1e23", "#2a2d34", "#353944", "#d9a441", "#1a1a1a"
DONE = "#6b5322"  # the filled part of the progress: dark enough for the words on it
OFF = "#565b66"
GOOD, BAD = "#8fdc8f", "#ff9a80"

STYLE = """
* { font-family: "Segoe UI"; font-size: 13px; color: %(TEXT)s; outline: none; }
QMainWindow, QDialog, #page, QStackedWidget { background: %(BACK)s; }
#side { background: %(SIDE)s; border-right: 1px solid %(EDGE)s; }
#brand { color: %(GOLD)s; font-size: 15px; font-weight: 600; }
#panel, #bar { background: %(PANEL)s; }
#item { background: #0a0a0c; border: 1px solid #6b4f24; }
#item QTextBrowser { background: #0a0a0c; }
#card { background: %(PANEL)s; border: 1px solid %(EDGE)s; border-radius: 6px; }
#quiet { color: %(MUTED)s; }
#head { color: %(GOLD)s; font-size: 11px; font-weight: 600; }
#title { font-size: 20px; font-weight: 600; }
#strong { font-weight: 600; }
QLabel { background: transparent; }
QPushButton { background: %(FIELD)s; border: 1px solid transparent; border-radius: 4px; padding: 6px 12px; }
QPushButton:hover { background: #3a3e47; border-color: #4a4f5b; }
QPushButton:pressed { background: #454a55; }
QPushButton:focus { border-color: %(GOLD)s; }
QPushButton:disabled { background: #202228; color: %(OFF)s; }
QPushButton[main="true"] { background: %(GOLD)s; color: %(INK)s; font-weight: 600; }
QPushButton[main="true"]:hover { background: #efbd5e; }
QPushButton[main="true"]:disabled { background: #202228; color: %(OFF)s; }
QPushButton[chip="true"] { border-radius: 12px; padding: 4px 10px; }
QPushButton[chip="true"]:checked { background: %(GOLD)s; color: %(INK)s; }
QPushButton[nav="true"] { background: transparent; border: none; border-left: 3px solid transparent; border-radius: 0; padding: 11px 14px; text-align: left; font-size: 14px; color: #b8bcc6; }
QPushButton[nav="true"]:hover { background: #1a1c21; color: %(TEXT)s; }
QPushButton[nav="true"]:checked { background: #23211c; border-left-color: %(GOLD)s; color: #fff2c6; }
QPushButton[cross="true"] { background: transparent; border: none; border-radius: 8px; padding: 0; }
QPushButton[cross="true"]:hover { background: #a33a2c; }
QLineEdit, QComboBox, QSpinBox { background: %(FIELD)s; border: 1px solid %(EDGE)s; border-radius: 4px; padding: 5px 8px; selection-background-color: %(DONE)s; }
QLineEdit:focus, QComboBox:focus, QSpinBox:focus { border-color: %(GOLD)s; }
QComboBox QAbstractItemView { background: %(FIELD)s; border: 1px solid %(EDGE)s; selection-background-color: %(DONE)s; }
QTabBar { background: %(BACK)s; }
QTabBar::tab { background: #35291a; color: #b9a780; font-family: "Fontin SmallCaps", "Palatino Linotype"; font-size: 15px; padding: 6px 16px; margin-right: 2px; border-top-left-radius: 4px; border-top-right-radius: 4px; }
QTabBar::tab:hover { background: #4d3c26; }
QTabBar::tab:selected { background: #8a6a36; color: #fff2c6; }
QTreeWidget { background: %(BACK)s; border: none; alternate-background-color: #16181c; }
QTreeWidget::item { height: 26px; }
QTreeWidget::item:selected { background: %(DONE)s; }
QHeaderView::section { background: %(PANEL)s; color: %(MUTED)s; border: none; border-bottom: 1px solid %(EDGE)s; padding: 6px 8px; }
QTextBrowser, QPlainTextEdit { background: %(PANEL)s; border: none; selection-background-color: %(DONE)s; }
QComboBox::drop-down { border: none; width: 22px; }
QSpinBox::up-button, QSpinBox::down-button { width: 0; }
QCheckBox { spacing: 8px; }
QCheckBox::indicator { width: 16px; height: 16px; border: 1px solid #5b6170; border-radius: 3px; background: %(FIELD)s; }
QCheckBox::indicator:hover { border-color: %(GOLD)s; }
QCheckBox::indicator:checked { background: qradialgradient(cx:0.5, cy:0.5, radius:0.5, fx:0.5, fy:0.5, stop:0 %(GOLD)s, stop:0.62 %(GOLD)s, stop:0.66 %(FIELD)s, stop:1 %(FIELD)s); border-color: %(GOLD)s; }
QScrollArea { background: transparent; border: none; }
QScrollBar:vertical { background: transparent; width: 11px; margin: 0; }
QScrollBar:horizontal { background: transparent; height: 11px; margin: 0; }
QScrollBar::handle { background: #434854; border-radius: 4px; min-height: 28px; min-width: 28px; margin: 2px; }
QScrollBar::handle:hover { background: #5b6170; }
QScrollBar::add-line, QScrollBar::sub-line, QScrollBar::add-page, QScrollBar::sub-page { background: none; width: 0; height: 0; }
QSlider::groove:horizontal { background: %(FIELD)s; height: 5px; border-radius: 2px; }
QSlider::sub-page:horizontal { background: %(DONE)s; border-radius: 2px; }
QSlider::handle:horizontal { background: %(GOLD)s; width: 14px; margin: -5px 0; border-radius: 7px; }
QMenu { background: %(PANEL)s; border: 1px solid #4a4f5b; padding: 6px; }
QMenu::item { padding: 7px 26px 7px 10px; border-radius: 4px; }
QMenu::item:selected { background: #3a3e47; }
QMenu::item:disabled { color: %(OFF)s; }
QMenu::icon { padding-left: 8px; }
QMenu::separator { height: 1px; background: %(EDGE)s; margin: 6px 4px; }
QToolTip { background: #2f333c; color: %(TEXT)s; border: 1px solid #5b6170; padding: 6px; }
QStatusBar { background: %(SIDE)s; border-top: 1px solid %(EDGE)s; }
QStatusBar, QStatusBar QLabel { color: %(MUTED)s; }
QStatusBar::item { border: none; }
""" % globals()

# glyphs of the icon font that Windows has; without it the buttons only have their words
GLYPHS = {"help": 0xE897, "stash": 0xE7B8, "todo": 0xE9D5, "expedition": 0xE707, "wealth": 0xE9D2, "sales": 0xE8EC, "settings": 0xE713, "collect": 0xE722, "price": 0xE8EF,
          "all": 0xE8FD, "import": 0xE896, "stop": 0xE71A, "copy": 0xE8C8, "web": 0xE774, "filter": 0xE71C, "again": 0xE72C, "sold": 0xE8FB, "undo": 0xE7A7,
          "off": 0xE74D, "add": 0xE710, "list": 0xEA37, "picture": 0xE8B9, "craft": 0xE90F, "character": 0xE77B, "open": 0xE8E5, "paste": 0xE77F, "plan": 0xE768,
          "clear": 0xE75C, "check": 0xE73E, "back": 0xE72B, "listed": 0xE8EC, "withdrawn": 0xE711, "menu": 0xE700, "show": 0xE7B3, "save": 0xE74E}
_icons = {}


def icon(name, colour=TEXT):
    """A drawn icon of one colour; an empty one where the font is missing."""
    if (name, colour) not in _icons:
        family = next((f for f in ("Segoe Fluent Icons", "Segoe MDL2 Assets") if f in QFontDatabase.families()), None)
        made = QIcon()
        if family:
            for shade, mode in ((colour, QIcon.Mode.Normal), (OFF, QIcon.Mode.Disabled)):
                picture = QPixmap(64, 64)
                picture.fill(Qt.GlobalColor.transparent)
                pen, letters = QPainter(picture), QFont(family)
                letters.setPixelSize(52)
                pen.setFont(letters)
                pen.setPen(QColor(shade))
                pen.drawText(picture.rect(), Qt.AlignmentFlag.AlignCenter, chr(GLYPHS[name]))
                pen.end()
                made.addPixmap(picture, mode)
        _icons[name, colour] = made
    return _icons[name, colour]


def pixmap(picture, ratio=1.0):
    """A Pillow picture for Qt; ratio: screen pixels per pixel of the layout."""
    picture = picture.convert("RGBA")
    image = QImage(picture.tobytes(), picture.width, picture.height, 4 * picture.width, QImage.Format.Format_RGBA8888)
    made = QPixmap.fromImage(image)  # copies the bytes
    made.setDevicePixelRatio(ratio)
    return made


def explain(what, title, text, keys=""):
    """What a button does: beside the mouse after a moment, and at once in the line at the bottom of the window."""
    name = "<b>%s</b>%s" % (html.escape(title), " &nbsp;<span style='color:%s'>%s</span>" % (GOLD, html.escape(keys)) if keys else "")
    what.setToolTip("<table width='300'><tr><td>%s<br>%s</td></tr></table>" % (name, html.escape(text)))
    what.setStatusTip(text + ("   (%s)" % keys if keys else ""))
    return what


class Press(QPushButton):
    """A button that keeps its words a little away from its icon."""

    def setText(self, text):
        super().setText(" " + text if text and not self.icon().isNull() else text)

    def text(self):
        return super().text().strip()


def button(text, glyph, help, command, main=False, keys=""):
    made = Press()
    if glyph:
        made.setIcon(icon(glyph, INK if main else TEXT))
        made.setIconSize(QSize(15, 15))
    made.setText(text)
    if main:
        made.setProperty("main", "true")
    made.setCursor(Qt.CursorShape.PointingHandCursor)
    made.setFocusPolicy(Qt.FocusPolicy.TabFocus)
    made.clicked.connect(lambda _=False: command())
    return explain(made, text, help, keys)


def label(text="", name=None, wrap=False):
    made = QLabel(text)
    if name:
        made.setObjectName(name)
    made.setWordWrap(wrap)
    return made


def card():
    made = QFrame()
    made.setObjectName("card")
    return made


def menu_head(menu, text, name="head"):
    """A line of a menu that is only read: the name of the group under it."""
    line = label(text, name)
    line.setContentsMargins(10, 6, 10, 3)
    holder = QWidgetAction(menu)
    holder.setDefaultWidget(line)
    holder.setEnabled(False)
    menu.addAction(holder)


def with_orbs(text, folder, known, size=15):
    """The text as HTML, with the icons of the orbs instead of their names. known: the words whose picture is in the folder."""
    out, done = "", 0
    for found in PRICE.finditer(text):
        if found.group(2) in known:
            address = QUrl.fromLocalFile(os.path.join(folder, found.group(2) + ".png")).toString()
            out += html.escape(text[done:found.end(1)]) + '&nbsp;<img src="%s" width="%d" height="%d" style="vertical-align: middle">' % (address, size, size)
            done = found.end()
    return (out + html.escape(text[done:])).replace("\n", "<br>").replace("    ", "&nbsp;&nbsp;&nbsp;&nbsp;")


# as in the game
LINES = {"implicit": "#8888ff", "mod": "#8888ff", "rune": "#b4b4ff", "enchant": "#b4b4ff", "crafted": "#b4b4ff", "fractured": "#a29162", "desecrated": "#7fb06a",
         "bad": "#d22020", "plain": "#7f7f7f", "property": "#ffffff"}
ONE = {"Gloves": "Gloves", "Boots": "Boots", "Staves": "Staff", "Quarterstaves": "Quarterstaff", "Foci": "Focus"}  # a class as the game writes it on an item
RANGES = re.compile(r"(?<=\d)\(-?[\d.]+--?[\d.]+\)")


# free, but its licence does not let us pass it on: https://www.exljbris.com/fontin.html
GAME_FONT = os.path.join(config.ROOT, "data", "fonts", "Fontin-SmallCaps.ttf")


@functools.lru_cache(maxsize=None)
def game_font():
    """The name of the font of the game, from data/fonts or installed in Windows; None without it."""
    if os.path.exists(GAME_FONT):
        loaded = QFontDatabase.applicationFontFamilies(QFontDatabase.addApplicationFont(GAME_FONT))
        if loaded:
            return loaded[0]
    return next((f for f in QFontDatabase.families() if f.replace(" ", "").lower() == "fontinsmallcaps"), None)


def small_caps(code, size):
    """The letters of the game: small ones as capitals of this size. Qt has font-variant for it, but a line without any capital came out as
    other signs (6.7.1). The text itself stays as it is, for copying. The font of the game has them already."""
    pieces = re.split(r"(<[^>]*>|&[^;\s]+;)", code)
    if game_font():  # it has no signs for "ff" and "ffi" joined, which Qt would use: "Suffix" was "Su x"
        pieces[::2] = [re.sub("f(?=[fil])", "f\u200c", piece) for piece in pieces[::2]]
        return "".join(pieces)
    pieces[::2] = [re.sub(r"[a-z\u00df-\u00ff]+", lambda run: "<span style='font-size:%dpx; text-transform:uppercase'>%s</span>" % (size, run.group()), piece)
                   for piece in pieces[::2]]
    return "".join(pieces)


def tier_words(parts):
    """At the right end of a modifier: "T3/8", "~" when the tier was worked out from the value, "+" for two in one line."""
    return "+".join("<span style='font-family:Segoe UI; color:%s'>%sT%d</span>%s" % (GOLD if part["tier"] == 1 else "#c8c8c8", "~" if part.get("guess") else "", part["tier"],
                                                               "/%d" % part["of"] if part.get("of") else "") for part in parts)


def item_box(item, rows, colour, foot=""):
    """The item as HTML that looks like the one in the game with Alt held: the kind of modifier at the left, its tier at the right.
    rows: affixes.rows(); foot: HTML under it, where the game has the price of a vendor."""
    side = "<td width='58' align='%s' valign='middle' style='font-size:11px; color:#9a9a9a'>%s</td>"
    sections, parts = [], []
    for style, what in rows:
        if style == "line":
            sections.append([])
        elif style == "affix":
            parts.append(what)
        elif not what.startswith("Item Level: "):
            words = RANGES.sub(lambda r: "<span style='color:#7474b8'>%s</span>" % r.group(), html.escape(what))
            if style == "property":
                name, value = words.split(": ", 1)
                words = "<span style='color:#8a8a8a'>%s:</span> %s" % (name, value)
            kind = parts[0]["side"] if parts else "Implicit" if style == "implicit" else ""
            sections[-1].append((kind, "<td align='center' style='color:%s'>%s</td>" % (LINES[style], small_caps(words, 12)), tier_words(parts)))
            parts = []
    level = " <span style='color:#ffffff'>Item Level %d</span>" % item["ilvl"] if item["ilvl"] else ""
    out = [small_caps("<p align='center' style='margin:0; color:#8a8a8a'>%s%s</p>" % (html.escape(ONE.get(item["class"], re.sub("s$", "", item["class"]))), ":" + level if level else ""), 12)]
    for section in filter(None, sections):
        section.sort(key=lambda row: {"Prefix": 0, "Suffix": 1}.get(row[0], 2))  # as the game does
        lines, last = "", None
        for kind, words, tiers in section:
            lines += "<tr>%s%s%s</tr>" % (side % ("left", small_caps(kind, 9) if kind != last else ""), words, side % ("right", tiers))
            last = kind
        out.append("<table width='100%%' cellspacing='0' cellpadding='1'>%s</table>" % lines)
    names = small_caps("<br>".join(map(html.escape, item["title"].split(", "))), 15)
    rule = ("<table align='center' width='75%' cellspacing='0' cellpadding='0' style='margin-top:4px; margin-bottom:4px'>"
            "<tr><td bgcolor='#6b4f24' style='font-size:1px'>&nbsp;</td></tr></table>")
    return ("<div style='font-family:%s; font-size:%dpx'><table width='100%%' cellspacing='0' cellpadding='6' "
            "style='border:1px solid %s; border-collapse:collapse'><tr><td align='center' bgcolor='#2b2417' style='color:%s; font-size:18px'>%s</td></tr></table>"
            "<table width='100%%' cellspacing='0' cellpadding='8'><tr><td>%s</td></tr></table></div>" % (game_font() or "Palatino Linotype", 16 if game_font() else 15, GOLD, colour, names, rule.join(out + ([foot] if foot else []))))


class Bar(QWidget):
    """The progress of what runs, on the free part of the row of buttons: it fills from the left, with the words on it."""

    def __init__(self):
        super().__init__()
        self.words, self.share, self.colour = "", 0.0, TEXT
        self.setSizePolicy(QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Fixed)
        self.setFixedHeight(36)
        self.setMinimumWidth(220)

    def show_progress(self, words, done=0, total=0):
        """Nothing is filled while the total is not known."""
        share = min(1.0, done / total) if total else 0.0
        if (words, share) != (self.words, self.share):
            self.words, self.share = words, share
            self.setToolTip("<table width='420'><tr><td>%s</td></tr></table>" % html.escape(words) if words else "")
            self.update()

    def ink(self, colour):
        """The colour of the words."""
        if colour != self.colour:
            self.colour = colour
            self.update()

    def paintEvent(self, _):
        pen = QPainter(self)
        pen.setRenderHint(QPainter.RenderHint.Antialiasing)
        pen.setPen(Qt.PenStyle.NoPen)
        if self.share:
            pen.setBrush(QColor(FIELD))
            pen.drawRoundedRect(QRectF(self.rect()), 4, 4)
            pen.setBrush(QColor(DONE))
            pen.drawRoundedRect(QRectF(0, 0, self.width() * self.share, self.height()), 4, 4)
        letters = QFont("Segoe UI")
        letters.setPixelSize(12)
        pen.setFont(letters)
        pen.setPen(QColor(self.colour))
        inside = self.rect().adjusted(9, 1, -9, -1)
        words, flags = self.words, Qt.TextFlag.TextWordWrap | Qt.AlignmentFlag.AlignVCenter
        fits = lambda some: QFontMetrics(letters).boundingRect(inside, int(flags), some).height() <= inside.height()
        while words and not fits(words + "..." if words != self.words else words):  # the whole of it is in the tooltip
            words = words[:-8]
        pen.drawText(inside, int(flags), words if words == self.words else words + "...")
