"""Read the items of an open stash tab: find the items in a screenshot, hover each one once and press Ctrl+C.

WARNING: scripted input into the game (mouse moves and Ctrl+C, no clicks on items). GGG restricts automation; use it
only if you accept that, and do not touch the mouse while it runs. The stash must already be open. Coordinates in the
arguments are for a 2560x1440 game window; other heights are scaled. Normal (12x12) and quad (24x24) tabs are told apart.

  python -m poe2.items.stash_scan [--label tab1] [--out data/stash_raw.txt] [--triage]
  python -m poe2.items.stash_scan --plan        # the open tab alone: scan, price, and is crafting first worth it
  python -m poe2.items.stash_scan --tab-click 975,171 --shot tab2.png   # open a tab from the tab list and look at it
  python -m poe2.items.stash_scan --points "bow:1840,300;helm:2115,215"  # copy whatever is under these points
  python -m poe2.items.stash_scan --image stash.png --replay scan.txt    # offline test, no input at all
"""
import argparse, ctypes, os, re, sys, time

import numpy
from PIL import Image, ImageGrab, PngImagePlugin

from poe2.items.collect_items import clipboard_text
from poe2.items.items import is_item

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
GRID = "23,170,70.17,12,12"        # x, y, cell size, columns, rows of a normal tab
TAB_LIST = (900, 120, 1035, 660)    # the only area --tab-click may click
CLOSE_BUTTON = (826, 78, 850, 102)  # red button of the stash panel
AWAY = (1300, 900)

HEIGHT = 1440                       # window height that all of these are for; the game scales the panel with it
CLEAR = 60                          # cells smaller than this many pixels are enlarged before looking for items

TINTS = ((42, 1, 1), (0, 0, 28))    # background of an item you cannot use, and of one you can
SIZES = dict({"Belts": (1, 2), "Body Armours": (3, 2)}, **dict(
    [(kind, (1, 1)) for kind in ("Rings", "Amulets", "Jewels", "Charms")] + [(kind, (2, 2)) for kind in ("Gloves", "Boots", "Helmets")]))  # height, width
SHAPES = [(height, width) for height in (1, 2, 3, 4) for width in (1, 2)]


class Game:
    """The running game window. Every action first checks that the game still has the focus."""

    def __init__(self):
        self.user32 = ctypes.windll.user32
        self.user32.SetProcessDPIAware()
        self.window = self.user32.FindWindowW(None, "Path of Exile 2")
        if not self.window:
            sys.exit("Path of Exile 2 is not running")
        self._key(0x12), self._key(0x12, up=True)  # a tapped Alt lets Windows change the foreground window
        self.user32.SetForegroundWindow(self.window)
        time.sleep(0.7)
        self.check()
        self.move(AWAY, 0.35)

    def check(self):
        if self.user32.GetForegroundWindow() != self.window:
            sys.exit("the game is not in the foreground; stopped")

    def _key(self, code, up=False):
        self.user32.keybd_event(code, self.user32.MapVirtualKeyW(code, 0), 2 if up else 0, 0)

    def move(self, point, wait):
        self.check()
        self.user32.SetCursorPos(int(point[0]), int(point[1]))
        time.sleep(wait)

    def screenshot(self):
        return ImageGrab.grab().convert("RGB")

    def click_tab(self, point):
        left, top, right, bottom = TAB_LIST
        if not (left <= point[0] <= right and top <= point[1] <= bottom):
            sys.exit("not a tab list position; nothing clicked")
        self.move(point, 0.2)
        self.user32.mouse_event(2, 0, 0, 0, 0)
        time.sleep(0.06)
        self.user32.mouse_event(4, 0, 0, 0, 0)
        time.sleep(0.9)
        self.move(AWAY, 0.35)

    def copy_at(self, point, wait):
        """The text Ctrl+C gives for whatever is under the point, or ''."""
        self.move(point, wait)
        before = self.user32.GetClipboardSequenceNumber()
        self._key(0x11)
        time.sleep(0.015)
        self._key(0x43)
        time.sleep(0.03)
        self._key(0x43, up=True)
        self._key(0x11, up=True)
        for _ in range(20):
            if self.user32.GetClipboardSequenceNumber() != before:
                time.sleep(0.02)
                text = clipboard_text()
                if text:
                    return text.replace("\r\n", "\n").strip()
            time.sleep(0.015)
        return ""


def scale_of(image):
    return image.height / HEIGHT


def stash_is_open(image):
    scale = scale_of(image)
    pixels = image.crop(tuple(round(v * scale) for v in CLOSE_BUTTON)).getdata()
    return sum(1 for r, g, b in pixels if r > 70 and r > 2 * g and r > 2 * b) >= 60 * scale * scale


