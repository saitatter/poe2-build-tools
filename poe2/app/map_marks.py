"""The planned explosives, drawn over the map of the game.

A window without a frame lies over the game and lets every click through: it only shows. While it is on, a thread takes a picture of the
game's window, most of the time only the small part with a few icons, finds how far the map has moved since the plan was made, and the marks follow. Without the map, or
with another window in front, nothing is drawn. Nothing is sent to the game.
"""
import functools, queue, threading, time

from PIL import Image
from PyQt6.QtCore import QPointF, QRect, Qt
from PyQt6.QtGui import QColor, QFont, QGuiApplication, QPainter, QPainterPath, QPen
from PyQt6.QtWidgets import QWidget

from poe2.app import overlay
from poe2.items import expedition as e, expedition_counter
from poe2.items.expedition_follow import NEAR, Finder

LOOK = 0.1      # seconds between two pictures while the map moves
STILL = 0.3     # the same while it does not
IDLE = 0.5      # the same while there is no map
FAR, RARE = 3, 12  # seconds between two looks at the whole screen, at first and after a minute without a map
OTHER = 20      # seconds the map of the plan is missing until another map may take its place
COUNT = 1.5     # seconds between two looks for placed explosives
SIGHT = (1280, 700, 400, 320)  # the character on the map of a 2560 wide screen, and how far around it: the game shows explosives only near it
START = 24      # nothing this close to the detonator is a placed explosive
BESIDE, GONE = 90, 3  # an explosive this close to the character has to be seen; missing so many looks it was taken back
ICONS = 8       # so many icons make a map worth planning
VIEW, VIEWS, LATER = 4, 8, 20  # seconds between two pictures for the walls, at first; after so many of them; and then
WALKED = 6      # pixels the map has to move until another picture shows it before something else
FELL = 30       # seconds after the game's number fell in which a new explosive is the one that was placed: the character hides it at first
TIRED = 15 * 60 # seconds without a map until it switches itself off
FIRST, NEXT, LAID = "#ffd050", "#00ff60", "#c8c8c8"


@functools.lru_cache(None)
def explosives():
    """What a placed explosive looks like, made once."""
    return e.templates()["explosive"][-1:]


