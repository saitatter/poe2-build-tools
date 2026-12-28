"""Offline tests of the stash scanner on a drawn stash tab; needs numpy and Pillow. No input is sent. Usage: python test_stash_scan.py
With data/test/stash_tab1.png and .txt (a real tab and its full scan, not in the repository) that tab is checked too."""
import collections, os, subprocess, sys, tempfile

from PIL import Image, ImageDraw

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from poe2.core import config
from poe2.items import stash_scan as s
from poe2.items.items import read_items

failures = []


def check(label, condition):
    print(("PASS " if condition else "FAIL ") + label)
    if not condition:
        failures.append(label)


GRID = s.parse_grid(s.GRID)
X, Y, CELL = GRID[:3]


def tab(items):
    """A stash tab with (row, column, height, width, background 0 or 1, art) in it. art: "full" or "thin" (broken in the middle)"""
    image = Image.new("RGB", (900, 1050), (3, 3, 3))
    draw = ImageDraw.Draw(image)
    corner = lambda row, column: (round(X + CELL * column), round(Y + CELL * row))
    for row, column, height, width, tint, _ in items:
        draw.rectangle(corner(row, column) + corner(row + height, column + width), fill=s.TINTS[tint])
    for n in range(13):
        draw.line(corner(n, 0) + corner(n, 12), fill=(66, 39, 21), width=2)
        draw.line(corner(0, n) + corner(12, n), fill=(66, 39, 21), width=2)
    for row, column, height, width, _, art in items:
        (left, top), (right, bottom) = corner(row, column), corner(row + height, column + width)
        if art == "full":
            draw.ellipse((left + 8, top + 8, right - 8, bottom - 8), fill=(150, 120, 80))
        else:  # two ends of a diagonal stick, nothing in between
            draw.line((right - 12, top + 10, right - 30, top + 60), fill=(150, 120, 80), width=7)
            draw.line((left + 12, bottom - 10, left + 30, bottom - 60), fill=(150, 120, 80), width=7)
    return image


ITEMS = [(0, 0, 2, 2, 0, "full"), (0, 2, 4, 2, 0, "full"), (0, 4, 3, 2, 1, "thin"), (0, 6, 4, 2, 1, "full"), (2, 0, 1, 1, 1, "full"),
         (2, 1, 1, 1, 1, "full"), (3, 0, 2, 2, 0, "full"), (3, 4, 1, 2, 1, "full"), (10, 4, 1, 1, 1, "full"), (11, 4, 1, 1, 1, "full")]
image = tab(ITEMS)
occupied = s.occupied_cells(image, GRID)
found = s.boxes(image, GRID, occupied)
check("every item is one box, also next to items of the same colour and when its art is broken",
      found == [item[:4] + (True,) for item in sorted(ITEMS)])
check("an empty tab has no boxes", s.boxes(tab([]), GRID, s.occupied_cells(tab([]), GRID)) == [])

hovered = []
texts = {(r + h / 2, c + w / 2): "Rarity: Rare\nItem %d" % min(n, 8) for n, (r, c, h, w, _, _) in enumerate(ITEMS)}  # the last two are equal
items, hovers, unread = s.scan(found, lambda row, column: hovered.append((row, column)) or texts.get((row, column), ""))
check("each item is hovered once, in its middle", sorted(hovered) == sorted(texts) and hovers == len(ITEMS) and not unread)
check("two equal items next to each other stay two", len(items) == len(ITEMS))
with tempfile.TemporaryDirectory() as folder:
    path = os.path.join(folder, "scan.txt")
    with open(path, "w", encoding="utf-8") as f:
        f.writelines("===== tab %d,%d %dx%d =====\n%s\n" % item for item in items)
    check("the saved file keeps them apart", len(read_items(path)) == len(ITEMS))
    check("a saved scan can be replayed", len(s.read_recording(path)) == len(ITEMS))

