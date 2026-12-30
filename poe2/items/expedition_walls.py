"""Where the ground is open on the map of an Expedition, read from the thin outline the game draws around walls.

The outline is lavender to light blue, see-through and drawn over the scene. outlines() finds it; ground() tells the two sides
apart: the side with the icons is open, and an outline always has open ground on one side and wall on the other. On many maps the
game also lays a haze over the walls; it is used where the ground beside the icons shows that it is there. This is a reading of a picture and can be wrong in places; the page shows what it took for walls.
"""
import numpy as np
from PIL import Image
from scipy import fft, ndimage
from scipy.sparse import coo_matrix, diags
from scipy.sparse.linalg import cg

from poe2.items import expedition as e

HALF, CELL = 2, 4            # outlines are looked for at half the size of the screenshot; ground is counted in cells of this many pixels
LINE, SURE = 3.0, 5.5        # how far a line has to stand out from what is around it, and its best place
BLUE = -6.5                  # blue less the mean of red and green: grass and roots are browner than any outline
SHORT = 9                    # half pixels: shorter pieces of lines are noise
AROUND = 25                  # cells around the icons that are looked at
OPPOSITE = 0.25              # how strongly the two sides of an outline differ, next to 1 for how much neighbours are alike
FADE = 0.001                 # how fast a place far from everything known becomes unknown, which counts as wall
HAZE, HAZY = 0.12, 0.025     # how much brighter the hazy side of an outline is at least on maps that have haze, and what that counts
BORDER = 20                  # half pixels at the border of a picture that are not looked at when it is laid on another
BRIGHT = 9.0                 # no single picture counts more than this for a line
MEMORY = 6                   # so many pictures are remembered
SPECK = 12                   # cells: open ground smaller than this is a misreading
ROOM = 1                     # cells that stay free beside a wall
NOT_OPEN = ("cave", "boss", "explosive")  # icons that also lie inside an outline
TOUCHING = np.ones((3, 3))


def crests(blue):
    """How much each pixel looks like part of a thin line, brighter in blue than both sides, in the best of 12 directions."""
    height, width = blue.shape
    size = fft.next_fast_len(height + 40, True), fft.next_fast_len(width + 40, True)
    whole = fft.rfft2(blue - blue.mean(), size)
    y, x = np.mgrid[-14:15, -14:15].astype(np.float32)
    best = np.zeros(blue.shape, np.float32)
    for angle in np.pi * np.arange(12) / 12:
        along, across = x * np.cos(angle) + y * np.sin(angle), y * np.cos(angle) - x * np.sin(angle)
        look = np.exp(-along ** 2 / 32) * (1 - across ** 2) * np.exp(-across ** 2 / 2)
        look -= look.mean()
        look /= np.abs(look).sum() / 2
        fit = fft.irfft2(whole * np.conj(fft.rfft2(look, size)), size)
        np.maximum(best, np.roll(fit, (14, 14), (0, 1))[:height, :width], out=best)
    return best


def pieces(lines):
    """Connected lines: their numbers on the picture, and how long each is."""
    named, _ = ndimage.label(lines, TOUCHING)
    return named, np.array([0] + [max(p[0].stop - p[0].start, p[1].stop - p[1].start) for p in ndimage.find_objects(named)])


