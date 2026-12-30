"""The Expedition page: mark on the map what you checked by hand, and the chain is planned around it.

Left click an icon: important, planned before everything else. Left drag: everything in the circle is important; a click or a
circle on empty ground marks the place itself. Right click an icon: no blast may touch it. Right drag: no explosive there.
The same click again takes a mark away. Shift + click: where the detonator is. Mouse wheel: zoom, middle button: move.
On the game's map draws the plan over the map in the game, where it follows the map as you walk (map_marks.py).
The sliders make the lines, the numbers and the frames see-through; holding the space bar hides them all.
"""
import contextlib, hashlib, os, queue, threading
from concurrent.futures import ProcessPoolExecutor

from PIL import Image, ImageGrab
from PyQt6.QtCore import QRectF, Qt, QTimer
from PyQt6.QtGui import QColor, QKeySequence, QPainter, QPen, QShortcut
from PyQt6.QtWidgets import QCheckBox, QFileDialog, QHBoxLayout, QSlider, QSpinBox, QStackedWidget, QVBoxLayout, QWidget

from poe2.app.look import BACK, BAD, GOLD, GOOD, Bar, button, explain, label, pixmap
from poe2.app.map_marks import START, MapMarks, Watch
from poe2.core import store
from poe2.items import expedition as e, expedition_counter
from poe2.items.expedition_follow import Follow
from poe2.items.expedition_marks import SHOWN, VIEW, Marks, look, marks_layer
from poe2.items.expedition_walls import Sight, evidence, on

DRAG = 8    # a shorter pull is a click
TONES = {"ask": BAD, "busy": "#7ab8ff", "done": GOOD, "note": GOLD}
PICTURES = (".png", ".jpg", ".jpeg")
REACH = "reach"  # the longest wire on each of the last maps
FARTHEST = 1.8   # a longer one is a misreading
HINT = ("Click or drag a circle: important  |  Right click an icon: never blast it  |  Right drag: no explosive there  |  Shift+click: detonator  |  "
        "Wheel: zoom  |  Middle button: move  |  Hold Space: hide everything")


def plan_settings(values=None, range_bonus=0, radius_bonus=0):
    """What a plan is made with: reach and blast in pixels of the screenshot, the values of the icons, and whether the scale was measured."""
    scale = e.saved_scale()
    return {"reach": e.RANGE * (1 + range_bonus / 100) * (scale or e.SCALE), "radius": e.RADIUS * (1 + radius_bonus / 100) * (scale or e.SCALE),
            "values": e.parse_values(values), "measured": bool(scale)}


