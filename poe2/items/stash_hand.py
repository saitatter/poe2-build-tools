"""Collecting a tab by hand: the user copies, this only reads. Nothing is sent to the game.

- PrintScreen with the stash open (optional): the picture of the tab, so that prices can be shown on the items.
- Ctrl+C on each item: the item. Where the mouse is at that moment says which box of the picture it is.
One key press of the user, one read of the clipboard, as GGG asks of programs that read it.
"""
import ctypes, math, os, re, time
from ctypes import wintypes

from PIL import Image, ImageGrab

from poe2.items import stash_grid
from poe2.items.items import is_item

SIZE = 12  # cells across, when there is no picture to tell


def cursor():
    """Where the mouse is, in screen pixels. Only asked, never moved."""
    point = wintypes.POINT()
    ctypes.windll.user32.GetCursorPos(ctypes.byref(point))
    return point.x, point.y


def clipboard_change():
    return ctypes.windll.user32.GetClipboardSequenceNumber()


def clipboard():
    """The copied text, the copied picture, or None."""
    from poe2.items.collect_items import clipboard_text
    text = clipboard_text()
    if text:
        return text
    try:
        found = ImageGrab.grabclipboard()
    except OSError:
        return None
    return found.convert("RGB") if isinstance(found, Image.Image) else None


# -- items that left the tab: their block stays in the list, marked "gone", so that they can be brought back
MARKER = re.compile(r"^===== (\S+) (\d+),(\d+)( \d+x\d+)? =====$")


def _blocks(path):
    """[[marker line, the lines after it]] of a scan file."""
    blocks = []
    with open(path, encoding="utf-8-sig") as f:
        for line in f.read().replace("\r\n", "\n").split("\n"):
            if MARKER.match(line):
                blocks.append([line, []])
            elif blocks:
                blocks[-1][1].append(line)
    return blocks


def _save(path, blocks):
    with open(path + ".new", "w", encoding="utf-8", newline="\n") as f:
        f.write("".join("%s\n%s\n" % (marker, "\n".join(lines).strip("\n")) for marker, lines in blocks))
    os.replace(path + ".new", path)


def _retag(marker, tag):
    return "===== %s %s" % (tag, marker.split(" ", 2)[2])


def take_out(path, cell, how):
    """The item at cell (row, column, ...) left the tab. how: salvaged, disenchanted, sold or removed."""
    blocks = _blocks(path)
    for block in blocks:
        found = MARKER.match(block[0])
        if not found.group(1).startswith("gone") and (int(found.group(2)), int(found.group(3))) == tuple(cell[:2]):
            block[0] = _retag(block[0], "gone-%s@%d" % (how, time.time() * 1000))
            _save(path, blocks)
            return True
    return False


def gone(path):
    """[(when, how, (row, column, height, width))] of the items that left, the last one at the end."""
    found = []
    for marker, _ in _blocks(path) if os.path.exists(path) else []:
        match = MARKER.match(marker)
        tag = re.match(r"gone-(\w+)@(\d+)$", match.group(1))
        if tag:
            height, width = (int(v) for v in (match.group(4) or " 1x1").split("x"))
            found.append((int(tag.group(2)), tag.group(1), (int(match.group(2)), int(match.group(3)), height, width)))
    return sorted(found)


def bring_back(path):
    """Puts the item that left last back. False when none left."""
    left = gone(path)
    if not left:
        return False
    blocks = _blocks(path)
    for block in blocks:
        if re.match(r"===== gone-\w+@%d " % left[-1][0], block[0]):
            block[0] = _retag(block[0], "hand")
    _save(path, blocks)
    return True


class Collector:
    def __init__(self, path, screen):
        """path: the scan file to write; screen: (width, height) of the screen, which a picture has to cover."""
        self.path, self.screen = path, screen
        self.picture_path = stash_grid.picture_beside(path)
        self.items, self.grid, self.boxes = [], None, []  # items: (row, column, height, width, text)
        self.points = {}  # text -> the cell the mouse was on when it was copied
        os.makedirs(os.path.dirname(os.path.abspath(path)), exist_ok=True)
        for old in (path, self.picture_path):  # kept once; given back when nothing is collected
            if os.path.exists(old):
                os.replace(old, old + ".old")
        self.write()

    def take(self, content, at):
        """What the clipboard holds now, with the mouse at "at". Returns what to tell the user, or None."""
        if isinstance(content, Image.Image):
            return self.picture(content)
        text = (content or "").replace("\r\n", "\n").strip()
        return self.item(text, at) if is_item(text) else None

    def picture(self, image):
        if image.size != self.screen:
            return "that picture is not the whole screen: press PrintScreen, without cutting a part out"
        if not stash_grid.stash_is_open(image):
            return "the stash does not look open in that picture"
        if self.items:
            return "take the picture first: collect again to add one"
        self.grid = stash_grid.tab_grid(image)
        self.boxes = stash_grid.boxes(image, self.grid, stash_grid.occupied_cells(image, self.grid))
        stash_grid.save_picture(image, self.grid, self.picture_path)
        self.write()
        return "picture taken: now hover each item and press Ctrl+C"

    def item(self, text, at):
        cell = self.cell(at)
        if cell is None:  # no picture, or the mouse was elsewhere: the next free place
            if any(text == old[4] for old in self.items):
                return None
            self.items.append(self.free(text) + (text,))
        else:
            box = stash_grid.box_at(self.boxes, cell[0], cell[1], text)
            covered = [i for i in self.items if i[0] <= cell[0] < i[0] + i[2] and i[1] <= cell[1] < i[1] + i[3]]
            self.items = [i for i in self.items if i not in covered]
            for other in covered:
                if other[4] != text:  # the box was wrong: a copied item is never dropped for another one
                    kept = self.points[other[4]]
                    self.items.append(kept + (1, 1, other[4]))
                    box = cell + (1, 1)
            self.points[text] = cell
            self.items.append(box + (text,))
        self.write()
        return "%d items collected" % len(self.items)

    def cell(self, at):
        if not self.grid:
            return None
        x, y, size, columns, rows = self.grid
        column, row = math.floor((at[0] - x) / size), math.floor((at[1] - y) / size)
        return (row, column) if 0 <= row < rows and 0 <= column < columns else None

    def free(self, text):
        height, width = stash_grid.size_of(text) or (1, 1)
        taken = {(r + i, c + j) for r, c, h, w, _ in self.items for i in range(h) for j in range(w)}
        row = 0
        while True:
            for column in range(SIZE - width + 1):
                if not any((row + i, column + j) in taken for i in range(height) for j in range(width)):
                    return row, column, height, width
            row += 1

    def write(self):
        with open(self.path, "w", encoding="utf-8", newline="\n") as f:
            f.writelines("===== hand %d,%d %dx%d =====\n%s\n" % item for item in self.items)

    def finish(self):
        """True when something was collected; otherwise the list from before comes back."""
        if self.items:
            return True
        for path in (self.path, self.picture_path):
            if os.path.exists(path + ".old"):
                os.replace(path + ".old", path)
            elif os.path.exists(path):
                os.remove(path)
        return False
