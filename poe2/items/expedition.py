"""Plan where to place Expedition explosives, from a screenshot with the map overlay open.

It finds the icons on the overlay, searches for the chain of explosives that uncovers the most value and draws it on a copy of
the screenshot. It only reads a picture: placing the explosives is up to the player.

Usage: python -m poe2.items.expedition --window [screenshot.png]   (mark places by hand; without a file: the copied picture)
       python -m poe2.items.expedition screenshot.png [--explosives 15] [--max-remnants 5] [--start X,Y] [--avoid X,Y,R]
       [--values currency=5,unique=1] [--range-bonus 20] [--radius-bonus 10]
       python -m poe2.items.expedition screenshot.png --learn "golden chest=X,Y"   (an icon that is not recognised)
       python -m poe2.items.expedition screenshot.png --calibrate   (one explosive placed as far from the detonator as possible)
"""
import argparse, os, sys, urllib.request
from concurrent.futures import ProcessPoolExecutor, ThreadPoolExecutor, as_completed

import numpy as np
from PIL import Image, ImageDraw, ImageFont
from scipy import fft, ndimage

from poe2.core import config, store

FOLDER = os.path.join(config.ROOT, "data", "expedition")
SOURCE = "https://cdn.poe2db.tw/image/Art/2DArt/minimap/player/%s.webp"
# kind: (icon, relative value, colour). The values are a judgement, not prices: change them with --values.
KINDS = {
    # the game draws the normal currency chest with this art; the golden one has to be learned from a screenshot
    "golden chest": (None, 12, "#ffe600"),
    "currency": ("RewardChestCurrencyRare", 4, "#e8b430"),
    "unique": ("RewardChestUnique", 2, "#ff5030"),
    "maps": ("RewardChestMaps", 2, "#ffffff"),
    "generic": ("RewardChestGeneric", 1.5, "#cccccc"),
    "runes": ("RewardChestRunes", 3, "#50a0ff"),
    "expedition": ("RewardChestExpedition", 3, "#90a0ff"),
    "fragments": ("RewardChestFragment", 3, "#c04040"),
    "gems": ("RewardChestGems", 1.5, "#40d080"),
    "trinkets": ("RewardChestTrinkets", 2, "#a060ff"),
    "essence": ("RewardChestEssence", 2, "#5050ff"),
    "armour": ("RewardChestArmour", 1, "#a0b0c0"),
    "weapons": ("RewardChestWeapons", 1, "#a0b0c0"),
    "boss": ("ExpeditionBoss", 8, "#ff00ff"),
    "point of interest": ("ExpeditionPOI", 3, "#a0e8ff"),
    "cave": ("ExpeditionCavernEntrance", 3, "#00e0ff"),
    "remnant": ("Expedition2RemnantActive", 3, "#4090ff"),
    "marked place": (None, 3, "#ffffff"),
    "detonator": ("ExpeditionDetonator", 0, "#ffffff"),
    "explosive": ("ExpeditionDynamite", 0, "#ffffff"),
}
MARKERS = ("detonator", "explosive")
MUST = 1000            # what an important place adds: more than everything else together
HEIGHT = 1440          # screenshots are scaled to this height, all pixel numbers below are at this height
ICONS = (22, 23)       # side of an icon on the overlay; it falls between the two
PLACED = (33, 34)      # side of a placed explosive, which is drawn larger
THRESHOLD = 0.7        # lowest correlation that counts as an icon
STRICT = {"cave": 0.85}  # little more than a light and a dark half: many patches of ground resemble it
LEARNED = 21           # side of the piece of a screenshot kept by --learn
RANGE, RADIUS = 87, 30  # grid units, from the ExpeditionIcons plugin; not stated by the game
SCALE = 1.27           # overlay pixels per grid unit sideways at the default map zoom: an estimate until --calibrate
SQUASH = 0.8           # the overlay is seen from an angle: up and down are this much shorter
MARGIN = 0.92          # stay this far inside the reach, clicks are not exact
CROSS = 2.0            # what a wire through a wall costs, in average icons: a wall can be a misreading, so it is not ruled out
COARSE = 5             # travel spots per reach; fewer lose good chains
BOOST = 0.04           # what one remnant adds to everything uncovered with it or later, a guess


