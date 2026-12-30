"""What is marked by hand on the map of an Expedition, and the picture of the marks and the plan. The page of the app shows it.

Needs Pillow, numpy and scipy, but no window.
"""
import os

from PIL import Image, ImageDraw, ImageFont

from poe2.core import store
from poe2.items import expedition as e
from poe2.items import expedition_walls as walls

ASIDE = 12  # so far beside its place an explosive still counts as the planned one
KEEP = 0.95 # how good a plan close to the one until now has to be, next to the best
NEAR = 16   # a click this close to an icon means the icon


class Marks:
    """What the user marked, in pixels of the screenshot. Targets are named by place, so that saved marks fit again."""

    def __init__(self, targets, start=None, lines=None):
        """lines: the outlines of the walls (expedition_walls.outlines), None to place explosives anywhere"""
        self.lines, self.known = lines, (None, None)
        self.placed = []  # the explosives that lie in the game already, in the order of the chain
        self.left, self.unseen = None, 0  # (how many the game says are left, whether any is placed); placed ones that were never seen
        self.last = None  # the one that was placed last, when that was seen
        self.found, self.start = [tuple(t) for t in targets], start
        self.added, self.must, self.forbid, self.avoid = [], [], [], []
        self.past = []

    @property
    def targets(self):
        return self.found + self.added

    def ground(self):
        """The open ground, or None when walls are not looked at. A place marked by hand counts as open: that corrects a
        wrong wall. So does one where an explosive lies."""
        if self.lines is None or not self.start:
            return None
        icons = tuple(self.targets) + (("detonator",) + tuple(self.start),) + tuple(("placed",) + tuple(p) for p in self.placed)
        if self.known[0] != icons:
            self.known = icons, walls.ground(self.lines, icons)
        return self.known[1]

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

    def covered(self, radius):
        """Indexes of the targets in the blast of the placed explosives."""
        if not self.placed or not self.targets:
            return set()
        near = e.apart([t[1:3] for t in self.targets], self.placed) <= radius
        return {i for i, hit in enumerate(near.any(1)) if hit}

    def tally(self, count):
        """How many explosives there are in all, by the number in the game; count: what was thought until now."""
        self.unseen = 0
        if not self.left:
            return count
        left, any_placed = self.left
        if not any_placed:
            return left or count
        self.unseen = max(count - left - len(self.placed), 0)
        return left + len(self.placed) + self.unseen

    def lie(self, places, latest=()):
        """places: all placed explosives that were seen. latest: those that were placed just now. One that was only walked past
        lies somewhere in the chain, not at its end."""
        latest = e.in_order(self.placed[-1] if self.placed else self.start, list(latest))
        kept = [p for p in self.placed if p in places and p not in latest]
        self.last = self.last if self.last in kept else None
        if len(kept) + len(latest) < len(places):
            kept = e.in_order(self.start, [p for p in places if p != self.last and p not in latest]) + ([self.last] if self.last else [])
        self.placed = kept + latest
        self.last = latest[-1] if latest else self.last

    def plan(self, count, reach, radius, values, max_remnants=None, pool=None, step=None, keep=()):
        """The chain of the explosives that are left, after those that are placed. keep: places of the plan until now; a plan
        close to them is preferred when it is about as good, so that one explosive a little aside does not turn everything over."""
        done = self.covered(radius)
        left = [i for i in range(len(self.targets)) if i not in done]
        targets, must, forbid = ([self.targets[i] for i in left],) + tuple([left.index(i) for i in self.indexes(p) if i in left] for p in (self.must, self.forbid))
        if max_remnants is not None:
            max_remnants = max(max_remnants - sum(self.targets[i][0] == "remnant" for i in done), 0)
        count, start, ground = count - len(self.placed) - self.unseen, self.placed[-1] if self.placed else self.start, self.ground()
        reach, radius = reach * e.MARGIN, radius * e.MARGIN
        named = lambda found: ([(x, y, [left[i] for i in new]) for x, y, new in found[0]], found[1])
        near = ([], 0.0)
        if keep and targets and count > 0:
            near = e.search_chain(targets, start, count, reach, radius, values, max_remnants, self.avoid, 0, [c[:2] for c in keep], must, forbid, ground)
        best = e.plan(targets, start, count, reach, radius, values, max_remnants, self.avoid, must, forbid, pool,
                      step and (lambda n, total, found: step(n, total, named(near if near[1] >= KEEP * found[1] else found))), ground)
        return named(near if near[0] and near[1] >= KEEP * best[1] else best)

    def follows(self, place, chain, reach, radius):
        """Whether the rest of the chain still holds after an explosive was placed there instead of at its first place."""
        if not chain or e.apart([place], [chain[0][:2]])[0, 0] > ASIDE:
            return False
        lost = [i for i in chain[0][2] if e.apart([place], [self.targets[i][1:3]])[0, 0] > radius]
        return not lost and (len(chain) == 1 or e.apart([place], [chain[1][:2]])[0, 0] <= reach * e.MARGIN)

    def broken(self, chain):
        """Whether the chain is known now to go through a wall, or to stand in one."""
        ground, spots = self.ground(), [tuple(c[:2]) for c in chain]
        if ground is None or not spots:
            return False
        route = [self.placed[-1] if self.placed else self.start] + spots
        through = walls.crossed(ground, route[:-1], route[1:])
        return bool(through[1 if not self.placed else 0:].any() or not walls.on(ground, spots).all())

    def longest(self, latest):
        """How far apart the game let explosives be placed: from the newest one to the closest of the others."""
        others = [p for p in self.placed if p != latest] + [self.start]
        return float(e.apart([latest], others).min()) if not self.unseen else 0.0

    def summary(self, chain, radius=0):
        if not chain and not self.placed and self.lines is not None:
            return "No place for an explosive was found on open ground: click on open ground beside the detonator, or switch off Keep out of walls"
        uncovered = {i for c in chain for i in c[2]} | self.covered(radius)
        must = self.indexes(self.must)
        text = "Uncovers: " + (e.counted(self.targets, uncovered) or "nothing")
        if must:
            text += "  |  important: %d of %d" % (len(uncovered & set(must)), len(must))
            if not set(must) <= uncovered:
                text += " - no chain found for all (reach, explosives, remnant limit, red marks)"
        return text


