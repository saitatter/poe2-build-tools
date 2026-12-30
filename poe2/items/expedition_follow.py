"""Where the map of an Expedition is now: it moves with the character, so a plan made on one picture of it has to follow.

All icons of the map move together. A few of them are kept as they looked on the picture of the plan, and the shift at which most of them
are found again is the answer. The map has to be open at the same zoom. It only reads pictures.
"""
import numpy as np
from PIL import Image

from poe2.items import expedition as e

MOST, LEAST = 12, 4  # icons that are compared, and how many of them have to be on the screen
NEAR = 28            # how far the map may move between two looks, in pixels of a 1440 high screen
SURE = 0.68          # the average fit of the better half that is believed; the others may be covered
ALONE = 0.6          # what one icon must have to count as found


class Follow:
    def __init__(self, image, places):
        """image: the picture of the plan, 1440 high; places: [(x, y)] of its icons, the best ones first."""
        self.places, self.looks = [], []
        half = e.LEARNED // 2
        for x, y in places:
            if half <= x < image.width - half and half <= y < image.height - half:
                self.places.append((int(x), int(y)))
                self.looks.append(e.learn(image, None, int(x), int(y)))
        self.small = [look.resize((round(look.width / 2),) * 2, Image.BOX) for look in self.looks]

    def on_screen(self, shift, size):
        """The icons to look for, those in the middle of the screen first: panels cover its border."""
        width, height = size
        seen = [(abs(x + shift[0] - width / 2) / width + abs(y + shift[1] - height / 2) / height, n) for n, (x, y) in enumerate(self.places)
                if 20 < x + shift[0] < width - 20 and 20 < y + shift[1] < height * 0.83 and not e.in_portraits(x + shift[0], y + shift[1])]
        return [n for _, n in sorted(seen)[:MOST]]

    def near(self, frame, shift, reach=NEAR):
        """(shift, fit, how many icons were found) close to where the map was, or None. frame: a picture, 1440 high."""
        chosen = self.on_screen(shift, frame.size)
        if len(chosen) < LEAST:
            return None
        side, border = 2 * reach + 1, e.LEARNED // 2
        maps = []
        for n in chosen:
            x, y = self.places[n][0] + shift[0], self.places[n][1] + shift[1]
            edge = reach + border
            piece = frame.crop((x - edge, y - edge, x + edge + 1, y + edge + 1))
            maps.append(e.Picture(piece).correlation(self.looks[n])[border:border + side, border:border + side])
        fit = np.clip(maps, 0, 1)
        best = max(LEAST, len(fit) // 2)
        total = -np.partition(-fit, best - 1, axis=0)[:best].mean(0)
        y, x = np.unravel_index(total.argmax(), total.shape)
        found = int((fit[:, max(y - 1, 0):y + 2, max(x - 1, 0):x + 2].max((1, 2)) >= ALONE).sum())
        if total[y, x] < SURE or found < LEAST:
            return None
        return (shift[0] + int(x) - reach, shift[1] + int(y) - reach), float(total[y, x]), found

    def anywhere(self, frame):
        """The same for a map that may have moved far; takes about a second."""
        picture = e.Picture(frame.reduce(2))
        high, wide = picture.size
        votes = np.zeros((2 * high + 1, 2 * wide + 1), np.float32)  # for each shift, from -high, -wide
        for (x, y), look in list(zip(self.places, self.small))[:24]:
            fit = np.clip(picture.correlation(look), 0, 1) ** 2
            top, left = high - y // 2, wide - x // 2
            votes[top:top + high, left:left + wide] += fit
        for _ in range(5):
            y, x = np.unravel_index(votes.argmax(), votes.shape)
            found = self.near(frame, (2 * (int(x) - wide), 2 * (int(y) - high)), 6)
            if found:
                return found
            votes[max(y - 3, 0):y + 4, max(x - 3, 0):x + 4] = 0
        return None