class MapView(QWidget):
    """The screenshot with the marks on it. Places are counted in screen pixels."""

    def __init__(self, page):
        super().__init__()
        self.page, self.ground, self.layer, self.pressed, self.circle = page, None, None, None, None
        self.setMouseTracking(True)
        self.setFocusPolicy(Qt.FocusPolicy.StrongFocus)
        self.setCursor(Qt.CursorShape.CrossCursor)
        self.setMinimumSize(400, 300)

    def seen(self):
        ratio = self.devicePixelRatioF()
        return max(round(self.width() * ratio), 50), max(round(self.height() * ratio), 50)

    def stale(self):
        self.layer = None
        self.update()

    def resizeEvent(self, _):
        self.stale()

    def paintEvent(self, _):
        page = self.page
        if page.image is None:
            return
        size, scale, (left, top), ratio = self.seen(), page.scale(), page.corner(), self.devicePixelRatioF()
        if not self.ground or self.ground[0] != (size, scale, left, top):
            view, image = Image.new("RGB", size, BACK), page.image
            box = [max(left, 0), max(top, 0), min(left + size[0] / scale, image.width), min(top + size[1] / scale, image.height)]
            part = image.resize((max(round((box[2] - box[0]) * scale), 1), max(round((box[3] - box[1]) * scale), 1)), Image.BILINEAR, box=box)
            view.paste(part, (round(max(-left, 0) * scale), round(max(-top, 0) * scale)))
            self.ground, self.layer = ((size, scale, left, top), pixmap(view, ratio)), None
        pen = QPainter(self)
        pen.drawPixmap(0, 0, self.ground[1])
        if page.marks is not None and not page.hidden:
            if self.layer is None:
                self.layer = pixmap(marks_layer(size, page.on_canvas, scale, page.marks, page.chain, page.radius, page.shown), ratio)
            pen.drawPixmap(0, 0, self.layer)
        if self.circle:
            x, y, r, colour = self.circle
            pen.setRenderHint(QPainter.RenderHint.Antialiasing)
            pen.setPen(QPen(QColor(colour), 2))
            pen.drawEllipse(QRectF((x - r) / ratio, (y - r * e.SQUASH) / ratio, 2 * r / ratio, 2 * r * e.SQUASH / ratio))

    def place(self, event):
        ratio = self.devicePixelRatioF()
        return event.position().x() * ratio, event.position().y() * ratio

    def mousePressEvent(self, event):
        x, y = self.place(event)
        self.pressed = (event.button(), x, y) + self.page.on_map(x, y) if self.page.marks is not None else None

    def mouseMoveEvent(self, event):
        if not self.pressed:
            return
        x, y = self.place(event)
        kind, from_x, from_y, *start = self.pressed
        if kind == Qt.MouseButton.MiddleButton:
            now = self.page.on_map(x, y)
            self.page.move(start[0] - now[0], start[1] - now[1])
            return
        self.circle = from_x, from_y, self.page.pulled(start, x, y) * self.page.scale(), "#ff40ff" if kind == Qt.MouseButton.LeftButton else "#ff3030"
        self.update()

    def mouseReleaseEvent(self, event):
        pressed, self.pressed, self.circle = self.pressed, None, None
        if not pressed or pressed[0] == Qt.MouseButton.MiddleButton:
            return
        x, y = self.place(event)
        kind, from_x, from_y, *start = pressed
        far = max(abs(x - from_x), abs(y - from_y)) >= DRAG
        self.page.mark(start[0], start[1], self.page.pulled(start, x, y) if far else 0, kind == Qt.MouseButton.LeftButton,
                       bool(event.modifiers() & Qt.KeyboardModifier.ShiftModifier))

    def wheelEvent(self, event):
        self.page.zoom(*self.place(event), event.angleDelta().y() > 0)

    def keyPressEvent(self, event):
        if event.key() == Qt.Key.Key_Space:
            self.page.hide_marks(True)
        else:
            super().keyPressEvent(event)

    def keyReleaseEvent(self, event):
        if event.key() == Qt.Key.Key_Space and not event.isAutoRepeat():
            self.page.hide_marks(False)

    def focusOutEvent(self, event):
        self.page.hide_marks(False)  # the key may be let go elsewhere
        super().focusOutEvent(event)


