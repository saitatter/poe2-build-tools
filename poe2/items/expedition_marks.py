"""What is marked by hand on the map of an Expedition, and the picture of the marks and the plan. The page of the app shows it.

Needs Pillow, numpy and scipy, but no window.
"""
import json, os

from PIL import Image, ImageDraw, ImageFont

from poe2.items import expedition as e

NEAR = 16   # a click this close to an icon means the icon


class Marks:
    """What the user marked, in pixels of the screenshot. Targets are named by place, so that saved marks fit again."""

    def __init__(self, targets, start=None):
        self.found, self.start = [tuple(t) for t in targets], start
        self.added, self.must, self.forbid, self.avoid = [], [], [], []
        self.past = []

    @property
    def targets(self):
        return self.found + self.added

    def state(self):
        return {"start": self.start, "added": list(self.added), "must": list(self.must), "forbid": list(self.forbid),
                "avoid": list(self.avoid)}

    def restore(self, state):
        self.start = tuple(state["start"]) if state["start"] else self.start
        self.added = [tuple(t) for t in state["added"]]
        places = {t[1:3] for t in self.targets}
        self.must, self.forbid = ([p for p in map(tuple, state[k]) if p in places] for k in ("must", "forbid"))
        self.avoid = [tuple(a) for a in state["avoid"]]

    def remember(self):
        self.past.append(self.state())

    def undo(self):
        if self.past:
            state = self.past.pop()
            self.start = None
            self.restore(state)

    def clear(self):
        self.remember()
        self.added, self.must, self.forbid, self.avoid = [], [], [], []

    def at(self, x, y, within=NEAR):
        near = sorted((((t[1] - x) ** 2 + (t[2] - y) ** 2) ** 0.5, t[1:3]) for t in self.targets)
        return near[0][1] if near and near[0][0] <= within else None

    def inside(self, x, y, r):
        return [t[1:3] for t in self.targets if (t[1] - x) ** 2 + ((t[2] - y) / e.SQUASH) ** 2 <= r * r]

    def add(self, x, y):
        place = (int(x), int(y))
        self.added.append(("marked place",) + place)
        self.must.append(place)

    def important(self, x, y, r=0):
        """A click (r = 0) or a circle."""
        self.remember()
        if r:
            places = self.inside(x, y, r)
            self.must += [p for p in places if p not in self.must]
            self.forbid = [p for p in self.forbid if p not in places]
            if not places:
                self.add(x, y)
            return
        place = self.at(x, y)
        if place is None:
            self.add(x, y)
        elif place in self.must:
            self.must.remove(place)
            self.added = [t for t in self.added if t[1:3] != place]
        else:
            self.must.append(place)
            self.forbid = [p for p in self.forbid if p != place]

    def keep_off(self, x, y, r=0):
        """A click on an icon: no blast on it. A circle: no explosive placed in it. A click in a circle removes the circle."""
        self.remember()
        if r:
            self.avoid.append((int(x), int(y), int(r)))
            return
        place = self.at(x, y)
        if place is None:
            self.avoid = [a for a in self.avoid if (a[0] - x) ** 2 + ((a[1] - y) / e.SQUASH) ** 2 > a[2] ** 2]
        elif place in self.forbid:
            self.forbid.remove(place)
        else:
            self.forbid.append(place)
            self.must = [p for p in self.must if p != place]

    def indexes(self, places):
        return [i for i, t in enumerate(self.targets) if t[1:3] in places]

    def plan(self, count, reach, radius, values, max_remnants=None, pool=None, step=None):
        return e.plan(self.targets, self.start, count, reach * e.MARGIN, radius * e.MARGIN, values, max_remnants, self.avoid,
                      self.indexes(self.must), self.indexes(self.forbid), pool, step)

    def summary(self, chain):
        uncovered = {i for c in chain for i in c[2]}
        must = self.indexes(self.must)
        text = "Uncovers: " + (e.counted(self.targets, uncovered) or "nothing")
        if must:
            text += "  |  important: %d of %d" % (len(uncovered & set(must)), len(must))
            if not set(must) <= uncovered:
                text += " - no chain found for all (reach, explosives, remnant limit, red marks)"
        return text


SHOWN = {"lines": 60, "numbers": 80, "frames": 70}  # opacity in percent
FINE = 2  # the marks are drawn this many times larger and shrunk, for smooth edges
VIEW = os.path.join(e.FOLDER, "view.json")


def look():
    """The opacities of the last time."""
    try:
        with open(VIEW, encoding="utf-8") as f:
            saved = json.load(f)
        return {name: min(max(int(saved.get(name, value)), 0), 100) for name, value in SHOWN.items()}
    except (OSError, ValueError, AttributeError, TypeError):
        return dict(SHOWN)


def marks_layer(size, place, scale, marks, chain, radius, shown):
    """The marks as a transparent picture of the canvas; place(x, y) gives canvas pixels. Lines stay equally thin at every zoom."""
    layer = Image.new("RGBA", (size[0] * FINE, size[1] * FINE), (0, 0, 0, 0))
    pen = ImageDraw.Draw(layer)
    at = lambda p: tuple(v * FINE for v in place(*p))
    faded = lambda colour, kind: colour + "%02x" % round(shown[kind] * 2.55)

    def ring(p, r, colour, kind, width, squash=1.0):
        x, y = at(p)
        r *= scale * FINE
        pen.ellipse((x - r, y - r * squash, x + r, y + r * squash), outline=faded(colour, kind), width=width * FINE)

    def cross(p, r, colour, kind, width, squash=1.0):
        x, y = at(p)
        r *= scale * FINE
        for turn in (1, -1):
            pen.line((x - r, y - r * squash * turn, x + r, y + r * squash * turn), fill=faded(colour, kind), width=width * FINE)

    if shown["frames"]:
        for kind, tx, ty in marks.targets:
            (x, y), r = at((tx, ty)), 13 * scale * FINE
            pen.rectangle((x - r, y - r, x + r, y + r), outline=faded(e.KINDS[kind][2], "frames"), width=FINE)
    # what the user marked stays visible: only the plan and the frames fade
    full = dict.fromkeys(shown, 100)
    shown, plan = full, shown
    for x, y, r in marks.avoid:
        ring((x, y), r, "#ff3030", "frames", 2, e.SQUASH)
        cross((x, y), r * 0.7, "#ff3030", "frames", 2, e.SQUASH)
    for p in marks.must:
        ring(p, 19, "#ff40ff", "frames", 3)
    for p in marks.forbid:
        cross(p, 14, "#ff3030", "frames", 3)
    shown = plan
    if shown["lines"] and marks.start:
        route = [marks.start] + [c[:2] for c in chain]
        for a, b in zip(route, route[1:]):
            pen.line(at(a) + at(b), fill=faded("#00ff60", "lines"), width=2 * FINE)
        for p in route[1:]:
            ring(p, radius, "#00ff60", "lines", 1, e.SQUASH)
    if shown["numbers"]:
        try:
            font = ImageFont.truetype("arialbd.ttf", 14 * FINE)
        except OSError:
            font = ImageFont.load_default()
        for n, p in enumerate(([marks.start] if marks.start else []) + [c[:2] for c in chain], 0 if marks.start else 1):
            pen.text(at(p), str(n) if n else "START", fill=faded("#ffffff", "numbers"), font=font, anchor="mm", stroke_width=2 * FINE,
                     stroke_fill=faded("#000000", "numbers"))
    return layer.reduce(FINE)