def icon(name):
    """The game's icon, downloaded once."""
    path = os.path.join(FOLDER, name + ".webp")
    if not os.path.exists(path):
        os.makedirs(FOLDER, exist_ok=True)
        request = urllib.request.Request(SOURCE % name, headers={"User-Agent": "Mozilla/5.0"})
        with urllib.request.urlopen(request, timeout=30) as answer:
            data = answer.read()
        with open(path, "wb") as f:
            f.write(data)
    return Image.open(path).convert("RGBA")


class Picture:
    """A picture prepared once, to look for many templates in it."""

    def __init__(self, image):
        pixels = np.asarray(image.convert("RGB"), dtype=np.float32) / 255
        pixels = pixels - pixels.mean()
        self.size = pixels.shape[:2]
        self.shape = [fft.next_fast_len(n + 64, real=True) for n in self.size]
        self.colours = [self.forward(pixels[..., c]) for c in range(3)]
        self.squares = self.forward((pixels ** 2).sum(2))

    def forward(self, a):
        return fft.rfft2(a, self.shape)

    def back(self, a, size):
        """The correlation with a template of this size, placed on the template's centre."""
        full = fft.irfft2(a, self.shape)
        top = size // 2
        return np.roll(full, (top, top), (0, 1))[:self.size[0], :self.size[1]]

    def correlation(self, template):
        """How well a square template with transparency fits at each place, -1 to 1.

        Each colour is compared around its own mean: otherwise plain yellow ground looks like a golden icon."""
        pixels = np.asarray(template, dtype=np.float32) / 255
        weight = np.where(pixels[..., 3] > 0.5, pixels[..., 3], 0)
        total, size = weight.sum(), len(weight)
        colour = pixels[..., :3] - (pixels[..., :3] * weight[..., None]).sum((0, 1)) / total
        norm = (colour ** 2 * weight[..., None]).sum()
        mask = np.conj(self.forward(weight))
        cross = self.back(sum(self.colours[c] * np.conj(self.forward(colour[..., c] * weight)) for c in range(3)), size)
        spread = self.back(self.squares * mask, size)
        for c in range(3):
            spread = spread - self.back(self.colours[c] * mask, size) ** 2 / total
        # a nearly flat patch would divide by nothing
        return cross / np.sqrt(np.maximum(spread, total * 3e-3) * norm)


def learned_path(kind):
    return os.path.join(FOLDER, "learned " + kind + ".png")


def learn(image, kind, x, y):
    """Keep the icon at x, y as the template of a kind; only a disc, the corners are ground."""
    half = LEARNED // 2
    piece = image.convert("RGBA").crop((x - half, y - half, x + half + 1, y + half + 1))
    mask = Image.new("L", piece.size, 0)
    ImageDraw.Draw(mask).ellipse((1, 1, LEARNED - 2, LEARNED - 2), fill=255)
    piece.putalpha(mask)
    return piece


def templates():
    """{kind: [pictures to look for]}"""
    out = {}
    for kind, (name, _, _) in KINDS.items():
        out[kind] = [icon(name).resize((size, size), Image.LANCZOS) for size in (PLACED if kind == "explosive" else ICONS)] if name else []
        if os.path.exists(learned_path(kind)):
            with Image.open(learned_path(kind)) as saved:
                out[kind].append(saved.convert("RGBA"))
    return out


