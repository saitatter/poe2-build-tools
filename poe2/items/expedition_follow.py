"""Where the map of an Expedition is now: it moves with the character, so a plan made on one picture of it has to follow.

All icons of the map move together. A few of them are kept as they looked on the picture of the plan, and the shift at which most of them
are found again is the answer. The map has to be open at the same zoom. It only reads pictures.
Three looks, from cheap to dear: near() with the small part() of the screen that holds a few neighbours, near() with the whole screen, and
anywhere(). They run beside the game, so what each costs matters: tests/README.md says how to measure it.
"""
import numpy as np
from PIL import Image
from scipy import fft

from poe2.items import expedition as e

FEW, MOST, LEAST = 6, 12, 4  # icons that are compared on a part and on the whole screen, and how many of them have to be found
NEAR = 20            # how far the map may move between two looks, in pixels of a 1440 high screen
SURE = 0.68          # the average fit of the better half that is believed; the others may be covered
ALONE = 0.6          # what one icon must have to count as found
SHOWN = 0.83         # the share of the height above the game's own buttons
HALF = e.LEARNED // 2


class Coarse:
    """A whole screen at half the size and without colours, to look for many small pictures in it. Their transforms are kept."""

    def __init__(self, frame):
        grey = np.asarray(frame.crop((0, 0, frame.width, int(frame.height * SHOWN))).convert("L").reduce(2), np.float32) / 255
        grey = grey - grey.mean()
        self.size = grey.shape
        self.shape = tuple(fft.next_fast_len(n + 32, real=True) for n in self.size)
        self.plain, self.squares, self.spreads = fft.rfft2(grey, self.shape), fft.rfft2(grey ** 2, self.shape), {}

    def back(self, a, side):
        """The value for a small picture is where its middle lies."""
        return np.roll(fft.irfft2(a, self.shape), (side // 2, side // 2), (0, 1))[:self.size[0], :self.size[1]]

    def fit(self, look):
        mask, picture, total, norm, side = look.ready(self.shape)
        spread = self.spreads.get(look.mask)
        if spread is None:
            spread = self.back(self.squares * mask, side) - self.back(self.plain * mask, side) ** 2 / total
            spread = self.spreads[look.mask] = np.sqrt(np.maximum(spread, total * 1e-3))
        return self.back(self.plain * picture, side) / (spread * norm)


class Look:
    """A small picture prepared for Coarse."""

    def __init__(self, picture):
        pixels = np.asarray(picture.resize((round(picture.width / 2),) * 2, Image.BOX), np.float32) / 255
        self.weight = np.where(pixels[..., 3] > 0.5, pixels[..., 3], 0).astype(np.float32)
        grey = pixels[..., :3] @ np.array([0.299, 0.587, 0.114], np.float32)
        self.grey = (grey - (grey * self.weight).sum() / self.weight.sum()) * self.weight
        self.norm = float(np.sqrt((self.grey ** 2 / np.maximum(self.weight, 1e-6)).sum()))
        self.mask, self.made = self.weight.tobytes(), None

    def ready(self, shape):
        if not self.made or self.made[0] != shape:
            self.made = shape, (np.conj(fft.rfft2(self.weight, shape)), np.conj(fft.rfft2(self.grey, shape)), float(self.weight.sum()), self.norm, len(self.grey))
        return self.made[1]


class Follow:
    def __init__(self, image, places):
        """image: the picture of the plan, 1440 high; places: [(x, y)] of its icons, the best ones first."""
        self.places = [(int(x), int(y)) for x, y in places if HALF <= x < image.width - HALF and HALF <= y < image.height - HALF]
        self.looks = [e.learn(image, None, x, y) for x, y in self.places]
        self.small = [Look(look) for look in self.looks[:MOST + 2]]
        self.good = []  # the icons that were found when the whole screen was looked at: not covered now

    def on_screen(self, shift, size):
        """The icons to look for, those in the middle of the screen first: panels cover its border."""
        width, height = size
        seen = [(abs(x + shift[0] - width / 2) / width + abs(y + shift[1] - height / 2) / height, n) for n, (x, y) in enumerate(self.places)
                if 20 < x + shift[0] < width - 20 and 20 < y + shift[1] < height * SHOWN and not e.in_portraits(x + shift[0], y + shift[1])]
        return [n for _, n in sorted(seen)]

    def part(self, shift, size, reach=NEAR):
        """(icons, (left, top, width, height)): the smallest part of the screen with a few icons that were seen, or None."""
        seen, good = set(self.on_screen(shift, size)), None
        good = [n for n in self.good if n in seen]
        if len(good) < LEAST:
            return None
        best = None
        for n in good:
            near = sorted(good, key=lambda m: max(abs(self.places[m][0] - self.places[n][0]), abs(self.places[m][1] - self.places[n][1])))[:FEW]
            xs, ys = zip(*(self.places[m] for m in near))
            area = (max(xs) - min(xs) + 2 * reach) * (max(ys) - min(ys) + 2 * reach)
            if best is None or area < best[0]:
                best = area, near, (min(xs), min(ys), max(xs), max(ys))
        edge, (left, top, right, bottom) = reach + HALF, best[2]
        left, top = max(left + shift[0] - edge, 0), max(top + shift[1] - edge, 0)
        return best[1], (left, top, min(right + shift[0] + edge + 1, size[0]) - left, min(bottom + shift[1] + edge + 1, size[1]) - top)

    def near(self, frame, shift, reach=NEAR, chosen=None, corner=(0, 0)):
        """(shift, fit, how many icons were found) close to where the map was, or None.
        frame: a picture, 1440 high; or with chosen and corner what part() asked for."""
        whole = chosen is None
        chosen = self.on_screen(shift, frame.size)[:MOST] if whole else chosen
        if len(chosen) < LEAST:
            return None
        side, edge, maps = 2 * reach + 1, reach + HALF, []
        for n in chosen:
            x, y = self.places[n][0] + shift[0] - corner[0], self.places[n][1] + shift[1] - corner[1]
            piece = frame.crop((x - edge, y - edge, x + edge + 1, y + edge + 1))
            maps.append(e.Picture(piece).correlation(self.looks[n])[HALF:HALF + side, HALF:HALF + side])
        fit = np.clip(maps, 0, 1)
        best = max(LEAST, len(fit) // 2)
        total = -np.partition(-fit, best - 1, axis=0)[:best].mean(0)
        y, x = np.unravel_index(total.argmax(), total.shape)
        there = fit[:, max(y - 1, 0):y + 2, max(x - 1, 0):x + 2].max((1, 2)) >= ALONE
        if total[y, x] < SURE or there.sum() < LEAST:
            return None
        if whole:
            self.good = [n for n, seen in zip(chosen, there) if seen]
        return (shift[0] + int(x) - reach, shift[1] + int(y) - reach), float(total[y, x]), int(there.sum())

    def anywhere(self, frame):
        """The same for a map that may have moved far."""
        screen = Coarse(frame)
        high, wide = screen.size
        votes = np.zeros((2 * high + 1, 2 * wide + 1), np.float32)  # for each shift, from -high, -wide
        for (x, y), look in zip(self.places, self.small):
            top, left = high - y // 2, wide - x // 2
            if top >= 0 and left >= 0:
                votes[top:top + high, left:left + wide] += np.clip(screen.fit(look), 0, 1) ** 2
        for _ in range(5):
            y, x = np.unravel_index(votes.argmax(), votes.shape)
            found = self.near(frame, (2 * (int(x) - wide), 2 * (int(y) - high)), 6)
            if found:
                return found
            votes[max(y - 3, 0):y + 4, max(x - 3, 0):x + 4] = 0
        return None


class Finder:
    """Whether a map of an Expedition is open: its detonator is on the screen. Cheap, so that reading all icons is only tried then."""

    def __init__(self):
        self.pictures = {"detonator": e.templates()["detonator"]}
        self.looks = [Look(picture) for picture in self.pictures["detonator"]]

    def sees(self, frame):
        screen = Coarse(frame)
        for look in self.looks:
            fit = screen.fit(look).copy()
            for _ in range(4):
                y, x = np.unravel_index(fit.argmax(), fit.shape)
                if fit[y, x] < e.THRESHOLD - e.Search.LOWER:
                    break
                fit[max(y - 4, 0):y + 5, max(x - 4, 0):x + 5] = 0
                piece = frame.crop((2 * int(x) - 40, 2 * int(y) - 40, 2 * int(x) + 40, 2 * int(y) + 40))
                if e.find_icons(piece, self.pictures):
                    return True
        return False
