"""An item drawn as the game draws it with Alt held: frame with the name, properties, modifiers with their tiers. Colours and sizes were
measured on a screenshot of Path of Exile 2. The frames are the pictures of the installed Path of Building, read where they are; without them
a plain one is drawn."""
import functools, os, re

from PyQt6.QtCore import QPointF, QRectF, Qt
from PyQt6.QtGui import QColor, QFont, QFontMetricsF, QLinearGradient, QPainter, QPainterPath, QPen, QPixmap
from PyQt6.QtWidgets import QWidget

from poe2.app.look import game_font
from poe2.core.pob_engine import INSTALL
from poe2.items.affixes import LINK, UNLINK
from poe2.items.stash_paint import RARITY, TEXT

LABEL, WHITE, BLUE, RANGE = "#858585", "#dedcd8", "#928df5", "#6f6bb5"
VALUES = {0: WHITE, 1: BLUE, 4: "#c2492b", 5: "#4f7fc4", 6: "#ebd34d", 7: "#d02090"}  # by the number that the trade site gives a value
LINES = {"implicit": BLUE, "mod": BLUE, "desecrated": BLUE, "fractured": "#a19673", "rune": "#cbdfee", "enchant": "#cbdfee", "crafted": "#cbdfee",
         "skill": BLUE, "flavour": "#b8652e", "bad": "#c83c40", "plain": "#858585"}
BANDS = {"fractured": "#a01c2c", "desecrated": "#6f8a14"}  # at both ends of the line
FRAMES = {"Rare": ("#e2c56c", "#7a5d28"), "Magic": ("#93a0e0", "#3b4683"), "Unique": ("#d58446", "#6b3617")}
ONE = {"Gloves": "Gloves", "Boots": "Boots", "Staves": "Staff", "Quarterstaves": "Quarterstaff", "Foci": "Focus"}  # a class as the game writes it on an item
PIECES = re.compile(r"([%s%s]|(?<=\d)\(-?[\d.]+--?[\d.]+\))" % (LINK, UNLINK))


PICTURES = {"Rare": "rare", "Magic": "magic", "Unique": "unique", "Foil": "foil", "Gem": "gem"}  # any other is "white"
SIGNS = {"desecrated": "veileditemsymbol", "mutated": "vaalitemicon"}
AS_IN_GAME = 1.5  # the scale at which the pictures have their own size: the game at 1440 lines


@functools.lru_cache(maxsize=None)
def picture(name):
    """A picture of Path of Building, or None."""
    found = QPixmap(os.path.join(INSTALL, "Assets", name + ".png"))
    return None if found.isNull() else found


def header(rarity, runic):
    """The left end, the middle and the right end of the frame, or None. There is no runic frame for gems."""
    names = ["itemsheader" + PICTURES.get(rarity, "white") + part for part in ("left", "middle", "right")]
    for some in ([["runic" + name for name in names]] if runic else []) + [names]:
        found = [picture(name) for name in some]
        if all(found):
            return found
    return None


def spans(text, colour):
    """[(text, colour, underlined)]: what the site links is underlined, ranges are darker."""
    out, linked = [], False
    for piece in PIECES.split(text):
        if piece in (LINK, UNLINK):
            linked = piece == LINK
        elif piece:
            out.append((piece, RANGE if colour == BLUE and re.match(r"\(-?[\d.]+-", piece) else colour, linked))
    return out


def tiers(parts):
    """"T3/8" as spans; "~": worked out from the value, "+": two modifiers in one line."""
    out = []
    for part in parts:
        out += [("+", LABEL, False)] if out else []
        out.append((("~" if part.get("guess") else "") + "T%d" % part["tier"], "#e2b64c" if part["tier"] == 1 else "#c8c8c8", False))
        out += [("/%d" % part["of"], LABEL, False)] if part.get("of") else []
    return out