class Watch:
    """The thread that looks at the game. What it finds is in seen; news: ("new", picture), ("found",), ("lost",), ("tired",),
    ("placed", [places], left, latest) with all explosives seen so far, in pixels of the plan, what the game's counter says and those placed
    just now, ("view", picture, shift) to read the walls better, and ("blown",) when they went off."""

    def __init__(self, follow, asked, other=True, placed=(), start=None, left=None):
        """follow: a Follow of the plan's map, None without a plan. asked: the user wants the open map planned if it is another one.
        other: a new map may also take its place later, without asking; not when the plan has marks made by hand."""
        self.follow, self.asked, self.other = follow, asked, other
        self.seen, self.news, self.on = None, queue.Queue(), True  # seen: (box of the game, shift)
        self.shift, self.missing, self.searched, self.sent = (0, 0), time.time(), 0, False
        self.placed, self.absent, self.counted, self.blown = list(placed), {}, 0, False
        self.fell, self.viewed, self.views, self.view_at = [], time.time(), 0, (0, 0)
        self.left, self.says, self.latest = left, [], []  # the counter: as last told, the last readings; what was seen being placed
        self.start_at, self.once = start, []  # the detonator; what was seen in one look, and counts when the next one sees it too
        self.moved, self.finder, self.tries = 0, None, 0  # when the map moved last; who looks for another map; readings that led to no plan

    def start(self):
        threading.Thread(target=self.run, daemon=True).start()

    def run(self):
        while self.on:
            try:
                wait = self.look()
            except (OSError, ValueError):  # the game was closed or changed its size meanwhile
                self.seen, wait = None, IDLE
            time.sleep(wait)

    def look(self):
        """One look; returns how long to wait for the next one."""
        box, now = overlay.game(), time.time()
        if not box:
            self.seen = None
            return IDLE
        found, frame = self.follow and self.glance(box), None
        if not found and (self.seen or now - self.searched >= (FAR if now - self.missing < 60 else RARE)):
            shot = overlay.picture(box)
            frame = e.fit_height(shot) if shot else None
        if frame:
            self.searched = now
            found = self.follow and (self.follow.near(frame, self.shift) or self.follow.anywhere(frame))
        if found:
            if not self.seen:
                self.news.put(("found",))
            if found[0] != self.shift:
                self.moved = now
            self.shift, self.missing, self.asked = found[0], now, False
            self.seen = box, self.shift
            if not self.blown and now - self.counted >= COUNT:
                self.counted = now
                self.count(box)
            elif now - self.viewed >= (VIEW if self.views < VIEWS else LATER):
                self.view(box, now)
            return LOOK if now - self.moved < 1 else STILL
        if self.seen:
            self.seen = None
            self.news.put(("lost",))
        if now - self.missing > TIRED:
            self.on = False
            self.news.put(("tired",))
        elif frame and not self.sent and (not self.follow or self.asked or self.other and now - self.missing > OTHER) and self.worth_planning(frame):
            self.sent = True  # what follows is a plan, and a new Watch with it
            self.news.put(("new", frame))
        return IDLE

    def view(self, box, now):
        """A picture of the whole map for its walls, when it lies before another part of the scene than the last time."""
        if max(abs(a - b) for a, b in zip(self.shift, self.view_at)) < WALKED and now - self.viewed < LATER:
            return
        self.viewed = now
        shot = overlay.picture(box)
        frame = e.fit_height(shot) if shot else None
        found = frame and self.follow.near(frame, self.shift)
        if found:
            self.views, self.view_at = self.views + 1, found[0]
            self.news.put(("view", frame, found[0]))

    def count(self, box):
        """Looks for placed explosives around the character. Those farther away are not on the map; they are remembered."""
        left, top, wide, high = box
        scale = high / e.HEIGHT
        x, y, far, up = SIGHT
        x = round(wide / scale / 2) - far
        shot = overlay.picture((left + round(x * scale), top + round((y - up) * scale), round(2 * far * scale), round(2 * up * scale)))
        if not shot:
            return
        shot = shot if shot.size == (2 * far, 2 * up) else shot.resize((2 * far, 2 * up), Image.BILINEAR)
        corner = x - self.shift[0], y - up - self.shift[1]
        search, fits = e.Search(shot), []
        for look in explosives():
            xs, ys = search.promising(look, 0.35, 12)  # few: this runs beside the game
            for fit, i, j in sorted(zip(search.fit(look, xs, ys), xs, ys), reverse=True):
                if fit >= 0.5 and all(abs(i - f[0] + corner[0]) > 10 or abs(j - f[1] + corner[1]) > 10 for f in fits):
                    fits.append((int(i) + corner[0], int(j) + corner[1], float(fit)))
        near = lambda a, b: abs(a[0] - b[0]) <= 10 and abs(a[1] - b[1]) <= 10
        new = [f[:2] for f in fits if f[2] >= e.THRESHOLD and not any(near(f, p) for p in self.placed)
               and not (self.start_at and e.apart([f[:2]], [self.start_at])[0, 0] <= START)]
        self.once, new = new, [f for f in new if any(near(f, p) for p in self.once)]
        middle = corner[0] + far, corner[1] + up
        for p in self.placed:
            here = e.apart([p], [middle])[0, 0] <= BESIDE and not any(near(f, p) for f in fits)
            self.absent[p] = self.absent.get(p, 0) + 1 if here else 0
        gone = [p for p in self.placed if self.absent[p] >= GONE]
        x, y, wide, high = expedition_counter.place(round(wide / scale))
        shot = overlay.picture((left + round(x * scale), top + round(y * scale), round(wide * scale), round(high * scale)))
        said = shot and expedition_counter.read(shot if shot.size == (wide, high) else shot.resize((wide, high), Image.BILINEAR))
        self.says = (self.says + [said])[-3:]
        # a new explosive is seen with its number; without one the number has to stay, for the icon may follow
        count = said if said and (new or self.says == [said] * 3) else self.left
        fewer = count and self.left and self.left[0] - count[0]
        if fewer and fewer < 0:  # taken back: the last ones
            gone += [p for p in self.latest[fewer:] if p not in gone]
            if len(gone) > 1:
                self.placed, gone = [p for p in self.placed if p not in gone], []
        if count and count == said and count[0] and not count[1]:  # not when the number is an old one
            self.placed, gone, new = [], [], []
        if len(gone) > 1:
            self.blown = True
            self.news.put(("blown",))
        elif gone or new or count != self.left:
            self.placed = [p for p in self.placed if p not in gone] + new
            now = time.time()
            self.fell = [t for t in self.fell if now - t < FELL] + [now] * max(fewer or 0, 0)
            latest = new if len(new) <= len(self.fell) or len(new) == 1 and not count else []
            self.fell = self.fell[len(latest):]
            self.latest = [p for p in self.latest if p in self.placed] + latest
            self.left = count
            self.news.put(("placed", list(self.placed), count, latest))

    def glance(self, box):
        """The map close to where it was, from a picture of the few icons only."""
        left, top, wide, high = box
        scale = high / e.HEIGHT
        some = self.follow.part(self.shift, (round(wide / scale), e.HEIGHT))
        if not some:
            return None
        chosen, (x, y, width, height) = some
        shot = overlay.picture((left + round(x * scale), top + round(y * scale), round(width * scale), round(height * scale)))
        if not shot:
            return None
        return self.follow.near(shot if high == e.HEIGHT else shot.resize((width, height), Image.BILINEAR), self.shift, NEAR, chosen, (x, y))

    def worth_planning(self, frame):
        """Reading all icons keeps several cores busy for a second: only with a detonator on the screen, and ever more rarely when it led to nothing."""
        self.finder = self.finder or Finder()
        if not self.finder.sees(frame):
            return False
        self.tries += 1
        if self.tries & (self.tries - 1):  # the 1st, 2nd, 4th, 8th ... time
            return False
        kinds = [f[0] for f in e.read(frame)]
        return "detonator" in kinds and sum(kind not in e.MARKERS for kind in kinds) >= ICONS