SHOWN = {"lines": 60, "numbers": 80, "frames": 70}  # opacity in percent
WALLS = 30  # how strongly walls are shaded, in percent of the icon frames
FINE = 2  # the marks are drawn this many times larger and shrunk, for smooth edges
VIEW = os.path.join(e.FOLDER, "view")


def look():
    """The opacities of the last time."""
    try:
        saved = store.load(VIEW)
        return {name: min(max(int(saved.get(name, value)), 0), 100) for name, value in SHOWN.items()}
    except (OSError, ValueError, AttributeError, TypeError):
        return dict(SHOWN)


def walled(layer, ground, marks, place, scale, strength):
    """Shades what was taken for walls on the layer."""
    red, corner = walls.shade(ground, list(marks.targets) + [("detonator",) + tuple(marks.start)])
    left, top = (v * FINE for v in place(*corner))
    side = walls.CELL * scale
    # only the part that is seen: zoomed in, the whole would be huge
    box = [max(-left / side, 0), max(-top / side, 0), min((layer.width - left) / side, red.width), min((layer.height - top) / side, red.height)]
    if box[0] >= box[2] or box[1] >= box[3]:
        return
    red = red.getchannel("A").resize((max(round((box[2] - box[0]) * side), 1), max(round((box[3] - box[1]) * side), 1)), Image.BILINEAR, box=box)
    layer.paste(Image.new("RGBA", red.size, (255, 40, 40, round(strength * 2.55))), (round(max(left, 0)), round(max(top, 0))), red.point(lambda v: 255 * (v > 127)))


def marks_layer(size, place, scale, marks, chain, radius, shown):
    """The marks as a transparent picture of the canvas; place(x, y) gives canvas pixels. Lines stay equally thin at every zoom."""
    layer = Image.new("RGBA", (size[0] * FINE, size[1] * FINE), (0, 0, 0, 0))
    ground = marks.ground() if shown["frames"] else None
    if ground is not None:
        walled(layer, ground, marks, place, scale * FINE, shown["frames"] * WALLS / 100)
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
        for p in marks.placed:
            ring(p, radius, "#b0b0b0", "lines", 1, e.SQUASH)
        laid = [at(p) for p in [marks.start] + marks.placed]
        for a, b in zip(laid, laid[1:]):
            pen.line(a + b, fill=faded("#b0b0b0", "lines"), width=FINE)
        route = [marks.placed[-1] if marks.placed else marks.start] + [c[:2] for c in chain]
        for a, b in zip(route, route[1:]):
            pen.line(at(a) + at(b), fill=faded("#00ff60", "lines"), width=2 * FINE)
        for p in route[1:]:
            ring(p, radius, "#00ff60", "lines", 1, e.SQUASH)
    if shown["numbers"]:
        try:
            font = ImageFont.truetype("arialbd.ttf", 14 * FINE)
        except OSError:
            font = ImageFont.load_default()
        for n, p in enumerate(([marks.start] if marks.start else []) + marks.placed + [c[:2] for c in chain], 0 if marks.start else 1):
            name = str(n + marks.unseen) if n > len(marks.placed) else "START" if not n else "" if marks.unseen else str(n)
            pen.text(at(p), name, fill=faded("#a0a0a0" if 0 < n <= len(marks.placed) else "#ffffff", "numbers"), font=font, anchor="mm", stroke_width=2 * FINE,
                     stroke_fill=faded("#000000", "numbers"))
    return layer.reduce(FINE)