class Search:
    """Looks for icons on a picture of half the size first and measures only the promising places on the full one."""
    PAD = 32
    LOWER = 0.25  # half the size blurs: how much worse a real icon may fit there

    def __init__(self, image):
        self.half = Picture(image.convert("RGB").reduce(2))
        pixels = np.asarray(image.convert("RGB"), dtype=np.float32) / 255
        self.size = pixels.shape[:2]
        self.pixels = np.pad(pixels - pixels.mean(), ((self.PAD,) * 2, (self.PAD,) * 2, (0, 0)))

    def fit(self, template, xs, ys):
        """The same number as Picture.correlation(), at these places only."""
        pixels = np.asarray(template, dtype=np.float32) / 255
        size = len(pixels)
        weight = np.where(pixels[..., 3] > 0.5, pixels[..., 3], 0)
        total = weight.sum()
        colour = pixels[..., :3] - (pixels[..., :3] * weight[..., None]).sum((0, 1)) / total
        weights = np.repeat(weight[..., None], 3, 2)
        norm = (colour ** 2 * weights).sum()
        step, out = np.arange(size) - size // 2 + self.PAD, []
        for part in np.array_split(np.arange(len(xs)), len(xs) // 2000 + 1):
            patch = self.pixels[ys[part, None, None] + step[:, None], xs[part, None, None] + step[None]]
            cross = np.tensordot(patch, colour * weights, 3)
            means = np.einsum("nijc,ij->nc", patch, weight)
            spread = np.tensordot(patch ** 2, weights, 3) - (means ** 2).sum(1) / total
            out.append(cross / np.sqrt(np.maximum(spread, total * 3e-3) * norm))
        return np.concatenate(out)

    def promising(self, template, least, most=150):
        """Places on the full picture around the peaks on the small one."""
        small = template.resize((round(template.width / 2),) * 2, Image.BOX)
        fit = self.half.correlation(small)
        ys, xs = np.where((fit >= least) & (fit == ndimage.maximum_filter(fit, 3)))
        order = np.argsort(-fit[ys, xs])[:most]
        xs, ys = xs[order] * 2, ys[order] * 2
        # one look at each place first; the pixels around it only where that is not far off
        inside = (xs < self.size[1]) & (ys < self.size[0])
        xs, ys = xs[inside], ys[inside]
        close = np.max([self.fit(template, xs + i, ys + i) for i in range(3)], axis=0) >= least - 0.2
        around = np.array([(x, y) for y in range(-2, 4) for x in range(-2, 4)])
        places = (np.stack([xs[close], ys[close]], 1)[:, None] + around[None]).reshape(-1, 2)
        places = np.unique(places[(places >= 0).all(1) & (places[:, 0] < self.size[1]) & (places[:, 1] < self.size[0])], axis=0)
        return places[:, 0], places[:, 1]


def find_icons(image, looks, threshold=THRESHOLD):
    """[(kind, x, y, fit)]: the best fitting kind at each place, one icon per place."""
    search = image if isinstance(image, Search) else Search(image)

    def places(job):
        kind, look = job
        least = STRICT.get(kind, threshold)
        xs, ys = search.promising(look, least - search.LOWER)
        fit = search.fit(look, xs, ys)
        return [(float(fit[i]), kind, int(xs[i]), int(ys[i])) for i in np.where(fit >= least)[0]]

    with ThreadPoolExecutor(8) as pool:
        found = list(pool.map(places, [(kind, look) for kind, pictures in looks.items() for look in pictures]))
    kept = []
    for fit, kind, x, y in sorted((f for part in found for f in part), reverse=True):
        if all((x - k[1]) ** 2 + (y - k[2]) ** 2 > 100 for k in kept):
            kept.append((kind, x, y, fit))
    return kept


def apart(a, b):
    """Distances on the ground, in sideways overlay pixels, between every point of a and of b."""
    a, b = np.asarray(a, float).reshape(-1, 2), np.asarray(b, float).reshape(-1, 2)
    d = a[:, None] - b[None]
    return np.hypot(d[..., 0], d[..., 1] / SQUASH)


def useful(spots, covers, coarse):
    """Indexes of the spots worth trying: the outermost of those that uncover the same, and a coarse grid to travel over."""
    groups = {}
    for i, row in enumerate(covers):
        key = row.tobytes() if row.any() else tuple((spots[i] // coarse).astype(int))
        groups.setdefault(key, []).append(i)
    keep = set()
    for ids in groups.values():
        x, y = spots[ids].T
        if covers[ids[0]].any():
            keep.update(ids[int(k)] for k in (
                x.argmin(), x.argmax(), y.argmin(), y.argmax(),
                (x + y).argmin(), (x + y).argmax(), (x - y).argmin(), (x - y).argmax()))
        else:
            keep.add(ids[len(ids) // 2])
    return sorted(keep)


def plan(targets, start, count, reach, radius, values, max_remnants=None, avoid=(), must=(), forbid=(), pool=None, step=None, ground=None):
    """The best chain of several searches, as [(x, y, [indexes of targets uncovered])], and its value.

    must: indexes of targets that come before all others, as many as can be reached; forbid: those no blast may touch.
    One search depends on where its grid happens to lie, so it is repeated on shifted grids and then around the best chains.
    ground: open ground as expedition_walls.ground gives it; nothing is placed outside it.
    pool: a ProcessPoolExecutor makes it several times faster (threads wait for each other here).
    step: called as step(done, total, best so far) after every search; when it returns False the rest is dropped."""
    if not targets or count < 1:
        return [], 0.0
    own = None if pool else ThreadPoolExecutor(4)
    pool, shifts, tries = pool or own, (0, 0.25, 0.5, 0.75), 3
    best, done = ([], 0.0), 0
    try:
        jobs = [(shift, None) for shift in shifts]
        first = []
        for _ in range(2):
            asked = [pool.submit(search_chain, targets, start, count, reach, radius, values, max_remnants, avoid, shift, around, must, forbid, ground)
                     for shift, around in jobs]
            for answer in as_completed(asked):
                done += 1
                best = max(best, answer.result(), key=lambda found: found[1])
                if step and step(done, len(shifts) + tries, best) is False:
                    for other in asked:
                        other.cancel()
                    return best
            first += [a.result() for a in asked]
            first.sort(key=lambda found: -found[1])
            jobs = [(0, [c[:2] for c in found[0]]) for found in first[:tries] if found[0]]
        return max(first, key=lambda found: found[1])
    finally:
        if own:
            own.shutdown(wait=False)


NEVER = -1e9


def search_chain(targets, start, count, reach, radius, values, max_remnants, avoid, shift, around, must=(), forbid=(), ground=None, width=10):
    """One search on one grid; with around (places of a chain) on a finer grid near them only.

    Beam search: after each explosive the best few chains ending at every spot are kept, so a chain that first has to travel is
    not lost to one that grabs what is near. targets are (kind, x, y). It is not a proof of the best chain."""
    points = np.array([t[1:3] for t in targets], float)
    value = np.array([values.get(t[0], 0) for t in targets], float)
    needed = np.array([MUST if i in must else 0 for i in range(len(targets))], float)
    remnant = np.array([t[0] == "remnant" for t in targets])
    step = max(radius / (6.0 if around else 3.0), 2)
    everything = np.vstack([points, [start]])
    low, high = everything.min(0) - radius / 2 - step * shift, everything.max(0) + radius / 2
    grid = np.array([(x, y) for x in np.arange(low[0], high[0], step) for y in np.arange(low[1], high[1], step)])
    spots = np.vstack([grid, points])
    for x, y, r in avoid:
        spots = spots[apart(spots, [(x, y)])[:, 0] > r]
    if ground is not None:
        from poe2.items.expedition_walls import on
        spots = spots[on(ground, spots)]
    if around:
        spots = np.vstack([spots[(apart(spots, around) <= radius * 0.8).any(1)], around])
    if len(forbid):
        # the full blast, not the one with a margin
        spots = spots[(apart(spots, points[list(forbid)]) > radius / MARGIN + 3).all(1)]
    if not len(spots):
        return [], 0.0
    covers = apart(spots, points) <= radius
    chosen = useful(spots, covers, reach / COARSE / (2 if around else 1))
    spots, covers = spots[chosen], covers[chosen]
    near = np.vstack([apart(part, spots) <= reach for part in np.array_split(spots, len(spots) // 200 + 1)])
    through = np.zeros_like(near)
    start_through, cost = np.zeros(len(spots), bool), 0.0
    if ground is not None and value.any():
        from poe2.items.expedition_walls import crossed
        cost, (one, other) = CROSS * float(value[value > 0].mean()), np.where(np.triu(near, 1))
        blocked = crossed(ground, spots[one], spots[other])
        through[one[blocked], other[blocked]] = through[other[blocked], one[blocked]] = True
        close = np.where(apart([start], spots)[0] <= reach)[0]
        start_through[close] = crossed(ground, np.repeat([start], len(close), 0), spots[close])
        if start_through[close].all():  # a misreading around the detonator
            start_through[:] = False
    # neighbouring spots are handled together, with only the chains that end near them: all against all takes gigabytes
    tile = (spots // (reach / 2)).astype(int)
    tiles = [np.where((tile == t).all(1))[0] for t in np.unique(tile, axis=0)]
    reaching = [near[:, t].any(1) for t in tiles]
    names = np.random.RandomState(0).random_sample(len(targets))    # their sum tells sets of targets apart
    worth, is_remnant, must_worth = value.astype(np.float32), remnant.astype(np.float32), needed.astype(np.float32)
    taken = np.zeros((1, len(targets)), bool)
    score, chains, last = np.zeros(1), [()], None
    from_start = apart([start], spots)[0] <= reach
    best = (0.0, ())
    for _ in range(count):
        rows, spot_ids, scores = [], [], []
        for t, reaches in zip(tiles, reaching):
            ids = np.zeros(1, int) if last is None else np.where(reaches[last])[0]
            if not len(ids):
                continue
            allowed = from_start[None, t] if last is None else near[last[ids]][:, t]
            left, reached = (~taken[ids]).astype(np.float32), covers[t].T.astype(np.float32)
            remnants = (taken[ids] & remnant).sum(1)[:, None] + (left * is_remnant) @ reached
            total = score[ids][:, None] + ((left * worth) @ reached) * (1 + BOOST * remnants)
            if len(must):
                total = total + (left * must_worth) @ reached
            total = total - cost * (start_through[None, t] if last is None else through[last[ids]][:, t])
            total[~allowed] = NEVER
            if max_remnants is not None:
                total[remnants > max_remnants] = NEVER
            # the best few of every column, without sorting all of it
            most = min(width * 3, len(ids))
            order = np.argpartition(-total, most - 1, axis=0)[:most]
            order = np.take_along_axis(order, np.argsort(-np.take_along_axis(total, order, 0), axis=0, kind="stable"), 0)
            top = np.take_along_axis(total, order, 0)
            # of chains that end here with the same targets only the best stays
            sets = (taken[ids][order] | covers[t][None]) @ names
            same = np.tril(np.abs(sets[:, None] - sets[None]).transpose(2, 0, 1) < 1e-9, -1).any(2).T
            good = (top > NEVER / 2) & ~same
            good &= np.cumsum(good, axis=0) <= width
            r, c = np.where(good)
            rows.append(ids[order[r, c]])
            spot_ids.append(t[c])
            scores.append(top[r, c])
        if not rows or not sum(map(len, rows)):
            break
        rows, last, score = np.concatenate(rows), np.concatenate(spot_ids), np.concatenate(scores)
        taken = taken[rows] | covers[last]
        chains = [chains[r] + (s,) for r, s in zip(rows, last)]
        top = int(np.argmax(score))
        if score[top] > best[0] + 1e-9:
            best = (float(score[top]), chains[top])
    done, chain = np.zeros(len(targets), bool), []
    for s in best[1]:
        new = covers[s] & ~done
        done |= new
        chain.append((float(spots[s][0]), float(spots[s][1]), [int(i) for i in np.where(new)[0]]))
    return chain, best[0]


def in_order(start, placed):
    """Placed explosives in the likely order of the chain: always on to the nearest one."""
    left, out = list(placed), []
    while left:
        out.append(left.pop(int(apart([out[-1] if out else start], left)[0].argmin())))
    return out


def draw(image, targets, start, chain, radius, must=(), forbid=(), avoid=(), placed=(), unseen=0):
    """A copy of the picture with the icons, the marks and the chain on it."""
    image = image.convert("RGB")
    pen = ImageDraw.Draw(image)
    try:
        font = ImageFont.truetype("arialbd.ttf", 20)
    except OSError:
        font = ImageFont.load_default()
    for kind, x, y in targets:
        pen.rectangle((x - 13, y - 13, x + 13, y + 13), outline=KINDS[kind][2], width=2)
    for x, y, r in avoid:
        pen.ellipse((x - r, y - r * SQUASH, x + r, y + r * SQUASH), outline="#ff3030", width=3)
        pen.line((x - r * 0.7, y - r * 0.7 * SQUASH, x + r * 0.7, y + r * 0.7 * SQUASH), fill="#ff3030", width=3)
    for i in must:
        x, y = targets[i][1:3]
        pen.ellipse((x - 20, y - 20, x + 20, y + 20), outline="#ff40ff", width=4)
    for i in forbid:
        x, y = targets[i][1:3]
        pen.line((x - 15, y - 15, x + 15, y + 15), fill="#ff3030", width=5)
        pen.line((x - 15, y + 15, x + 15, y - 15), fill="#ff3030", width=5)
    previous = start
    for x, y in placed:
        pen.line((previous[0], previous[1], x, y), fill="#b0b0b0", width=2)
        pen.ellipse((x - radius, y - radius * SQUASH, x + radius, y + radius * SQUASH), outline="#b0b0b0", width=2)
        previous = (x, y)
    for x, y, _ in chain:
        pen.line((previous[0], previous[1], x, y), fill="#00ff60", width=4)
        pen.ellipse((x - radius, y - radius * SQUASH, x + radius, y + radius * SQUASH), outline="#00ff60", width=2)
        previous = (x, y)
    for n, (x, y, *_) in enumerate(list(placed) + list(chain), 1):
        if unseen and n <= len(placed):
            continue  # which one it is is not known
        n += unseen
        pen.text((x, y), str(n), fill="white", font=font, anchor="mm", stroke_width=3, stroke_fill="black")
    if start:
        pen.text((start[0], start[1] - 24), "START", fill="white", font=font, anchor="mm", stroke_width=3, stroke_fill="black")
    return image


def fit_height(image):
    image = image.convert("RGB")
    if image.height == HEIGHT:
        return image
    return image.resize((round(image.width * HEIGHT / image.height), HEIGHT), Image.LANCZOS)


def read(image):
    """The icons on a screenshot, without those of the game's own panels."""
    # the bottom of the screen has a button with the same explosive icon, the top left the party portraits
    found = find_icons(image.crop((0, 0, image.width, int(HEIGHT * 0.83))), templates())
    return [f for f in found if not in_portraits(f[1], f[2])]


def in_portraits(x, y):
    return x <= 330 and y <= 460


PARTS = ((0.35, 1, 0, 1), (0, 0.65, 0, 1), (0, 1, 0, 0.65), (0, 1, 0.35, 1))  # left, right, top, bottom of what stays visible
COVERED, AHEAD = 0.74, 0.02  # lowest fit of a partly covered detonator, and how far it has to be ahead of the next place


def detonator(image, found, looks=None):
    """((x, y) or None, sure). A detonator half under a label such as "Checkpoint" is looked for by its visible parts; that is a guess."""
    seen = next((f[1:3] for f in found if f[0] == "detonator"), None)
    if seen:
        return seen, True
    search = Search(image.crop((0, 0, image.width, int(HEIGHT * 0.83))))

    def candidates(look):
        parts, size = [], look.width
        for left, right, top, bottom in PARTS:
            pixels = np.array(look.convert("RGBA"))
            seen = np.zeros(pixels.shape[:2], bool)
            seen[int(top * size):round(bottom * size), int(left * size):round(right * size)] = True
            pixels[~seen, 3] = 0
            parts.append(Image.fromarray(pixels))
        places = np.unique(np.concatenate([np.stack(search.promising(part, COVERED - search.LOWER), 1) for part in parts]), axis=0)
        # two parts have to agree: a single one resembles many patches of ground
        fit = np.sort(np.stack([search.fit(part, places[:, 0], places[:, 1]) for part in parts]), axis=0)[-2:].mean(0)
        return [(float(v), int(x), int(y)) for v, (x, y) in zip(fit, places)]

    with ThreadPoolExecutor(4) as pool:
        places = [p for part in pool.map(candidates, templates()["detonator"] if looks is None else looks) for p in part]
    places = sorted((p for p in places if not in_portraits(p[1], p[2])
                     and all(abs(p[1] - f[1]) > 10 or abs(p[2] - f[2]) > 10 for f in found)), reverse=True)
    if not places:
        return None, False
    fit, x, y = places[0]
    other = next((p[0] for p in places if abs(p[1] - x) > 12 or abs(p[2] - y) > 12), 0)
    return ((x, y), False) if fit >= COVERED and fit - other >= AHEAD else (None, False)


def counted(targets, ids):
    ids = list(ids)
    return ", ".join("%d %s" % (sum(targets[i][0] == k for i in ids), k) for k in KINDS if any(targets[i][0] == k for i in ids))


def parse_values(text):
    values = {kind: entry[1] for kind, entry in KINDS.items()}
    for part in filter(None, (text or "").split(",")):
        name, _, number = part.partition("=")
        if name.strip() not in values or name.strip() in MARKERS:
            raise ValueError("unknown kind %r; use: %s" % (name.strip(), ", ".join(k for k in KINDS if k not in MARKERS)))
        values[name.strip()] = float(number)
    return values


def saved_scale():
    return store.load(os.path.join(FOLDER, "scale")).get("scale")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("screenshot", nargs="?")
    parser.add_argument("--window", action="store_true", help="open the map in a window and mark what matters by hand")
    parser.add_argument("--explosives", type=int, default=15)
    parser.add_argument("--max-remnants", type=int, help="most remnants to set off: each makes the monsters harder")
    parser.add_argument("--start", help="X,Y of the detonator, if it is not found")
    parser.add_argument("--avoid", action="append", default=[], help="X,Y,R: a place where no explosive can be put")
    parser.add_argument("--ignore-walls", action="store_true", help="also place explosives where the map seems to have a wall")
    parser.add_argument("--values", help="relative values, e.g. currency=5,unique=0")
    parser.add_argument("--range-bonus", type=float, default=0, help="%% increased placement range")
    parser.add_argument("--radius-bonus", type=float, default=0, help="%% increased explosive radius")
    parser.add_argument("--calibrate", action="store_true", help="measure the map scale from the first explosive")
    parser.add_argument("--learn", help="\"kind=X,Y\": keep the icon at this place as what the kind looks like")
    parser.add_argument("--out")
    args = parser.parse_args()
    if not args.screenshot and not args.window:
        parser.error("give a screenshot, or --window")
    values = parse_values(args.values)
    scale = saved_scale()
    reach = RANGE * (1 + args.range_bonus / 100) * (scale or SCALE)
    radius = RADIUS * (1 + args.radius_bonus / 100) * (scale or SCALE)
    if args.window:
        from poe2.app import window
        return window.run("expedition", args.screenshot, plan={"count": args.explosives, "most": args.max_remnants, "reach": reach, "radius": radius,
                                                               "values": values, "measured": bool(scale)})
    image = fit_height(Image.open(args.screenshot))
    if args.learn:
        kind, _, place = args.learn.partition("=")
        if kind not in KINDS or not place:
            sys.exit("Use --learn \"kind=X,Y\" with one of: " + ", ".join(KINDS))
        os.makedirs(FOLDER, exist_ok=True)
        learn(image, kind, *(int(v) for v in place.split(","))).save(learned_path(kind))
        print("Learned " + kind)
        return
    found = read(image)
    start = tuple(float(v) for v in args.start.split(",")) if args.start else None
    if start is None:
        start, sure = detonator(image, found)
        if start and not sure:
            print("The detonator is partly covered; guessed at %d,%d. If that is wrong, give --start X,Y." % start)
    if start is None:
        sys.exit("The detonator was not found on the overlay: give its place with --start X,Y (at %d px screen height)." % HEIGHT)
    if args.calibrate:
        placed = [f[1:3] for f in found if f[0] == "explosive"]
        if len(placed) != 1:
            sys.exit("Calibration needs exactly one placed explosive on the overlay, found %d." % len(placed))
        scale = float(apart([start], placed)[0, 0]) / (RANGE * (1 + args.range_bonus / 100))
        store.save(os.path.join(FOLDER, "scale"), {"scale": scale})
        print("Saved: %.2f overlay pixels per unit (the estimate was %.2f). Keep the same map zoom." % (scale, SCALE))
        return
    targets = [f[:3] for f in found if f[0] not in MARKERS]
    placed = [f[1:3] for f in found if f[0] == "explosive"]
    if placed:
        print("%d explosives lie already; this plans from the detonator. The window goes on from them: --window" % len(placed))
    avoid = [tuple(float(v) for v in a.split(",")) for a in args.avoid]
    from poe2.items import expedition_walls as walls
    ground = None if args.ignore_walls else walls.ground(walls.outlines(image), targets + [("detonator",) + tuple(start)])
    with ProcessPoolExecutor(4) as pool:
        chain, score = plan(targets, start, args.explosives, reach * MARGIN, radius * MARGIN, values, args.max_remnants, avoid, pool=pool, ground=ground)
    counts = lambda ids: counted(targets, ids)
    print("Found: " + (counts(range(len(targets))) or "nothing"))
    if not os.path.exists(learned_path("golden chest")):
        print("The golden chest is not known yet: show one with --learn \"golden chest=X,Y\"")
    print("Detonator at %d,%d; reach %.0f px, blast %.0f px%s" % (start[0], start[1], reach, radius, "" if scale else
          " - ESTIMATED: check the first explosive in game, then use --calibrate"))
    for n, (x, y, new) in enumerate(chain, 1):
        print("%2d. %4d,%-4d %s" % (n, x, y, counts(new) or "(on the way)"))
    print("Uncovers: %s (score %.1f, relative)" % (counts([i for c in chain for i in c[2]]) or "nothing", score))
    print("%s Not checked: which runes the remnants carry." % (
          "Walls were ignored." if ground is None else "Walls were read from the outlines on the map, which can be wrong: see --avoid and --ignore-walls."))
    out = args.out or os.path.join(FOLDER, "plan.png")
    os.makedirs(os.path.dirname(os.path.abspath(out)), exist_ok=True)
    draw(image, targets, start, chain, radius).save(out)
    print("Drawn on " + os.path.abspath(out))


if __name__ == "__main__":
    main()