class MapMarks(QWidget):
    def __init__(self):
        super().__init__()
        self.setWindowFlags(Qt.WindowType.Tool | Qt.WindowType.FramelessWindowHint | Qt.WindowType.WindowStaysOnTopHint
                            | Qt.WindowType.WindowTransparentForInput | Qt.WindowType.WindowDoesNotAcceptFocus)
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground)
        self.setAttribute(Qt.WidgetAttribute.WA_ShowWithoutActivating)
        self.places, self.radius, self.drawn, self.hidden_from_us = [], 0, None, False
        self.first, self.unseen = 1, 0  # the number of the next explosive; how many lie somewhere unseen
        self.words, self.until = "", 0  # said at the top of the game for some seconds

    def plan(self, start, chain, radius, placed=(), unseen=0):
        """In pixels of the picture the plan was made on. placed: the explosives that lie already. They are drawn too: the
        game hides them when the character is far away, and the numbers would seem to start anywhere."""
        self.first, self.unseen = len(placed) + unseen + 1, unseen
        self.places, self.radius, self.drawn = [start] + list(placed) + [c[:2] for c in chain], radius, None

    def tell(self, words, seconds=6):
        self.words, self.until, self.drawn = words, time.time() + seconds, None

    def follow(self, seen):
        """seen: (box of the game on the screen, shift of the map), or None."""
        if self.words and time.time() > self.until:
            self.words, self.drawn = "", None
        if not seen and self.words:  # only the words
            box = overlay.game()
            seen = (box, None) if box else None
        if not seen or len(self.places) < 2 and not self.words:
            return self.hide()
        if seen == self.drawn and self.isVisible():
            return
        self.drawn, (left, top, wide, high) = seen, seen[0]
        for screen in QGuiApplication.screens():
            at, ratio = screen.geometry(), screen.devicePixelRatio()
            if 0 <= left + wide / 2 - at.x() < at.width() * ratio and 0 <= top + high / 2 - at.y() < at.height() * ratio:
                self.setGeometry(QRect(round(at.x() + (left - at.x()) / ratio), round(at.y() + (top - at.y()) / ratio), round(wide / ratio), round(high / ratio)))
        if not self.hidden_from_us:
            self.hidden_from_us = overlay.leave_out(int(self.winId()))
        self.show()
        self.update()

    def on_game(self, place):
        """A place of the plan, in pixels of this window."""
        (_, _, _, high), (x, y) = self.drawn
        scale = high / e.HEIGHT / self.devicePixelRatioF()
        return QPointF((place[0] + x) * scale, (place[1] + y) * scale)

    def paintEvent(self, _):
        if not self.drawn:
            return
        pen = QPainter(self)
        scale = self.drawn[0][3] / e.HEIGHT / self.devicePixelRatioF()
        pen.setRenderHint(QPainter.RenderHint.Antialiasing)
        if self.words:
            font = QFont("Arial")
            font.setPixelSize(max(round(20 * scale), 11))
            pen.setFont(font)
            wide = pen.fontMetrics().horizontalAdvance(self.words) + round(40 * scale)
            place = QRect((self.width() - wide) // 2, round(90 * scale), wide, round(44 * scale))
            pen.fillRect(place, QColor(16, 14, 12, 220))
            pen.setPen(QColor(FIRST))
            pen.drawText(place, Qt.AlignmentFlag.AlignCenter, self.words)
        if self.drawn[1] is None:
            pen.end()
            return
        points = [self.on_game(p) for p in self.places]
        green = QColor(NEXT)
        green.setAlpha(120)
        pen.setPen(QPen(green, 2 * scale))
        lie = self.first - 1 - self.unseen
        laid = points[:lie + 1]
        pen.drawPolyline(points[lie:])
        grey = QColor(LAID)
        grey.setAlpha(210)
        pen.setPen(QPen(grey, 2 * scale, Qt.PenStyle.DashLine))
        pen.drawPolyline(laid)
        font = QFont("Arial")
        font.setPixelSize(max(round(17 * scale), 9))
        font.setBold(True)
        for n, at in enumerate(points[1:], 1):
            known, n = n > lie or not self.unseen, n + self.unseen * (n > lie)
            colour = QColor(LAID if n < self.first else FIRST if n == self.first else NEXT)
            faint = QColor(colour)
            faint.setAlpha(90)
            pen.setBrush(Qt.BrushStyle.NoBrush)
            pen.setPen(QPen(faint, 1))
            pen.drawEllipse(at, self.radius * scale, self.radius * scale * e.SQUASH)
            for ink, wide in ((QColor(0, 0, 0, 200), 4), (colour, 2)):  # a cross: its middle is the place to click
                pen.setPen(QPen(ink, wide * scale))
                for x, y in ((6, 0), (0, 6)):
                    pen.drawLine(at - QPointF(x, y) * scale, at + QPointF(x, y) * scale)
            if not known:  # which one it is cannot be told
                continue
            words = QPainterPath()
            words.addText(at + QPointF(7, -6) * scale, font, str(n))
            pen.setPen(QPen(QColor(0, 0, 0, 220), 4 * scale))
            pen.drawPath(words)
            pen.fillPath(words, colour)
        pen.end()