def sections(item, rows):
    """[[(kind at the left, spans, spans of the tier, colour of the band)]] of one item. rows: affixes.rows()"""
    level = [("Item Level %d" % item["ilvl"], WHITE, False)] if item["ilvl"] else []
    kind = ONE.get(item["class"], re.sub("s$", "", item["class"]))
    out, parts = [[("", [(kind + (": " if level else ""), LABEL, False)] + level, [], None)]], []
    first = True
    for style, what in rows:
        if style == "line":
            if not first:  # the properties stand right under the class
                out.append([])
            first = False
        elif style == "affix":
            parts.append(what)
        elif style == "values":
            name, values = what
            line = spans(name + (": " if values and name else ""), LABEL)
            for n, (text, number) in enumerate(values):
                line += ([(", ", LABEL, False)] if n else []) + spans(text, VALUES.get(number, WHITE))
            out[-1].append(("", line, [], None))
        elif style == "property":
            if not what.startswith("Item Level: "):
                name, value = what.split(": ", 1)
                out[-1].append(("", [(name + ": ", LABEL, False), (value, WHITE, False)], [], None))
        else:
            side = parts[0]["side"] if parts else "Implicit" if style == "implicit" else ""
            out[-1].append((side, spans(what, LINES[style]), tiers(parts), BANDS.get(style)))
            parts = []
    for section in out:
        section.sort(key=lambda row: {"Prefix": 0, "Suffix": 1}.get(row[0], 2))  # as the game does; the rest stays as it is
    return [section for section in out if section]


def plain(pieces):
    return "".join(text for text, _, _ in pieces)