def parse_grid(text):
    x, y, cell, columns, rows = (float(v) for v in text.split(","))
    return x, y, cell, int(columns), int(rows)


def is_quad(image, grid):
    """Whether there are grid lines in the middle of the cells of a normal tab."""
    x, y, cell, columns, rows = grid
    green = numpy.asarray(image.convert("RGB")).astype(int)[round(y):round(y + cell * rows), :, 1]

    def line(at):
        """How much brighter a vertical line is than what is next to it, in most of the rows."""
        at, away = round(x + cell * at), max(4, round(cell * 0.09))
        return numpy.median(green[:, at - 2:at + 3].max(axis=1) - (green[:, at - away] + green[:, at + away]) / 2)
    full = numpy.median([line(n) for n in range(1, columns)])
    return bool(numpy.median([line(n + 0.5) for n in range(columns)]) > full / 2)


def tab_grid(image, grid=None):
    """The grid of the open tab in this picture. grid: one given by hand, for a 2560x1440 window"""
    x, y, cell, columns, rows = parse_grid(grid or GRID)
    scale = scale_of(image)
    found = x * scale, y * scale, cell * scale, columns, rows
    return found if grid or not is_quad(image, found) else found[:2] + (cell * scale / 2, 2 * columns, 2 * rows)


def occupied_cells(image, grid):
    """(row, column) of cells with a blue or red background or bright art; empty ones are near black."""
    x, y, cell, columns, rows = grid
    spots = (0.08, 0.2, 0.5, 0.8, 0.92)
    found = set()
    for row in range(rows):
        for column in range(columns):
            score = 0
            for fx in spots:
                for fy in spots:
                    r, g, b = image.getpixel((int(x + cell * (column + fx)), int(y + cell * (row + fy))))
                    score += (b > r + 8 and b > g + 6) or (r > g + 8 and r > b + 6) or max(r, g, b) > 60
            if score >= 5:
                found.add((row, column))
    return found


def pieces(image, grid, occupied):
    """[(cells, (left, top, right, bottom) of the art in cells)] of art that hangs together, and the background per cell.

    Neighbours of one colour have no visible border, but the grid line between two cells is covered only where the art of one
    item crosses it. Thin art (a sceptre, a bow string) can still come in more than one piece.
    """
    x, y, cell, _, _ = grid
    pixels = numpy.asarray(image.convert("RGB")).astype(int)
    away = numpy.stack([abs(pixels - numpy.array(tint)).max(axis=2) for tint in TINTS])
    tints = {}
    art, plain = away.min(axis=0) > 20, away.min(axis=0) <= 5
    edge, reach = max(2, round(cell * 0.07)), max(4, round(cell * 0.13))
    spans, joints = {}, {}
    for row, column in occupied:
        left, top = round(x + cell * column), round(y + cell * row)
        inside = slice(top + edge, top + int(cell) - edge), slice(left + edge, left + int(cell) - edge)
        tints[row, column] = int((away[(slice(None),) + inside] <= 5).sum(axis=(1, 2)).argmax())
        down, across = numpy.nonzero(art[inside])
        if len(down) >= 0.005 * cell * cell:
            spans[row, column] = [(low + edge) / cell + at for low, at in
                                  ((across.min(), column), (down.min(), row), (across.max(), column), (down.max(), row))]

    for row, column in spans:
        along_x = slice(round(x + cell * column) + edge, round(x + cell * (column + 1)) - edge)
        along_y = slice(round(y + cell * row) + edge, round(y + cell * (row + 1)) - edge)
        right, below = round(x + cell * (column + 1)), round(y + cell * (row + 1))
        for other, strip in (((row, column + 1), plain[along_y, right - reach:right + reach + 1]),
                             ((row + 1, column), plain[below - reach:below + reach + 1, along_x].T)):
            crossed = int((~strip.any(axis=1)).sum()) if other in spans else 0
            if crossed:
                joints[(row, column), other] = crossed

    def groups(cells, least):
        """Cells joined where the art covers at least this many pixels of the line. Art of two items that nearly touch can look
        joined: what is bigger than any item, or not of one colour, is taken apart at its weakest joints."""
        left, found = set(cells), []
        while left:
            group, edge = set(), [left.pop()]
            while edge:
                cell_ = edge.pop()
                group.add(cell_)
                near = {b if a == cell_ else a for (a, b), crossed in joints.items() if crossed >= least and cell_ in (a, b)} & left
                left -= near
                edge += near
            size = [max(c[n] for c in group) - min(c[n] for c in group) + 1 for n in (0, 1)]
            fine = size[0] <= 4 and size[1] <= 2 and len({tints[c] for c in group}) == 1
            found += [group] if fine or len(group) == 1 else groups(group, least + 1)
        return found
    return [(frozenset(cells), tuple(pick(spans[c][n] for c in cells) for n, pick in enumerate((min, min, max, max))))
            for cells in groups(spans, 1)], tints