def evidence(image, corner=(0, 0)):
    """What one picture tells of the outlines, at half its size: how much each place looks like a line, how blue and how light it is,
    and whether it was seen. corner: where the map of the plan has its corner on this picture, so that pictures can be laid together."""
    x, y = corner
    size = image.width // CELL * CELL, int(e.HEIGHT * 0.83) // CELL * CELL
    small = np.asarray(image.convert("RGB").crop((x, y, x + size[0], y + size[1])).reduce(HALF), np.float32)
    blue = small[..., 2] - (small[..., 0] + small[..., 1]) / 2
    crest = np.maximum(crests(blue), 0)
    clear = crest / (2 + ndimage.uniform_filter(crest, 51)) * 3
    seen = np.zeros(blue.shape, np.float32)
    edge = 0 if corner == (0, 0) else BORDER  # what was not on the picture is black, and its border looks like a line
    seen[max(-y, 0) // HALF + edge:max((size[1] - max(y, 0)) // HALF - edge, 0), max(-x, 0) // HALF + edge:max((size[0] - max(x, 0)) // HALF - edge, 0)] = 1
    return np.stack([np.minimum(clear, BRIGHT), ndimage.maximum_filter(blue, 3), np.log(small.min(2) + 6), seen]).astype(np.float16)


class Sight:
    """Several pictures of one map laid together. The outline stays where it is while fire, monsters and the ground behind it change,
    so the average shows it better than any of them."""

    def __init__(self, first):
        self.mean, self.times = first[:3].astype(np.float32), first[3].astype(np.float32)

    def add(self, more):
        """The newest pictures count most: the map shows more of itself as it is explored."""
        self.times = np.minimum(self.times + more[3], MEMORY)
        self.mean += (more[:3] - self.mean) * (more[3] / np.maximum(self.times, 1))

    def outlines(self):
        return trace(*self.mean)


def trace(clear, blue, light):
    """The outline of the walls as a mask of half the size of the screenshot, and haze() of it."""
    lines = (clear > LINE) & (clear >= ndimage.maximum_filter(clear, 3) * 0.75)
    named, length = pieces(lines)
    lines &= ((ndimage.maximum(clear, named, np.arange(len(length))) > SURE) & (length >= 2 * SHORT))[named] & (blue > BLUE - 3)
    named, length = pieces(lines)
    lines &= ((ndimage.median(blue, named, np.arange(len(length))) > BLUE) & (length >= SHORT))[named]
    return lines, haze(light, lines)


def outlines(image):
    """trace() of a single screenshot of the usual height."""
    return trace(*evidence(image)[:3].astype(np.float32))


def haze(light, lines):
    """How much brighter the ground beside an outline is than that on its other side, in cells; 0 away from the lines."""
    far, (row, column) = ndimage.distance_transform_edt(~lines, return_indices=True)
    height, width = lines.shape
    y, x = np.mgrid[:height, :width]
    beside = ((far >= 3) & (far <= 11)).astype(np.float32)
    light = ndimage.uniform_filter(light, 3)
    more = (light - light[np.clip(2 * row - y, 0, height - 1), np.clip(2 * column - x, 0, width - 1)]) * beside
    more = ndimage.uniform_filter(more, 15) / np.maximum(ndimage.uniform_filter(beside, 15), 0.05) * beside
    return more[:height // 2 * 2, :width // 2 * 2].reshape(height // 2, 2, width // 2, 2).mean((1, 3))


def ground(outline, icons):
    """Where an explosive can lie, as cells of CELL pixels: True is open. outline: what outlines() gave; icons: (kind, x, y),
    the detonator too. None when no icon is on open ground.

    Every cell gets a number, positive for open: neighbours are alike, the two sides of an outline are opposite, the icons are
    open. All of that together is one system of equations, so a gap in an outline or a stray line changes little."""
    lines, hazy = outline[0].copy(), outline[1]
    height, width = hazy.shape
    icons = [(kind, int(x), int(y)) for kind, x, y in icons if 0 <= x < width * CELL and 0 <= y < height * CELL]
    if all(kind in NOT_OPEN for kind, _, _ in icons):
        return None
    named, length = pieces(lines)
    for _, x, y in icons:  # the frame of an icon is no wall
        x, y = x // HALF, y // HALF
        near = np.unique(named[max(y - 9, 0):y + 10, max(x - 9, 0):x + 10])
        lines[np.isin(named, [n for n in near if n and length[n] <= 20])] = False
    # only what is around the icons
    xs, ys = [x // CELL for _, x, _ in icons], [y // CELL for _, _, y in icons]
    left, top, right, bottom = max(min(xs) - AROUND, 0), max(min(ys) - AROUND, 0), min(max(xs) + AROUND, width), min(max(ys) + AROUND, height)
    lines, hazy = lines[top * 2:bottom * 2, left * 2:right * 2], hazy[top:bottom, left:right]
    rows, columns = hazy.shape
    clear = ~lines.reshape(rows, 2, columns, 2).any((1, 3))
    number, free = np.arange(rows * columns).reshape(rows, columns), clear.ravel()
    ties = [(a.ravel(), b.ravel(), 1.0) for a, b in ((number[:-1], number[1:]), (number[:, :-1], number[:, 1:]))]
    far, (row, column) = ndimage.distance_transform_edt(~lines, return_indices=True)
    y, x = np.where((far >= 2.5) & (far <= 5.5))
    over_y, over_x = 2 * row[y, x] - y, 2 * column[y, x] - x  # the same place on the other side of the line
    inside = (over_y >= 0) & (over_x >= 0) & (over_y < rows * 2) & (over_x < columns * 2)
    y, x, over_y, over_x = y[inside], x[inside], over_y[inside], over_x[inside]
    straight = np.abs(far[over_y, over_x] - far[y, x]) < 1.2
    ties.append((number[y // 2, x // 2][straight], number[over_y // 2, over_x // 2][straight], -OPPOSITE))
    ties = [(a[good], b[good], np.full(good.sum(), tie)) for a, b, tie in ties for good in [free[a] & free[b] & (a != b)]]
    a, b, tie = map(np.concatenate, zip(*ties))
    ties = coo_matrix((tie, (a, b)), shape=(rows * columns,) * 2).tocsr()
    ties = ties + ties.T
    seeds = np.zeros((rows, columns), bool)
    for kind, x, y in icons:
        if kind not in NOT_OPEN:
            x, y = x // CELL - left, y // CELL - top
            seeds[max(y - 1, 0):y + 2, max(x - 1, 0):x + 2] = True
    seeds &= clear
    pull, hold = seeds.ravel() * 1.0, seeds.ravel() + FADE
    # is the ground beside the icons the clear side of its outlines? Then haze means wall on this map
    beside = ndimage.binary_dilation(seeds, iterations=8, mask=clear) & (hazy != 0)
    lit = -float(np.median(hazy[beside])) if beside.sum() >= 50 else 0
    if lit >= HAZE:
        sign = np.clip(-hazy.ravel() / lit, -1, 1) * HAZY * free
        pull, hold = pull + sign, hold + np.abs(sign)
    whole = np.asarray(abs(ties).sum(1)).ravel() + hold
    found = cg(diags(whole).tocsr() - ties, pull, rtol=1e-4, maxiter=1500, M=diags(1 / whole))[0].reshape(rows, columns)
    # a little away from the walls: a click is not exact; and no specks of a few cells
    found = (found > 0) & (ndimage.distance_transform_edt(clear) > ROOM)
    named, _ = ndimage.label(found)
    out = np.zeros((height, width), bool)
    out[top:bottom, left:right] = found & (np.bincount(named.ravel()) >= SPECK)[named]
    return out


def on(ground, spots):
    """Which of the spots (x, y) are on open ground; outside what was read nothing is known, and it counts as closed."""
    x, y = (np.asarray(spots, float).reshape(-1, 2) // CELL).astype(int).T
    height, width = ground.shape
    seen = (x >= 0) & (y >= 0) & (x < width) & (y < height)
    out = np.zeros(len(x), bool)
    out[seen] = ground[y[seen], x[seen]]
    return out


def crossed(ground, a, b):
    """Whether a wall lies on the straight way from each a to its b: explosives are joined by a wire, and walls stop that too."""
    a, b = np.asarray(a, float).reshape(-1, 2), np.asarray(b, float).reshape(-1, 2)
    if not len(a):
        return np.zeros(0, bool)
    free = ndimage.binary_dilation(ground, iterations=ROOM)  # beside a wall is no wall
    many = int(np.abs(b - a).max() // (CELL / 2)) + 2
    return sum((~on(free, a + (b - a) * part)).astype(int) for part in np.linspace(0, 1, many)) >= 2


def shade(ground, icons, reach=60):
    """What was taken for walls around the icons, as a red see-through picture and the place of its corner on the screenshot."""
    xs, ys = ([int(i[n]) // CELL for i in icons] for n in (1, 2))
    left, top = max(min(xs) - reach // CELL, 0), max(min(ys) - reach // CELL, 0)
    part = ~ground[top:max(ys) + reach // CELL, left:max(xs) + reach // CELL]
    return Image.fromarray(np.where(part[..., None], np.array([255, 40, 40, 255], "uint8"), np.zeros(4, "uint8"))), (left * CELL, top * CELL)