def at_size(screen, times, quad):
    """A 2560x1440 screen at another window height, and with the tab four times at half size for a quad tab"""
    picture = screen.resize((round(2560 * times), round(1440 * times)), Image.LANCZOS)
    if quad:
        side = round(CELL * 12)
        small = screen.crop((round(X), round(Y), round(X) + side, round(Y) + side)).resize((round(side * times / 2),) * 2, Image.LANCZOS)
        for n in range(4):
            picture.paste(small, (round((X + n % 2 * CELL * 6) * times), round((Y + n // 2 * CELL * 6) * times)))
    return picture


def full_screen(picture):
    screen = Image.new("RGB", (2560, 1440), (3, 3, 3))
    screen.paste(picture, (0, 0))
    return screen


def every_size(name, screen, cells, wanted):
    """cells: {(row, column): text} of a normal tab; wanted: how often each text is there"""
    for times in (1, 0.75, 1.5):
        for quad in (False, True):
            picture = at_size(screen, times, quad)
            grid = s.tab_grid(picture)
            turn = lambda at: int((at % 12 if quad else at) - 1e-6)
            got = s.scan(s.boxes(picture, grid, s.occupied_cells(picture, grid)), lambda row, column: cells.get((turn(row), turn(column)), ""))
            check("%s, %s tab at %d pixels: every item once" % (name, "quad" if quad else "normal", picture.height), grid[3] == (24 if quad else 12)
                  and collections.Counter(i[4] for i in got[0]) == {text: n * (4 if quad else 1) for text, n in wanted.items()})


names = {(r + i, c + j): "Rarity: Rare\nItem %d" % n for n, (r, c, h, w, _, _) in enumerate(ITEMS) for i in range(h) for j in range(w)}
every_size("drawn", full_screen(image), names, collections.Counter("Rarity: Rare\nItem %d" % n for n in range(len(ITEMS))))
ring = "Item Class: Rings\nRarity: Rare\nA\nGold Ring"
got = s.scan([(0, 0, 1, 2, True)], lambda row, column: ring if column < 1 else ring.replace("A", "B"))
check("two rings taken for one item are read apart", [i[:4] for i in got[0]] == [(0, 0, 1, 1), (0, 1, 1, 1)])

stray = [(0, 0, 1, 2, True), (1, 0, 1, 1, False)]
check("a stray cell of the item above is not a second item", len(s.scan(stray, lambda row, column: "Rarity: Rare\nBelt")[0]) == 1)


with tempfile.TemporaryDirectory() as folder:
    black = os.path.join(folder, "closed.png")
    Image.new("RGB", (2560, 1440)).save(black)
    closed = subprocess.run([sys.executable, "-m", "poe2.items.stash_scan", "--image", black, "--replay", black],
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE, universal_newlines=True, cwd=config.ROOT)
    check("nothing is done when the stash is closed", closed.returncode != 0 and "does not look open" in closed.stderr)

real = os.path.join(config.ROOT, "data", "test", "stash_tab1")
if os.path.exists(real + ".png") and os.path.exists(real + ".txt"):
    every_size("real", full_screen(Image.open(real + ".png")), s.read_recording(real + ".txt"), collections.Counter(read_items(real + ".txt")))

# the window with the prices
import json, time, types

from poe2.items import stash_map as m

RING = "Item Class: Rings\nRarity: Rare\nDire Loop\nRuby Ring\n--------\nItem Level: 80\n--------\n+30(20-40) to maximum Life"
BOW = "Item Class: Bows\nRarity: Magic\nLong Bow\n--------\nItem Level: 81\n--------\nUnidentified (Tier 3)"
rates = {"divine": 300.0, "chaos": 15.0}
known = {"text": RING, "title": "Dire Loop, Ruby Ring", "class": "Rings", "rarity": "Rare", "ilvl": 80, "corrupted": False, "unidentified": False,
         "verdict": "CRAFT", "why": "~30 ex (from 5 ex; 9 listings, x)", "worth": 30.0, "price": {"low": 5.0, "typical": 30.0, "matches": 9, "how": "x"}, "listed": 90.0,
         "closest": [["life and resistances", 60.0, [["+80 to maximum Life", 0.5], ["80+ total elemental resistance", 1.0]]]],
         "craft": {"says": "+20 ex for ~10 ex", "why": None, "net": 20.0, "cost": 10.0, "better": 0.4, "worse": 0.1, "hits": [],
                   "steps": [{"name": "Exalted Orb", "cost": 1.0, "stop": None}, {"name": "Chaos Orb", "cost": 9.0, "stop": 45.0}]}}
with tempfile.TemporaryDirectory() as folder:
    scan_file, prices = os.path.join(folder, "open.txt"), os.path.join(folder, "prices.json")
    with open(scan_file, "w", encoding="utf-8") as f:
        f.write("===== tab 2,0 1x1 =====\n%s\n===== tab 2,1 1x1 =====\n%s\n===== tab 0,2 4x2 =====\n%s\n" % (RING, RING, BOW))
    with open(prices, "w", encoding="utf-8") as f:
        json.dump({"items": [known], "rates": rates, "left": 3}, f)
    items, got, notes = m.load(scan_file, prices)
    check("two equal items both get the price, an unknown one waits", [i["verdict"] for i in items] == ["CRAFT", "CRAFT", None] and notes == ["3 items not priced yet"])
    check("the tier after Unidentified is understood", items[2]["unidentified"] and m.badge(items[2], got)[0][0] == "identify")
    s.save_picture(image, GRID, s.picture_beside(scan_file))
    picture, grid = m.tab_picture(scan_file, items)
    check("the picture of the tab keeps the place of its grid", picture.width < image.width and picture.getpixel((round(grid[0] + CELL), round(grid[1] + 5)))
          == image.getpixel((round(X + CELL), round(Y + 5))))
    view, scale, at = m.paint(picture, grid, items, got, (500, 500))
    centre = lambda item: tuple((a + b) / 2 for a, b in zip(m.box_of(item, grid, scale, at)[:2], m.box_of(item, grid, scale, at)[2:]))
    check("the item under the mouse is found", all(m.item_at(items, grid, scale, at, *centre(i)) is i for i in items) and m.item_at(items, grid, scale, at, 499, 499) is None)
    check("uncertain prices carry a question mark", m.badge(items[0], got) == [("30?", "#ffffff"), ("craft +20", m.COLOURS["CRAFT"])])
    said = "\n".join(text for _, text in m.details(items[0], got))
    check("the details have the steps, when to stop and what is missing", all(part in said for part in (
        "1. Exalted Orb", "2. Chaos Orb", "less than 45 ex", "needs +80 to maximum Life (50% there)", "has 80+ total", "probably too much")))
    untried = dict(items[0], craft={"says": "not tried: x", "why": "not tried: x"})
    check("not tried is not called not worth it", "Not tried: x." in [text for _, text in m.details(untried, got)])
    try:
        import tkinter
        root = tkinter.Tk()
    except Exception as error:
        print("SKIP the window: %s" % error)
    else:
        problems = []
        root.report_callback_exception = lambda *error: problems.append(error)
        root.geometry("1100x700+0+0")
        os.utime(scan_file, (time.time() - 60,) * 2), os.utime(prices, (time.time() - 60,) * 2), os.utime(s.picture_beside(scan_file), (time.time() - 60,) * 2)
        window = m.Window(root, scan_file, None, prices)
        until = time.time() + 10
        while time.time() < until and not hasattr(window, "scale"):
            root.update()
        spot = m.box_of(window.items[0], window.grid, window.scale, window.at)
        mouse = types.SimpleNamespace(x=spot[0] + 5, y=spot[1] + 5)
        window.hover(mouse)
        check("hovering shows the item", "Dire Loop" in window.words.get("1.0", "end") and str(window.plan["state"]) == "disabled")
        window.pin(mouse)
        window.look(None)
        check("a click keeps it and offers a plan", "Dire Loop" in window.words.get("1.0", "end") and str(window.plan["state"]) == "normal")
        window.choose("Sell")
        window.pinned = None
        window.hover(mouse)
        check("items of another group are not pointed at", window.over is None and not problems)
        root.destroy()

print("%d failure(s)" % len(failures))
sys.exit(1 if failures else 0)