def boxes(image, grid, occupied):
    """[(row, column, height, width, sure)]: one box per item, found in the picture alone.

    The boxes cover every occupied cell once. The art of an item is centred in its box, which decides between the ways to do it.
    sure is False for a cell that fits no box: it is looked at on its own.
    """
    if grid[2] < CLEAR:
        x, y, cell, columns, rows = grid
        times = 70 / cell
        area = round(x) - 8, round(y) - 8, round(x + cell * columns) + 8, round(y + cell * rows) + 8
        image = image.crop(area).resize((round((area[2] - area[0]) * times), round((area[3] - area[1]) * times)), Image.LANCZOS)
        grid = (x - area[0]) * times, (y - area[1]) * times, cell * times, columns, rows
    groups, tints = pieces(image, grid, occupied)
    of = {cell: n for n, (cells, _) in enumerate(groups) for cell in cells}

    def cost(cells, row, column, height, width):
        inside = {of[c] for c in cells if c in of}
        if not inside or len({tints[c] for c in cells}) > 1 or any(not groups[n][0] <= cells for n in inside):
            return None
        left, top, right, bottom = (pick(groups[n][1][at] for n in inside) for at, pick in enumerate((min, min, max, max)))
        off = abs((left + right) / 2 - column - width / 2) + abs((top + bottom) / 2 - row - height / 2)
        return off + 0.3 * (len(inside) - 1) + 0.02 * len(cells)

    known = {}

    def cover(left):
        """(cost, boxes) of the best way to cover these cells; the first one is always the top left corner of a box."""
        if not left:
            return 0.0, ()
        if left not in known:
            row, column = min(left)
            total, rest = cover(left - {(row, column)})
            best = total + 3, ((row, column, 1, 1, False),) + rest
            for height, width in SHAPES:
                cells = frozenset((row + r, column + c) for r in range(height) for c in range(width))
                price = cost(cells, row, column, height, width) if cells <= left else None
                if price is not None:
                    total, rest = cover(left - cells)
                    best = min(best, (total + price, ((row, column, height, width, True),) + rest))
            known[left] = best
        return known[left]

    found, todo = [], set(occupied)
    while todo:  # one connected patch at a time keeps the search small
        patch, edge = set(), [todo.pop()]
        while edge:
            row, column = edge.pop()
            patch.add((row, column))
            for near in ((row + 1, column), (row - 1, column), (row, column + 1), (row, column - 1)):
                if near in todo and tints[near] == tints[row, column]:
                    todo.remove(near)
                    edge.append(near)
        found += cover(frozenset(patch))[1]
    return sorted(found)


def size_of(text):
    """(height, width) of an item whose class always has the same size, or None."""
    kind = re.search(r"^Item Class: (.+)$", text, re.M)
    return (1, 1) if "Stack Size:" in text else SIZES.get(kind.group(1).strip()) if kind else None


def scan(found, read):
    """Hover the middle of each box once. read(row, column) takes fractions of a cell and returns the item text or ''.

    When the text belongs to an item of another size than the box, or there is none, the cells of the box are read one by one.
    Returns (items as (row, column, height, width, text), number of hovers, cells that gave no text).
    """
    items, unread, hovers = [], [], 0
    for row, column, height, width, sure in found:
        text, hovers = read(row + height / 2, column + width / 2), hovers + 1
        if is_item(text) and sure and size_of(text) in (None, (height, width)):
            items.append((row, column, height, width, text))
            continue
        cells = [(row + r, column + c) for r in range(height) for c in range(width)]
        for r, c in cells:
            if len(cells) > 1:
                text, hovers = read(r + 0.5, c + 0.5), hovers + 1
            size = size_of(text)
            if not is_item(text):
                unread.append((r, c))
            # a cell of a bigger item: the item next to it may have been read already
            elif size == (1, 1) or not any(text == other and r - y in range(-1, h + 1) and c - x in range(-1, w + 1) for y, x, h, w, other in items):
                items.append((r, c, 1, 1, text))
    return items, hovers, unread


def read_recording(path):
    """(row, column) -> text from an earlier scan file."""
    with open(path, encoding="utf-8-sig") as f:
        parts = re.split(r"^===== \S+ (\d+),(\d+)(?: \d+x\d+)? =====$", f.read().replace("\ufeff", "").replace("\r\n", "\n"),
                         flags=re.M)
    return {(int(r), int(c)): block.strip() for r, c, block in zip(parts[1::3], parts[2::3], parts[3::3])}