class ExpeditionPage(QWidget):
    def __init__(self, folder=None, count=15, most=None, **settings):
        """folder: where marks and the picture of the plan are kept; settings: of plan_settings"""
        super().__init__()
        self.setObjectName("page")
        self.setAcceptDrops(True)
        settings = settings or plan_settings()
        self.folder = folder or e.FOLDER
        self.reach, self.radius, self.values, self.measured = (settings[k] for k in ("reach", "radius", "values", "measured"))
        self.output = os.path.join(self.folder, "plan.png")
        self.image, self.marks, self.saved, self.guessed, self.pool = None, None, None, False, None
        self.usual, self.sight, self.looks, self.looking = self.reach, None, queue.Queue(), False  # looks: pictures of the walls that were worked out
        self.lines = None  # the outlines of the walls on this map, also while they are not used
        self.chain, self.run, self.answers, self.loaded = [], 0, queue.Queue(), 0  # run, loaded: numbers that make late answers void
        self.shown, self.hidden, self.centre, self.zoomed, self.status = look(), False, (0, 0), 0, ""
        self.over, self.watch, self.over_on = None, None, False  # the marks over the game, who looks where its map is, and whether they are wanted
        self.eyes = QTimer(self)
        self.eyes.timeout.connect(self.look_at_game)
        self.build(count, most)
        self.clock = QTimer(self)  # answers of the threads, only while something is worked out
        self.clock.timeout.connect(self.wait)

    def build(self, count, most):
        everything = QVBoxLayout(self)
        everything.setContentsMargins(0, 0, 0, 0)
        everything.setSpacing(0)
        bar = QWidget()
        bar.setObjectName("bar")
        rows = QVBoxLayout(bar)
        rows.setContentsMargins(10, 8, 10, 8)
        row = QHBoxLayout()
        row.setSpacing(6)
        rows.addLayout(row)
        row.addWidget(button("Copied screenshot", "paste", "Uses the picture you copied last: take it with the map overlay open.", self.paste, keys="Ctrl+V"))
        row.addWidget(button("Open file", "open", "Chooses a screenshot from a file.", self.open_file))
        row.addSpacing(10)
        self.count, self.most = QSpinBox(), QSpinBox()
        self.count.setRange(1, 40)
        self.count.setValue(count)
        self.most.setRange(-1, 40)
        self.most.setSpecialValueText("any")
        self.most.setValue(-1 if most is None else most)
        for text, field, help in (("Explosives", self.count, "How many explosives you have in the game, with those already placed. Filled in from the game when nothing is placed yet."),
                                  ("Most remnants", self.most, "Every remnant makes the monsters harder. The plan sets off no more than this many.")):
            row.addWidget(label(text, "quiet"))
            row.addWidget(explain(field, text, help))
        self.walls = QCheckBox("Keep out of walls")
        self.walls.setChecked(True)
        self.walls.setFocusPolicy(Qt.FocusPolicy.NoFocus)
        self.walls.toggled.connect(self.walls_changed)
        row.addWidget(explain(self.walls, "Keep out of walls", "Places no explosive in the red shaded parts, read from the outlines of the walls on the map. If open ground is red, "
                              "click on it: a marked place counts as open. If a wall is not red, right drag a circle over it."))
        row.addSpacing(10)
        self.actions = {"plan": button("Plan", "plan", "Looks for the chain of explosives that uncovers the most, around your marks.", self.start, main=True, keys="Enter"),
                        "undo": button("Undo", "undo", "Takes back the last mark.", self.undo, keys="Ctrl+Z"),
                        "clear": button("Clear marks", "clear", "Removes every mark you made. Undo brings them back.", self.clear)}
        for made in self.actions.values():
            made.setEnabled(False)
            row.addWidget(made)
        self.on_game = button("On the game's map", "place", "Draws the planned explosives over the map in the game. Open the map there: a map without a plan is read and planned "
                              "first. The marks follow the map as you walk and let every click through. Keep the map zoom.", self.show_on_game)
        row.addWidget(self.on_game)
        row.addStretch(1)
        self.sliders = {}
        for name, text in (("lines", "Lines"), ("numbers", "Numbers"), ("frames", "Icon frames")):
            slider = QSlider(Qt.Orientation.Horizontal)
            slider.setRange(0, 100)
            slider.setValue(self.shown[name])
            slider.setFixedWidth(90)
            slider.setFocusPolicy(Qt.FocusPolicy.NoFocus)
            slider.valueChanged.connect(lambda value, name=name: self.fade(name, value))
            row.addWidget(label(text, "quiet"))
            row.addWidget(explain(slider, text, "How strongly the %s are drawn on the map." % text.lower()))
            self.sliders[name] = slider
        self.bar = Bar()
        rows.addWidget(self.bar)
        everything.addWidget(bar)
        self.views = QStackedWidget()
        nothing = QWidget()
        middle = QVBoxLayout(nothing)
        middle.addStretch(1)
        for text, name in (("Plan where the explosives go", "title"), ("Open the map overlay in the game, press PrintScreen, then come back here.\n"
                                                                    "The icons are found, and a chain that uncovers the most is drawn on the map.", "quiet")):
            line = label(text, name)
            line.setAlignment(Qt.AlignmentFlag.AlignCenter)
            middle.addWidget(line)
        middle.addSpacing(12)
        middle.addWidget(button("Use the copied screenshot", "paste", "Uses the picture you copied last.", self.paste, main=True, keys="Ctrl+V"), 0, Qt.AlignmentFlag.AlignCenter)
        middle.addStretch(1)
        self.canvas = MapView(self)
        self.views.addWidget(nothing)
        self.views.addWidget(self.canvas)
        everything.addWidget(self.views, 1)
        hint = label(HINT, "quiet", wrap=True)
        hint.setContentsMargins(12, 5, 12, 5)
        everything.addWidget(hint)
        for keys, command in (("Return", self.start), ("Enter", self.start), ("Ctrl+Z", self.undo), ("Ctrl+V", self.paste)):
            QShortcut(QKeySequence(keys), self, command, context=Qt.ShortcutContext.WidgetWithChildrenShortcut)

    def say(self, text, tone="note", done=None):
        """The line above the map; done: how much of the work is finished, 0 to 1. Without it nothing is filled."""
        self.status = text
        self.bar.show_progress(text, 0 if done is None else max(done, 0.02), 0 if done is None else 1)
        self.bar.ink(TONES[tone])

    # -- the screenshot
    def dragEnterEvent(self, event):
        if any(url.toLocalFile().lower().endswith(PICTURES) for url in event.mimeData().urls()):
            event.acceptProposedAction()

    def dropEvent(self, event):
        self.open(next(url.toLocalFile() for url in event.mimeData().urls() if url.toLocalFile().lower().endswith(PICTURES)))

    def paste(self):
        """The copied picture or picture file."""
        try:
            copied = ImageGrab.grabclipboard()
        except OSError:
            copied = None
        if isinstance(copied, Image.Image):
            return self.take(copied)
        path = next((f for f in copied or [] if f.lower().endswith(PICTURES)), None)
        if path:
            return self.open(path)
        self.say("No picture is copied: press PrintScreen in the game with the map overlay open.", "ask")

    def open_file(self):
        path = QFileDialog.getOpenFileName(self, "Screenshot with the map overlay open", "", "Pictures (*.png *.jpg *.jpeg)")[0]
        if path:
            self.open(path)

    def open(self, path):
        try:
            with Image.open(path) as picture:
                self.take(picture.convert("RGB"))
        except OSError as error:
            self.say("That picture cannot be opened: %s" % error, "ask")

    def take(self, image):
        """Starts reading a screenshot; ready() goes on when its icons are known."""
        self.run += 1
        self.loaded += 1
        image, loaded = e.fit_height(image.convert("RGB")), self.loaded
        os.makedirs(self.folder, exist_ok=True)
        self.stand_by()
        # the marks of the same screenshot come back
        saved = os.path.join(self.folder, "marks %s" % hashlib.md5(image.tobytes()).hexdigest()[:12])
        self.show_map(image, None, saved)
        self.say("Reading the map...", "busy", 0.1)
        if self.pool is None:
            self.pool = ProcessPoolExecutor(4)

        def read():
            try:
                for _ in range(4):
                    self.pool.submit(e.saved_scale)  # starts the processes while the icons are looked for
                sight = self.pool.submit(evidence, image)
                found = e.read(image)
                sight = Sight(sight.result())
                marks, state = Marks([f[:3] for f in found if f[0] not in e.MARKERS], None, sight.outlines()), store.load(saved)
                marks.sight = sight
                sure = bool(state and state["start"])
                if not sure:
                    marks.start, sure = e.detonator(image, found)
                if state:
                    marks.restore(state)
                if marks.start:
                    marks.placed = e.in_order(marks.start, [f[1:3] for f in found if f[0] == "explosive" and e.apart([f[1:3]], [marks.start])[0, 0] > START])
                marks.left = expedition_counter.on_screen(image)
                self.answers.put(("read", loaded, (marks, bool(marks.start) and not sure), None))
            except Exception as error:
                self.answers.put(("read", loaded, None, error))

        threading.Thread(target=read, daemon=True).start()
        self.clock.start(50)

    def show_map(self, image, marks, saved):
        self.image, self.marks, self.saved, self.chain = image, marks, saved, []
        self.centre, self.zoomed, self.canvas.ground = (image.width / 2, image.height / 2), 0, None
        self.views.setCurrentWidget(self.canvas)
        self.canvas.setFocus()
        self.canvas.stale()
        for made in self.actions.values():
            made.setEnabled(marks is not None)

    def ready(self, marks, guessed):
        """The icons are known: look at them and plan."""
        self.marks, self.guessed, self.lines, self.sight = marks, guessed, marks.lines, getattr(marks, "sight", None)
        self.reach = self.learned_reach()
        marks.lines = self.lines if self.walls.isChecked() else None
        self.count.setValue(marks.tally(self.count.value()))
        for made in self.actions.values():
            made.setEnabled(True)
        places = [t[1:3] for t in marks.targets] + ([marks.start] if marks.start else [])
        if places:
            xs, ys = zip(*places)
            self.centre = ((min(xs) + max(xs)) / 2, (min(ys) + max(ys)) / 2)
            width, height = self.canvas.seen()
            self.zoomed = min(width / (max(xs) - min(xs) + 160), height / (max(ys) - min(ys) + 160))
        self.canvas.stale()
        if marks.start:
            self.start()
        else:
            self.say("The detonator was not found: Shift+click on it, the plan then starts by itself.", "ask")
            self.tell_over("The detonator was not found: Shift+click it in PoE2 Tools")

    # -- where things are
    def scale(self):
        """Screen pixels per screenshot pixel; the whole screenshot is the smallest."""
        width, height = self.canvas.seen()
        return min(max(self.zoomed, min(width / self.image.width, height / self.image.height)), 8)

    def corner(self):
        """The place of the screenshot in the upper left corner; there is no empty border where the picture can fill it."""
        out = []
        for middle, seen, whole in zip(self.centre, self.canvas.seen(), (self.image.width, self.image.height)):
            seen /= self.scale()
            out.append((whole - seen) / 2 if seen >= whole else min(max(middle - seen / 2, 0), whole - seen))
        return out

    def on_map(self, x, y):
        left, top = self.corner()
        return left + x / self.scale(), top + y / self.scale()

    def on_canvas(self, x, y):
        left, top = self.corner()
        return (x - left) * self.scale(), (y - top) * self.scale()

    def pulled(self, start, x, y):
        """The radius of the circle on the ground, in sideways pixels of the screenshot."""
        return float(e.apart([start], [self.on_map(x, y)])[0, 0])

    def move(self, x, y):
        left, top = self.corner()
        width, height = self.canvas.seen()
        self.centre = (left + width / self.scale() / 2 + x, top + height / self.scale() / 2 + y)
        self.canvas.stale()

    def zoom(self, x, y, closer):
        if self.image is None:
            return
        at = self.on_map(x, y)
        self.zoomed = self.scale() * (1.25 if closer else 0.8)
        self.zoomed = self.scale()
        width, height = self.canvas.seen()
        self.centre = (at[0] + (width / 2 - x) / self.zoomed, at[1] + (height / 2 - y) / self.zoomed)
        self.canvas.stale()

    def fade(self, name, value):
        self.shown[name] = value
        self.canvas.stale()

    def hide_marks(self, hidden):
        if self.hidden != hidden:
            self.hidden = hidden
            self.canvas.update()

    # -- marks
    def mark(self, x, y, r, left, shift):
        """A click (r = 0) or a circle, with the left or the right button."""
        if left and shift:
            self.marks.remember()
            self.marks.start, self.guessed = (int(x), int(y)), False
            self.changed()
            self.start()
            return
        (self.marks.important if left else self.marks.keep_off)(x, y, r)
        self.changed()

    def walls_changed(self, on):
        if self.marks is not None:
            self.marks.lines = self.lines if on else None
            self.changed()
            self.start()

    def undo(self):
        if self.marks is not None:
            self.marks.undo()
            self.changed()

    def clear(self):
        if self.marks is not None:
            self.marks.clear()
            self.changed()

    def changed(self):
        """The old chain no longer fits the marks."""
        self.run += 1
        self.chain = []
        self.stand_by()
        self.canvas.stale()
        self.say("Marks changed: press Enter to plan." if self.marks.start else "Shift+click on the detonator.")
        store.save(self.saved, self.marks.state())

    # -- the plan
    def start(self, keep=()):
        """keep: the chain until now, when it should change as little as possible"""
        if self.marks is None:
            return
        if not self.marks.start:
            return self.say("No plan yet: Shift+click on the detonator first.", "ask")
        self.run += 1
        if self.marks.left and self.marks.left[1]:  # the number may have been changed by hand
            self.count.setValue(self.marks.tally(self.count.value()))
        run, marks, count, most = self.run, Marks(self.marks.found, None, self.marks.lines), self.count.value(), self.most.value()
        marks.restore(self.marks.state())
        marks.placed, marks.unseen = list(self.marks.placed), self.marks.unseen
        self.say("Planning...", "busy", 0)

        def step(done, total, best):
            self.answers.put(("plan", run, (best, done / total), None))
            return run == self.run

        def work():
            try:
                self.answers.put(("plan", run, (marks.plan(count, self.reach, self.radius, self.values, None if most < 0 else most, self.pool, step, keep), None), None))
            except Exception as error:
                self.answers.put(("plan", run, None, error))

        threading.Thread(target=work, daemon=True).start()
        self.clock.start(50)

    def wait(self):
        """Widgets may only be touched from their own thread, so the answers are fetched here."""
        while not self.answers.empty():
            what, number, found, error = self.answers.get()
            if number != (self.run if what == "plan" else self.loaded):
                continue
            if error:
                self.clock.stop()
                self.say("%s: %s" % ("Planning failed" if what == "plan" else "The map could not be read", error), "ask")
            elif what == "read":
                self.clock.stop()
                self.ready(*found)
            else:
                self.planned(*found)

    def planned(self, best, done):
        """best: (chain, score); done: the share that is searched, None at the end."""
        if self.chain != best[0]:
            self.chain = best[0]
            self.canvas.stale()
        text = self.told()
        if done is not None:
            return self.say(text + "   (looking for a better one)", "busy", done)
        self.clock.stop()
        if self.guessed:
            text = "START is a guess, Shift+click if it is wrong.   " + text
        self.say(text + ("" if self.measured else "   (distances are estimated)"), "done")
        m = self.marks
        e.draw(self.image, m.targets, m.start, self.chain, self.radius, m.indexes(m.must), m.indexes(m.forbid), m.avoid, m.placed, m.unseen).save(self.output)
        if self.over_on and self.watch and self.watch.follow and self.watch.on:
            self.over.plan(m.start, self.chain, self.radius, m.placed, m.unseen)  # the same map: it is still followed
        elif self.over_on:
            self.begin_over(False)

    def told(self):
        unseen = self.marks.unseen
        placed, text = len(self.marks.placed) + unseen, self.marks.summary(self.chain, self.radius)
        hint = ", %d of them not seen yet: walk past them with the map open" % unseen if unseen else ""
        return text if not placed else "%d of %d placed%s%s.   %s" % (placed, self.count.value(), hint, "" if self.chain else ", nothing more to place", text)

    def put(self, placed, left=None, latest=()):
        """Explosives were placed in the game, or one was taken back: the rest of the plan goes on from there.
        left: what the game's counter says; latest: those that were placed just now."""
        m, before = self.marks, list(self.marks.placed)
        m.lie(placed, latest)
        m.left = left or m.left
        self.count.setValue(m.tally(self.count.value()))
        if len(latest) == 1:
            self.learn_reach(m.longest(latest[0]))
        rest = self.count.value() - len(m.placed) - m.unseen
        one_more = len(latest) == 1 and len(placed) == len(before) + 1 and m.follows(latest[0], self.chain, self.reach, self.radius)
        if one_more or placed == before and len(self.chain) == rest:
            self.chain = self.chain[1:] if one_more else self.chain
            self.over.plan(m.start, self.chain, self.radius, m.placed, m.unseen)
            self.canvas.stale()
            return self.say(self.told(), "done")
        self.start(self.chain)

    # -- what is learned while playing
    def learned_reach(self):
        """How far explosives can be placed: the least of what the last maps allowed, for a map can have a bonus of its own."""
        seen = list(store.load(os.path.join(self.folder, REACH)).values())[-5:]
        return max(self.usual, min(seen)) if len(seen) >= 2 else self.usual

    def learn_reach(self, far):
        """far: how far apart two explosives were placed. Farther than thought: from here on this map is planned with it."""
        if not self.usual * 1.02 < far <= self.usual * FARTHEST:
            return
        path = os.path.join(self.folder, REACH)
        known, name = store.load(path), os.path.basename(self.saved)
        if far > known.get(name, 0):
            known[name] = round(far, 1)
            with contextlib.suppress(OSError):
                store.save(path, dict(list(known.items())[-20:]))
        self.reach = max(self.reach, far)

    def look_at_walls(self, frame, shift):
        """Another picture of the same map: the outlines are read from all of them together."""
        if not self.sight or not self.pool or self.looking:
            return
        self.looking, loaded, sight, marks, chain = True, self.loaded, self.sight, Marks(self.marks.found), list(self.chain)
        marks.restore(self.marks.state())
        marks.placed = list(self.marks.placed)

        def work():
            try:
                sight.add(self.pool.submit(evidence, frame, shift).result())
                marks.lines = sight.outlines()
                broken = marks.broken(chain)  # works out the ground too
                self.looks.put((loaded, marks.lines, marks.known, chain, broken))
            except Exception:  # the window closes, or a picture was no use: the walls stay as they were
                self.looks.put((None,) * 5)

        threading.Thread(target=work, daemon=True).start()

    def walls_seen(self):
        while not self.looks.empty():
            loaded, lines, known, chain, broken = self.looks.get()
            self.looking = False
            if loaded != self.loaded or lines is None:
                continue
            self.lines = lines
            if not self.walls.isChecked():
                continue
            self.marks.lines, self.marks.known = lines, known
            self.canvas.stale()
            if broken and chain == self.chain:
                ground = self.marks.ground()
                self.start([c for c in chain if on(ground, [c[:2]])[0]])

    # -- over the game
    def show_on_game(self):
        """The button: the plan over the map in the game, or away with it."""
        if self.over_on:
            self.end_over()
            return self.say("The marks over the game are off.")
        self.over_on = True
        self.on_game.setText("Hide from the game")
        self.over = self.over or MapMarks()
        self.begin_over(True)
        self.say("Go back to the game and open the map: the plan is drawn on it." if self.chain else "Go back to the game and open the map: it is read and planned there.", "ask")

    def begin_over(self, asked):
        """asked: the user pressed the button, so the map that is open now is the one that is wanted."""
        self.stand_by()
        m, follow = self.marks, None
        if self.chain or m and m.placed:
            follow = Follow(self.image, [t[1:3] for t in m.found])
            self.over.plan(m.start, self.chain, self.radius, m.placed, m.unseen)
        self.watch = Watch(follow, asked, not (m and (m.added or m.must or m.forbid or m.avoid)), m.placed if m else (), m.start if m else None, m.left if m else None)
        self.watch.start()
        self.eyes.start(50)

    def stand_by(self):
        """The plan is no longer valid: nothing is drawn until there is a new one."""
        if self.watch:
            self.watch.on, self.watch = False, None
        if self.over:
            self.over.plan((0, 0), [], 0)

    def end_over(self):
        self.stand_by()
        self.over_on = False
        self.eyes.stop()
        self.on_game.setText("On the game's map")
        if self.over:
            self.over.words = ""
            self.over.hide()

    def tell_over(self, words):
        if self.over_on:
            self.over.tell(words)

    def look_at_game(self):
        watch = self.watch
        self.over.follow(watch.seen if watch else None)
        self.walls_seen()
        while watch and not watch.news.empty():
            what, *more = watch.news.get()
            if what == "new":
                self.tell_over("Reading the map and planning...")
                return self.take(more[0])
            if what == "placed":
                self.put(*more)
                continue
            if what == "view":
                self.look_at_walls(*more)
                continue
            if what == "blown":
                self.over.plan((0, 0), [], 0)
                self.say("The explosives went off. The next map is planned when you open it.", "done")
                continue
            if what == "tired":
                self.end_over()
                self.say("No map was seen in the game for a long time: the marks over it are off.")
                return
            self.say("The plan is on the map in the game." if what == "found" else "The map of this plan is not on the screen: open it, at the same zoom.", "done" if what == "found" else "note")

    def close_jobs(self):
        self.end_over()
        self.run += 1
        self.loaded += 1
        self.clock.stop()
        if self.shown != dict(SHOWN) or store.exists(VIEW):
            with contextlib.suppress(OSError):  # only the sliders
                store.save(VIEW, self.shown)
        if self.pool:
            self.pool.shutdown()  # without waiting, Python 3.8 can hang when the program ends