class Plate(QWidget):
    def __init__(self):
        super().__init__()
        self.marked, self.clicked = set(), None  # numbers of lines in "placed" that are lit up; clicked(number) when a line is clicked
        self.names, self.parts, self.rarity, self.scale, self.placed, self.head, self.rules = [], [], "", 1.0, [], 0, []
        self.runic, self.sign, self.aside = False, "", 0

    def text(self):
        return "\n".join(self.names + [" ".join(filter(None, (side, plain(line), plain(tier)))) for part in self.parts for side, line, tier, _ in part])

    def lines(self):
        """[(text, top, height)] of each modifier or property as it was laid out."""
        return [(" ".join(plain(line).strip() for line in broken), y, 20 * self.scale * len(broken)) for y, broken, *_ in self.placed]

    def mousePressEvent(self, event):
        spot = event.position().y()
        hit = next((n for n, (_, y, high) in enumerate(self.lines()) if y <= spot < y + high), None)
        if hit is None or not self.clicked:
            return event.ignore()  # for whoever is around it, to drag by
        self.clicked(hit)

    def letters(self, size):
        font = QFont(game_font() or "Palatino Linotype")
        font.setPixelSize(max(7, round(size * self.scale)))
        return font

    def show_item(self, item, rows, look, scale, widest, aside=None):
        """Lays the item out; the widget then has the size it needs, at most this wide. aside: it is exactly this wide, with so much
        room kept free beside the lines, on both sides so that they stay in the middle."""
        self.aside = aside or 0
        self.scale, (self.rarity, self.runic, self.sign) = scale, look
        self.names, self.parts = item["title"].split(", "), sections(item, rows)
        name, body, small = (QFontMetricsF(self.letters(size)) for size in (19, 16, 11))
        fit = lambda metrics, pieces: metrics.horizontalAdvance(whole(plain(pieces)))
        lines = [row for part in self.parts for row in part]
        edge = max([fit(small, [(side, "", False)]) for side, *_ in lines] + [fit(small, tier) for _, _, tier, _ in lines] + [0]) + 12 * scale + self.aside
        inside = widest - 2 * edge
        wide = max([min(inside, fit(body, line)) for _, line, _, _ in lines] + [0]) + 2 * edge
        wide = min(widest, max(wide, max(name.horizontalAdvance(whole(n)) for n in self.names) + 110 * scale, 330 * scale))
        wide = wide if aside is None else widest
        double = len(self.names) > 1 or self.rarity in ("Rare", "Unique", "Foil")  # as high as the pictures of these
        self.head, self.placed, self.rules = round((54 if double else 34) * scale), [], []
        y = self.head + 8 * scale
        for number, part in enumerate(self.parts):
            if number:
                self.rules.append(y + 4 * scale)
                y += 9 * scale
            last = None
            for side, line, tier, band in part:
                broken = wrap(line, body, wide - 2 * edge)
                self.placed.append((y, broken, "" if side == last else side, tier, band, line[0][1] == LINES["flavour"]))
                y += 20 * scale * len(broken)
                last = side
        self.setFixedSize(round(wide), round(y + 7 * scale))
        self.update()

    def paintEvent(self, _):
        pen, s, wide = QPainter(self), self.scale, self.width()
        pen.setRenderHint(QPainter.RenderHint.Antialiasing)
        self.frame(pen)
        rule = picture("itemsseparator" + PICTURES.get(self.rarity, "white"))
        for y in self.rules:
            if rule:
                long, high = rule.width() * s / AS_IN_GAME, rule.height() * s / AS_IN_GAME
                pen.drawPixmap(QRectF((wide - long) / 2, y - high / 2, long, high), rule, QRectF(rule.rect()))
                continue
            fade = QLinearGradient(wide * 0.2, 0, wide * 0.8, 0)
            for at, colour in ((0, "#00a87b3e"), (0.5, "#ffb98a48"), (1, "#00a87b3e")):
                fade.setColorAt(at, QColor(colour))
            pen.fillRect(QRectF(wide * 0.2, y, wide * 0.6, max(1.0, 1.3 * s)), fade)
        body, small = self.letters(16), self.letters(11)
        if game_font():
            small.setFamily("Segoe UI") if any("~" in plain(tier) for _, _, _, tier, _, _ in self.placed) else None  # its "~" looks like a minus
        slanted = self.letters(16)
        slanted.setItalic(True)
        for number, (y, broken, side, tier, band, flavour) in enumerate(self.placed):
            high = 20 * s
            for n, line in enumerate(broken if number in self.marked else ()):  # behind the words only
                long = QFontMetricsF(body).horizontalAdvance(whole(plain(line))) + 10 * s
                pen.fillRect(QRectF((wide - long) / 2, y + n * high + 1, long, high - 2), QColor(92, 92, 104, 150))
            ends = picture("hovermodbgabyss") if band == BANDS["desecrated"] else None
            if ends:
                half = min(wide / 2, ends.width() / 2 * s / AS_IN_GAME)
                for left in (True, False):
                    pen.drawPixmap(QRectF(0 if left else wide - half, y, half, high * len(broken)), ends,
                                   QRectF(0 if left else ends.width() / 2, 0, ends.width() / 2, ends.height()))
            elif band:
                for left in (True, False):
                    fade = QLinearGradient(0 if left else wide, 0, wide * 0.24 if left else wide * 0.76, 0)
                    strong, none = QColor(band), QColor(band)
                    strong.setAlpha(105)
                    none.setAlpha(0)
                    fade.setColorAt(0, strong)
                    fade.setColorAt(1, none)
                    pen.fillRect(QRectF(0 if left else wide * 0.76, y, wide * 0.24, high * len(broken)), fade)
            for n, line in enumerate(broken):
                self.write(pen, slanted if flavour else body, line, y + n * high, high)
            pen.setFont(small)
            pen.setPen(QColor("#b4b4b4"))
            row = QRectF(6 * s, y, wide - 12 * s, high)
            pen.drawText(row, int(Qt.AlignmentFlag.AlignLeft | Qt.AlignmentFlag.AlignVCenter), whole(side))
            self.write(pen, small, tier, y, high, right=wide - 6 * s - self.aside)
        pen.end()

    def write(self, pen, font, line, y, high, right=None):
        """One line of spans in the middle, or ending at right."""
        metrics = QFontMetricsF(font)
        long = metrics.horizontalAdvance(whole(plain(line)))
        x = right - long if right is not None else (self.width() - long) / 2
        base = y + (high + metrics.ascent() - metrics.descent()) / 2
        pen.setFont(font)
        for text, colour, linked in line:
            step = metrics.horizontalAdvance(whole(text))
            pen.setPen(QColor(colour))
            pen.drawText(QPointF(x, base), whole(text))
            if linked:
                pen.setPen(QPen(QColor(colour).darker(125), max(1.0, 0.9 * self.scale)))
                pen.drawLine(QPointF(x, base + 3 * self.scale), QPointF(x + step, base + 3 * self.scale))
            x += step

    def frame(self, pen):
        """The bar with the name, its ends and the signs on them."""
        s, wide, high = self.scale, self.width(), self.head
        art = header(self.rarity, self.runic)
        if art:
            pen.setRenderHint(QPainter.RenderHint.SmoothPixmapTransform)
            left, middle, right = art
            side, step = round(high * left.width() / left.height()), high * middle.width() / middle.height()
            pen.save()
            pen.setClipRect(QRectF(side, 0, wide - 2 * side, high))
            tile = middle.scaledToHeight(high, Qt.TransformationMode.SmoothTransformation) if step >= 1 else middle
            pen.drawTiledPixmap(QRectF(side, 0, wide - 2 * side, high), tile)
            pen.restore()
            pen.drawPixmap(QRectF(0, 0, side, high), left, QRectF(left.rect()))
            pen.drawPixmap(QRectF(wide - side, 0, side, high), right, QRectF(right.rect()))
        else:
            self.drawn_frame(pen)
        sign = picture(SIGNS.get(self.sign, "-"))
        if sign:
            for x in (2 * s, wide - high / 2 - 2 * s):
                pen.drawPixmap(QRectF(x, high / 4, high / 2, high / 2), sign, QRectF(sign.rect()))
        colour = RARITY.get(self.rarity, "#e8803a" if self.rarity == "Unique" else TEXT)
        top = (high - 21 * s * len(self.names)) / 2
        for n, name in enumerate(self.names):
            self.write(pen, self.letters(19), [(name, "#f8e392" if self.rarity == "Rare" else colour, False)], top + 21 * n * s, 21 * s)

    def drawn_frame(self, pen):
        """Without the pictures: dark, with a metal edge that is round at the ends and an ornament on each."""
        s, wide, high = self.scale, self.width(), self.head
        bright, dark = FRAMES.get(self.rarity, ("#c4c4c4", "#565656"))
        metal = QLinearGradient(0, 0, 0, high)
        for at, colour in ((0, bright), (0.12, dark), (0.88, dark), (1, bright)):
            metal.setColorAt(at, QColor(colour))
        pen.fillRect(QRectF(0, 0, wide, high), QColor("#0d0a06"))
        inner = QPainterPath()
        inner.addRoundedRect(QRectF(3 * s, 3 * s, wide - 6 * s, high - 6 * s), 17 * s, 17 * s)
        ground = QLinearGradient(0, 0, 0, high)
        for at, colour in ((0, "#16120c"), (0.3, "#332a1f"), (0.49, "#2d251c"), (0.5, "#17120c"), (1, "#0c0906")):
            ground.setColorAt(at, QColor(colour))
        corner = QColor(dark).darker(170)
        pen.fillRect(QRectF(s, s, wide - 2 * s, high - 2 * s), corner)
        pen.fillPath(inner, ground)
        pen.setBrush(Qt.BrushStyle.NoBrush)
        pen.setPen(QPen(metal, 1.6 * s))
        pen.drawRect(QRectF(s, s, wide - 2 * s, high - 2 * s))
        pen.drawPath(inner)
        middle = high / 2
        for side in (1, -1):
            at = lambda x, side=side: x * s if side == 1 else wide - x * s
            gem = QLinearGradient(0, middle - 9 * s, 0, middle + 9 * s)
            gem.setColorAt(0, QColor(bright).lighter(115))
            gem.setColorAt(1, QColor(dark))
            pen.setPen(QPen(QColor("#1a1208"), 0.8 * s))
            pen.setBrush(gem)
            for points in (((21, 0), (27, -4), (41, 0), (27, 4)), ((22, -1), (17, -7), (25, -12), (30, -5)), ((22, 1), (17, 7), (25, 12), (30, 5))):
                path = QPainterPath(QPointF(at(points[0][0]), middle + points[0][1] * s))
                for x, y in points[1:]:
                    path.lineTo(QPointF(at(x), middle + y * s))
                path.closeSubpath()
                pen.drawPath(path)
            pen.drawEllipse(QPointF(at(16), middle), 6.5 * s, 6.5 * s)
            pen.setBrush(QColor("#0b0805"))
            pen.drawEllipse(QPointF(at(16), middle), 3.4 * s, 3.4 * s)


def whole(text):
    """The font of the game has no signs for "ff" and "ffi" joined, which Qt would use: "Suffix" was "Su x"."""
    return re.sub("f(?=[fil])", "f\u200c", text)


def wrap(line, metrics, wide):
    """[(text, colour, linked)] in lines of at most this width, broken between words."""
    words, word = [], []
    for text, colour, linked in line:
        for piece in re.findall(r"\s+|\S+", text):
            if piece.isspace():
                words += [word, [(piece, colour, linked)]]
                word = []
            else:
                word.append((piece, colour, linked))
    out, long = [[]], 0.0
    for piece in filter(None, words + [word]):
        step = metrics.horizontalAdvance(whole(plain(piece)))
        blank = plain(piece).isspace()
        if long + step > wide and not blank and out[-1]:
            out, long = out + [[]], 0.0
        if out[-1] or not blank:
            out[-1] += piece
            long += step
    return [some[:-1] if some and some[-1][0].isspace() else some for some in out]