def picture_beside(path):
    """Where the picture of the tab is kept that a scan file was read from."""
    return os.path.splitext(path)[0] + ".png"


def save_picture(image, grid, path):
    """The tab alone, for stash_map; the place of the grid is written into the file."""
    x, y, cell, columns, rows = grid
    edge = cell * (0.25 if columns == 12 else 0.5)
    left, top = max(0, round(x - edge)), max(0, round(y - edge))
    info = PngImagePlugin.PngInfo()
    info.add_text("grid", "%.2f,%.2f,%.4f,%d,%d" % (x - left, y - top, cell, columns, rows))
    image.crop((left, top, round(x + cell * columns + edge), round(y + cell * rows + edge))).save(path, pnginfo=info)


def point(text):
    x, y = text.split(",")
    return int(x), int(y)


def main():
    options = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    options.add_argument("--grid", help="x,y,cell,columns,rows; default: found in the picture")
    options.add_argument("--label", default="tab")
    options.add_argument("--out", help="append the items here (default data/stash_raw.txt)")
    options.add_argument("--triage", action="store_true", help="sort and price the items afterwards")
    options.add_argument("--fresh", action="store_true", help="write only this tab, into data/stash_open.txt or --out")
    options.add_argument("--plan", nargs="?", type=float, const=100.0, metavar="MAX_COST",
                         help="like --fresh, then price the items and try whether crafting first pays")
    options.add_argument("--tab-click", type=point, help="x,y of a tab name in the tab list")
    options.add_argument("--shot", help="only save a screenshot here (after --tab-click)")
    options.add_argument("--points", help="name:x,y;name:x,y - copy what is under each")
    options.add_argument("--image", help="screenshot for an offline test")
    options.add_argument("--replay", help="earlier scan file that stands in for the game")
    args = options.parse_args()
    if bool(args.image) != bool(args.replay):
        options.error("--image and --replay go together")

    game = None if args.image else Game()
    if game and args.points:
        for item in args.points.split(";"):
            name, xy = item.split(":")
            print("===== %s =====\n%s" % (name, game.copy_at(point(xy), 0.5)))
        return
    image = Image.open(args.image).convert("RGB") if args.image else game.screenshot()
    # never hover or click unless the stash panel is really open: a click would walk the character
    if not stash_is_open(image):
        sys.exit("the stash does not look open; nothing done")
    if game and args.tab_click:
        game.click_tab(args.tab_click)
        image = game.screenshot()
    if args.shot:
        image.save(args.shot)
        print("saved", args.shot)
        return

    grid = tab_grid(image, args.grid)
    x, y, cell = grid[:3]
    recording = read_recording(args.replay) if args.replay else None

    def read(row, column):
        if recording is not None:
            # the middle of a box can lie on the line between two cells, so any cell that touches it will do
            return next((recording[c] for c in sorted(recording, key=lambda c: abs(c[0] + 0.5 - row) + abs(c[1] + 0.5 - column))
                         if abs(c[0] + 0.5 - row) <= 0.5 and abs(c[1] + 0.5 - column) <= 0.5), "")
        centre = (x + cell * column, y + cell * row)
        return game.copy_at(centre, 0.11) or game.copy_at(centre, 0.25)

    started = time.time()
    occupied = occupied_cells(image, grid)
    items, hovers, unread = scan(boxes(image, grid, occupied), read)
    if game:
        game.move(AWAY, 0)
    print("%d x %d tab" % grid[3:])
    out = args.out or (None if args.image else os.path.join(ROOT, "data", "stash_raw.txt"))
    if (args.fresh or args.plan is not None) and not args.image:
        out = args.out or os.path.join(ROOT, "data", "stash_open.txt")
        if os.path.exists(out):
            os.replace(out, out + ".old")  # only what is open now, and the earlier list is kept once
    if out:
        os.makedirs(os.path.dirname(os.path.abspath(out)), exist_ok=True)
        with open(out, "a", encoding="utf-8", newline="\n") as f:
            f.writelines("===== %s %d,%d %dx%d =====\n%s\n" % ((args.label,) + item) for item in items)
        if args.fresh or args.plan is not None:
            save_picture(image, grid, picture_beside(out))
    print("%s: %d items, %d occupied cells, %d hovers, %.1f s"
          % (args.label, len(items), len(occupied), hovers, time.time() - started))
    if unread:
        print("cells that gave no text:", " ".join("%d,%d" % u for u in unread))
    if (args.triage or args.plan is not None) and out:
        sys.argv = ["triage.py", out] + (["--plan", str(args.plan)] if args.plan is not None else [])
        from poe2.items import triage
        triage.main()


if __name__ == "__main__":
    main()
