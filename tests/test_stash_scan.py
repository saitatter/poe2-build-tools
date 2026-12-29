"""Offline tests of the stash window and of finding items in a picture of a drawn stash tab; needs numpy and Pillow. Usage: python test_stash_scan.py
With data/test/stash_tab1.png and .txt (a real tab and its full scan, not in the repository) that tab is checked too."""
import collections, os, sys, tempfile

from PIL import Image, ImageDraw

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from poe2.core import config
from poe2.items import stash_grid as s, stash_hand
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
            boxes = s.boxes(picture, grid, s.occupied_cells(picture, grid))
            # the mouse on each cell that has an item, as in the collector
            shifts = [(12 * i, 12 * j) for i in (0, 1) for j in (0, 1)] if quad else [(0, 0)]
            inside = {s.box_at(boxes, row + down, column + right, text): text
                      for down, right in shifts for (row, column), text in cells.items()}
            check("%s, %s tab at %d pixels: every item has its box" % (name, "quad" if quad else "normal", picture.height), grid[3] == (24 if quad else 12)
                  and collections.Counter(inside.values()) == {text: n * (4 if quad else 1) for text, n in wanted.items()})


names = {(r + i, c + j): "Rarity: Rare\nItem %d" % n for n, (r, c, h, w, _, _) in enumerate(ITEMS) for i in range(h) for j in range(w)}
every_size("drawn", full_screen(image), names, collections.Counter("Rarity: Rare\nItem %d" % n for n in range(len(ITEMS))))
real = os.path.join(config.ROOT, "data", "test", "stash_tab1")
if os.path.exists(real + ".png") and os.path.exists(real + ".txt"):
    every_size("real", full_screen(Image.open(real + ".png")), s.read_recording(real + ".txt"), collections.Counter(read_items(real + ".txt")))

# collecting by hand: the picture of the user, then one copy for each item
screen = full_screen(image)
ImageDraw.Draw(screen).rectangle(s.CLOSE_BUTTON, fill=(150, 20, 20))
ring = lambda name: "Item Class: Rings\nRarity: Rare\n%s\nGold Ring" % name
armour = "Item Class: Staves\nRarity: Rare\nShell\nStaff"
spot = lambda row, column: (X + CELL * (column + 0.5), Y + CELL * (row + 0.5))
with tempfile.TemporaryDirectory() as folder:
    path = os.path.join(folder, "open.txt")
    hand = stash_hand.Collector(path, screen.size)
    check("a cut picture is not taken", "whole screen" in hand.take(screen.crop((0, 0, 900, 900)), (0, 0)))
    check("a picture without the stash is not taken", "not look open" in hand.take(Image.new("RGB", screen.size), (0, 0)))
    hand.take(screen, (0, 0))
    hand.take(armour, spot(1, 3))
    hand.take(ring("A"), spot(2, 0))
    hand.take(ring("B"), spot(2, 1))
    hand.take(ring("B"), spot(2, 1))
    hand.take("some chat text", spot(2, 1))
    check("an item gets the box under the mouse, once", sorted(i[:4] for i in hand.items) == [(0, 2, 4, 2), (2, 0, 1, 1), (2, 1, 1, 1)])
    check("the list and the picture are saved", len(read_items(path)) == 3 and os.path.exists(s.picture_beside(path)) and hand.finish())
    hand = stash_hand.Collector(path, screen.size)
    hand.take(screen, (0, 0))
    hand.take("Item Class: Bows\nRarity: Rare\nX\nBow", spot(0, 0))
    hand.take("Item Class: Bows\nRarity: Rare\nY\nBow", spot(1, 1))
    check("two items seen as one box are both kept", sorted(i[:4] for i in hand.items) == [(0, 0, 1, 1), (1, 1, 1, 1)])
    hand.finish()
    hand = stash_hand.Collector(path, screen.size)
    hand.take(screen, (0, 0))
    for text, at in ((armour, spot(1, 3)), (ring("A"), spot(2, 0)), (ring("B"), spot(2, 1))):
        hand.take(text, at)
    hand.finish()
    hand = stash_hand.Collector(path, screen.size)
    check("collecting nothing gives the earlier tab back", not hand.finish() and len(read_items(path)) == 3 and os.path.exists(s.picture_beside(path)))
    hand = stash_hand.Collector(path, screen.size)
    for text in (armour, ring("A"), ring("A"), ring("B")):
        hand.take(text, (0, 0))
    check("without a picture the items are laid out, each once", [i[:4] for i in hand.items] == [(0, 0, 1, 1), (0, 1, 1, 1), (0, 2, 1, 1)])

# the window with the prices
def refused(call):
    try:
        call()
    except ValueError as error:
        return str(error)


class Quiet:
    """The parts of the market that need no search."""
    league = "Test"

    def filters(self, item):
        return [("explicit.stat_life", 30.0) for mod in item["mods"] if "Life" in mod], []


fake = Quiet()
import json, time, types

from poe2.items import stash_jobs as jobs, stash_map as m, stash_paint, stash_tab, triage
from poe2.trade import history, rules, sales, uses

RING = "Item Class: Rings\nRarity: Rare\nDire Loop\nRuby Ring\n--------\nItem Level: 80\n--------\n+30(20-40) to maximum Life"
BOW = "Item Class: Bows\nRarity: Magic\nLong Bow\n--------\nItem Level: 81\n--------\nUnidentified (Tier 3)"
rates = {"divine": 300.0, "chaos": 15.0}
known = {"text": RING, "title": "Dire Loop, Ruby Ring", "class": "Rings", "rarity": "Rare", "ilvl": 80, "corrupted": False, "unidentified": False,
         "verdict": "CRAFT", "why": "~30 ex (from 5 ex; 9 listings, x)", "worth": 30.0, "price": {"low": 5.0, "typical": 30.0, "matches": 9, "how": "x"}, "listed": 90.0,
         "closest": [["life and resistances", 60.0, [["+80 to maximum Life", 0.5], ["80+ total elemental resistance", 1.0]]]],
         "craft": {"says": "+20 ex for ~10 ex", "why": None, "net": 20.0, "cost": 10.0, "better": 0.4, "worse": 0.1, "hits": [],
                   "steps": [{"name": "Exalted Orb", "cost": 1.0, "stop": None}, {"name": "Chaos Orb", "cost": 9.0, "stop": 45.0}]}}
with tempfile.TemporaryDirectory() as folder:
    # the real sales, settings and report of the user are not touched
    sales.FILE, jobs.CONFIG, jobs.OPTIONS, jobs.BOARD = (os.path.join(folder, n) for n in ("sales.json", "config.json", "window.json", "board.json"))
    scan_file, prices = os.path.join(folder, "open.txt"), os.path.join(folder, "prices.json")
    with open(scan_file, "w", encoding="utf-8") as f:
        f.write("===== tab 2,0 1x1 =====\n%s\n===== tab 2,1 1x1 =====\n%s\n===== tab 0,2 4x2 =====\n%s\n" % (RING, RING, BOW))
    with open(prices, "w", encoding="utf-8") as f:
        json.dump({"items": [known], "rates": rates, "left": 3}, f)
    items, got, notes = m.load(scan_file, prices)
    check("two equal items both get the price, an unknown one waits", [i["verdict"] for i in items] == ["CRAFT", "CRAFT", None] and notes == ["3 items not priced yet"])
    relisted, noted_file = os.path.join(folder, "relisted.txt"), "===== x 0,0 1x1 =====\n%s\n--------\nNote: ~price 3 chaos\n" % RING
    with open(relisted, "w", encoding="utf-8") as f:
        f.write(noted_file)
    again = m.load(relisted, prices)[0][0]
    check("a new price note keeps the price that was found", (again["worth"], again["listed"]) == (30.0, 45.0) and "~price 3" in again["text"])
    check("each tab keeps its own prices", triage.details_of(m.OPEN) == triage.DETAILS and len({triage.details_of(p) for p in (
        m.OPEN, triage.ITEMS, os.path.join(triage.TABS, "a.txt"))}) == 3 and triage.details_of(os.path.join(triage.TABS, "a.txt")) == jobs.tabs(m.OPEN).get(
        "a", (0, os.path.join(triage.TABS, "a.json")))[1])
    check("the tier after Unidentified is understood", items[2]["unidentified"] and stash_paint.badge(items[2], got)[0][0] == "identify")
    s.save_picture(image, GRID, s.picture_beside(scan_file))
    picture, grid = m.tab_picture(scan_file, items)
    check("the picture of the tab keeps the place of its grid", picture.width < image.width and picture.getpixel((round(grid[0] + CELL), round(grid[1] + 5)))
          == image.getpixel((round(X + CELL), round(Y + 5))))
    view, scale, at = m.paint(picture, grid, items, got, (500, 500))
    centre = lambda item: tuple((a + b) / 2 for a, b in zip(m.box_of(item, grid, scale, at)[:2], m.box_of(item, grid, scale, at)[2:]))
    check("the item under the mouse is found", all(m.item_at(items, grid, scale, at, *centre(i)) is i for i in items) and m.item_at(items, grid, scale, at, 499, 499) is None)
    check("an item without a price says why", [stash_paint.badge(dict(items[0], worth=None, craft=None, uses=[], verdict=v), got)[0][0]
                                             for v in ("CHECK", "SALVAGE", "DISENCHANT")] == ["no price", "salvage", "disench."])
    jewel = {"class": "Jewels", "rarity": "Magic", "mods": ["10% increased Fire Damage"], "ilvl": 60}
    check("a magic jewel is priced whatever its level", triage.worth_pricing(jewel) and not triage.worth_pricing(dict(jewel, mods=[]))
          and not triage.worth_pricing(dict(jewel, **{"class": "Rings"})))
    check("a price is given in the nearest orb", [m.money(v, got, True) for v in (0.9, 12, 30, 300, 450)] == ["0.9 ex", "12 ex", "2 chaos", "1.0 div", "1.5 div"])
    one_item = dict(items[0], craft=None, uses=[], listed=None)
    check("the price an item is listed for is on it", [stash_paint.badge(dict(one_item, **more), got)[-1][0] for more in (
        {"mark": {"state": "listed", "asked": 45.0}}, {"listed": 9.0}, {"mark": {"state": "sold", "got": 30.0}}, {"mark": {"state": "withdrawn"}, "listed": 9.0})]
        == ["listed 3 chaos", "listed 9 ex", "SOLD 2 chaos", "2 chaos?"])
    check("uncertain prices carry a question mark", stash_paint.badge(items[0], got) == [("2 chaos?", "#ffffff"), ("listed 6 chaos", m.COLOURS["EQUIP"]), ("craft +1.3 chaos", m.COLOURS["CRAFT"])])
    said = "\n".join(text for _, text in m.details(items[0], got))
    check("the details have the steps, when to stop and what is missing", all(part in said for part in (
        "1. Exalted Orb", "2. Chaos Orb", "less than 3 chaos", "needs +80 to maximum Life (50% there)", "has 80+ total", "probably too much")))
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
        scan, stop = window.actions["Collect a tab"], window.actions["Stop"]
        rest = scan["background"]
        scan.over(True)
        lit = scan["background"]
        scan.over(False)
        check("a button lights up under the mouse", lit != rest and scan["background"] == rest)
        stop.over(True)
        check("a button that is off is faded and does not light up", str(stop["state"]) == "disabled" and stop["background"] == m.OFF
              and stop["cursor"] == "arrow")
        stop.over(False)
        scan.configure(state="disabled")
        check("also a golden one", scan["background"] == m.OFF)
        scan.configure(state="normal")
        kept = stash_hand.clipboard, stash_hand.clipboard_change, stash_hand.cursor
        copies = [0]
        stash_hand.clipboard_change, stash_hand.cursor = lambda: copies[0], lambda: (0, 0)
        stash_hand.clipboard = lambda: RING.replace("Dire", "Copied")
        jobs._write(jobs.OPTIONS, {"price_after_collecting": False})
        window.collect()
        copies[0] = 1
        until = time.time() + 5
        while time.time() < until and not window.hand.items:
            root.update()
        check("the window collects what is copied", len(window.hand.items) == 1 and window.actions["Collect a tab"]["text"] == "Done collecting")
        window.collect()
        stash_hand.clipboard, stash_hand.clipboard_change, stash_hand.cursor = kept
        window.read()
        window.choose("All")
        check("and shows it", [i["title"] for i in window.items] == ["Copied Loop, Ruby Ring"] and not problems)
        os.replace(scan_file + ".old", scan_file)
        os.replace(s.picture_beside(scan_file) + ".old", s.picture_beside(scan_file))
        window.read()
        window.choose("All")

        sorts = {v: [name for name, _ in m.GROUPS[1:-1] if m.in_group({"verdict": v}, name)] for v in m.SAYS}
        check("what to salvage and what to disenchant have groups of their own, and every verdict has one group",
              sorts["SALVAGE"] == ["Salvage"] and sorts["DISENCHANT"] == ["Disenchant"] and all(len(names) == 1 for names in sorts.values()))
        before = [i["title"] for i in window.items]
        first = window.items[0]
        menu = window.menu_for(first)
        labels = [menu.entrycget(n, "label") for n in range(menu.index("end") + 1) if menu.type(n) == "command"]
        check("an item has a right click menu", [l.split(":")[0].split(" ")[0] for l in labels] == ["Salvaged", "Disenchanted", "Sold", "Take", "Listed"])
        menu.invoke(0)
        check("a salvaged item leaves the tab, also for pricing", len(window.items) == len(before) - 1 and len(read_items(scan_file)) == len(before) - 1
              and [how for _, how, _ in stash_tab.gone(scan_file)] == ["salvaged"] and not problems)
        window.menu_for(window.items[0]).invoke(2)
        window.asking_price.done()
        check("an item sold from the menu leaves it too", len(window.items) == len(before) - 2 and not problems)
        back = window.menu_for(None)
        back.invoke(0)
        window.menu_for(None).invoke(0)
        check("and they can be brought back, a sale with its mark", [i["title"] for i in window.items] == before and not stash_tab.gone(scan_file)
              and not sales.Ledger(jobs.LocalMarket(window.rates)).rows and not problems)

        from poe2.items import stash_icons
        os.makedirs(window.icon_folder)
        for word in stash_icons.ORBS:
            Image.new("RGBA", (32, 32), (0, 255, 255, 255)).save(os.path.join(window.icon_folder, word + ".png"))
        check("the icon stands for the name of the orb", stash_paint.with_icon("listed 2 chaos", window.orbs()) == ("listed 2", "chaos", "")
              and stash_paint.with_icon("2 chaos?", window.orbs()) == ("2", "chaos", "?") and stash_paint.with_icon("no price", window.orbs()) is None
              and not m.PRICE.search("Adds 1 to 5 chaos damage"))
        slim = dict(window.items[0], cell=(0, 0, 4, 1), worth=15.0, craft=None, listed=None, mark=None, uses=[])
        narrow = [m.paint(window.picture, (12, 12, 60, 12, 12), [slim], window.rates, (800, 800), icons=icons)[0] for icons in ((), window.orbs())]
        check("a narrow item has the icon too", (0, 255, 255) in {c for _, c in narrow[1].getcolors(10 ** 6)})
        window.pinned = window.items[0]
        window.written = None
        window.choose("All")
        root.update()
        check("icons are in the panel and on the picture", window.words.image_names() and (0, 255, 255) in {
              c for _, c in m.paint(window.picture, window.grid, window.items, window.rates, (900, 900), icons=window.orbs())[0].getcolors(10 ** 6)} and not problems)
        said = window.words.get("1.0", "end")
        window.toggle_list()
        root.update()
        row = window.rows.get_children()[0]
        check("panel, list and total have the number and the icon, without the name", not m.PRICE.search(said) and window.rows.item(row, "image")
              and not window.rows.item(row, "text") and str(window.total["image"]) and not problems)
        window.toggle_list()
        check("fetching asks nothing when the icons are there", stash_icons.fetch(window.icon_folder, market=object()) is None)

        check("a price note is in the nearest orb", [jobs.price_note(v, rates) for v in (5, 30, 450)]
              == ["~price 5 exalted", "~price 2 chaos", "~price 1.5 divine"])
        window.pin_item = window.items[0]
        window.pinned = window.items[0]
        window.choose("All")
        window.tools["note"].invoke()
        check("the note is copied for the game", root.clipboard_get() == jobs.price_note(window.items[0]["worth"], window.rates))
        window.find.set("copied nothing")
        check("the search field hides what does not match", not any(window.shown(i) for i in window.items))
        window.find.set("ruby ring")
        check("and keeps what does", any(window.shown(i) for i in window.items))
        window.find.set("")
        window.toggle_list()
        root.update()
        prices = [next(i for i in window.items if i["title"] == window.rows.item(row, "values")[0])["worth"] or -1 for row in window.rows.get_children()]
        check("the list has every item, the dearest first", len(prices) == len(window.items) and prices == sorted(prices, reverse=True))
        window.toggle_list()

        opened = []
        kept_market, kept_open, m.Market = m.Market, m.webbrowser.open, lambda: fake
        m.webbrowser.open = opened.append
        window.tools["page"].invoke()
        window.tools["mods"].invoke()
        picked = window.asking_mods.chosen()
        window.asking_mods.destroy()
        check("the trade page and the modifiers to choose need no search", opened and "trade2/search/poe2/" in opened[0] and "?q=" in opened[0]
              and picked and picked[0][0] == "+30 to maximum Life" and picked[0][1] == 24 and not problems)
        m.Market, m.webbrowser.open = kept_market, kept_open

        # a job of one item: its answer is shown, also for an item that is in no tab
        entry = dict(known, text=RING.replace("Dire", "Lone"), title="Lone Loop, Ruby Ring", worth=45.0, price={"typical": 45.0, "at": time.time() - 7200}, state="done")
        script = 'import json; print("PROGRESS " + json.dumps({"phase": "result", "item": %s}), flush=True)' % "json.loads(%r)" % json.dumps(entry)
        real, asked_for = jobs.subprocess.Popen, []
        jobs.subprocess.Popen = lambda command, **more: asked_for.append(command) or real([sys.executable, "-u", "-c", script], **more)
        window.pinned = None
        stash_hand.clipboard_change, stash_hand.cursor = lambda: copies[0], lambda: (0, 0)
        stash_hand.clipboard = lambda: entry["text"]
        window.price_check()
        copies[0] += 1
        until = time.time() + 10
        while time.time() < until and not (window.checked and not window.single):
            root.update()
        check("an item copied during a price check is priced and shown", window.checked and window.current()["title"] == "Lone Loop, Ruby Ring"
              and "Searched 2 hours ago" in window.words.get("1.0", "end") and "--details" not in asked_for[0] and not problems)
        window.price_check()
        jobs.subprocess.Popen = real
        inside = window.items[-1]
        script = 'import json; print("PROGRESS " + json.dumps({"phase": "result", "item": %s}), flush=True)' % "json.loads(%r)" % json.dumps(
            dict(known, text=inside["text"], state="done"))
        jobs.subprocess.Popen = lambda command, **more: real([sys.executable, "-u", "-c", script], **more)
        window.pinned = window.checked = None
        window.price_one({"text": inside["text"]})
        until = time.time() + 10
        while time.time() < until and window.single:
            root.update()
        check("a checked item that is in the tab is shown too", window.current() and window.current()["text"] == inside["text"])
        jobs.subprocess.Popen = real
        window.pinned = None
        stash_hand.clipboard, stash_hand.clipboard_change, stash_hand.cursor = kept
        window.checked = None

        window.open_tab("Tab 1")
        window.open_tab(jobs.new_tab(window.base, "Rings"))
        check("a new tab starts empty", window.tab == "Rings" and window.items == [] and not problems)
        check("the tabs are side by side, the open one marked", list(window.tab_buttons) == [jobs.ALL, "Tab 1", "Rings"]
              and window.tab_buttons["Rings"].look[0] == m.TAB_ON and window.tab_buttons["Tab 1"].look[0] == m.TAB)
        window.tab_buttons["Tab 1"].invoke()
        check("a click on a tab opens it", window.tab == "Tab 1" and len(window.items) > 0)
        check("two tabs cannot have the same name", bool(refused(lambda: jobs.new_tab(window.base, "Rings"))))
        window.open_tab("Tab 1")
        check("and the first tab is still there", len(window.items) > 0)

        from poe2.items import public_tabs
        entry = {"listing": {"price": {"type": "~b/o", "amount": 2, "currency": "chaos"}, "stash": {"name": "19", "x": 10, "y": 0}},
                 "item": {"name": "Phoenix Fingers", "typeLine": "Grim Gloves", "baseType": "Grim Gloves", "rarity": "Rare", "ilvl": 66, "w": 2, "h": 2,
                          "frameType": 2, "properties": [{"name": "[EnergyShield|Energy Shield]", "values": [["88", 1]], "type": 18}],
                          "explicitMods": [{"description": "+66 to maximum Life"}], "implicitMods": [{"description": "Immune to [Curse|Curses]"}]}}
        copied = public_tabs.text_of(entry, {"Grim Gloves": "Gloves"})
        got_back = public_tabs.parse(copied)
        check("a listing becomes the text of an item", (got_back["class"], got_back["title"], got_back["mods"], got_back["note"])
              == ("Gloves", "Phoenix Fingers, Grim Gloves", ["+66 to maximum Life"], "~b/o 2 chaos") and "Energy Shield: 88" in copied)


        class Site:
            league, calls, asked = "Test", [], []

            def _get(self, url, payload=None, policy=None):
                self.calls.append(policy)
                self.asked.append(payload)
                return {"total": 1, "result": ["a"], "id": "q"} if policy == "search" else {"result": [entry]}


        site = Site()
        check("one search and one page for a single listing", public_tabs.listings(site, "Me#1") == ([entry], 1) and site.calls == ["search", "fetch"])
        check("items without a price are asked for too", site.asked[0]["query"]["filters"]["trade_filters"]["filters"]["sale_type"] == {"option": "any"})
        class Big(Site):
            """120 listings, two of each of the levels 1 to 60; a search names 50 at most."""
            def _get(self, url, payload=None, policy=None):
                if policy == "fetch":
                    return {"result": [{"id": i} for i in url.split("/fetch/")[1].split("?")[0].split(",")]}
                levels = payload["query"]["filters"].get("type_filters", {}).get("filters", {}).get("ilvl", {"min": 0, "max": 100})
                inside = [str(n) for n in range(120) if levels["min"] <= n // 2 + 1 <= levels["max"]]
                return {"total": len(inside), "result": inside[:50], "id": "q"}


        found, total = public_tabs.listings(Big(), "Me#1")
        check("more listings than one search names are all read", total == 120 and sorted(int(e["id"]) for e in found) == list(range(120)))
        store = __import__("poe2.trade.market", fromlist=["Market"]).Market("Test")
        store.divine, store._rate = lambda: 300.0, lambda currency: {"chaos": 15.0, "exalted": 1.0}.get(currency)

        class Pages(Big):
            def _get(self, url, payload=None, policy=None):
                self.calls.append(url)
                return super()._get(url, payload, policy)

        seen = {str(n): [1000 + n, None] for n in range(100)}
        pages, answers = Pages(), []
        pages.calls = []
        public_tabs.listings(pages, "Me#1", seen=seen, got=lambda page: answers.append([e["id"] for e in page]))
        check("listings not read before come first, then the oldest, each answer handed on",
              sorted(map(int, answers[0] + answers[1])) == list(range(100, 120)) and answers[2][0] == "0" and len(answers) == 12 and len(seen) == 120)
        partial = os.path.join(os.path.dirname(window.base), "partial.txt")
        ring = lambda name: "Item Class: Rings\nRarity: Rare\n%s\nRuby Ring\n--------\n+5 to Strength" % name
        first = stash_tab.add(partial, [(0, 0, 1, 1, ring("One")), (0, 1, 1, 1, ring("Two"))])
        stash_tab.take_out(partial, (0, 1), "salvaged")
        more = stash_tab.add(partial, [(0, 0, 1, 1, ring("Three")), (1, 0, 1, 1, ring("One")), (2, 0, 1, 1, ring("Two")),
                                       (0, 0, 1, 1, ring("One") + "\n--------\nNote: ~price 1 chaos"), (3, 0, 1, 1, ring("Four"))])
        check("a part of an import adds to a tab and takes nothing away", first == [(0, 0), (0, 1)] and more == [(0, 0), (3, 0)]
              and [row[:2] for row in stash_tab.read_scan(partial)] == [(0, 0), (3, 0)] and "~price 1 chaos" in stash_tab.read_scan(partial)[0][4]
              and stash_tab.gone(partial))
        os.remove(partial)
        public_tabs.save(store, window.base, [entry], {"Grim Gloves": "Gloves"}, partial=True)
        public_tabs.save(store, window.base, [dict(entry, item=dict(entry["item"], name="Other Fingers"),
                                                   listing={"stash": {"name": "19", "x": 0, "y": 0}})], {"Grim Gloves": "Gloves"}, partial=True)
        check("a part of an import makes a tab and adds to it",
              len(stash_tab.read_scan(jobs.tabs(window.base)["public 19"][0])) == 2)
        os.remove(jobs.tabs(window.base)["public 19"][0])
        made = public_tabs.save(store, window.base, [entry], {"Grim Gloves": "Gloves"})
        window.open_tab("public 19")
        check("a public tab opens with the places and the listed prices", made == {"public 19": 1} and len(window.items) == 1
              and tuple(window.items[0]["cell"]) == (0, 10, 2, 2) and m.listed_price(window.items[0]) == 30 and not problems)
        check("an item still waiting shows what it is listed for", [t for t, _ in stash_paint.badge(window.items[0], window.rates)] == ["listed 2 chaos"])
        import io
        art = io.BytesIO()
        Image.new("RGBA", (64, 64), (255, 0, 255, 255)).save(art, "PNG")
        asked_of = []
        with_art = dict(entry, item=dict(entry["item"], icon="https://web.poecdn.com/gen/image/x/Gloves.png"))
        for _ in range(2):
            public_tabs.save(store, window.base, [with_art], {"Grim Gloves": "Gloves"}, get=lambda address: asked_of.append(address) or art.getvalue())
        window.stamp = None
        window.read()
        drawn, _ = m.tab_picture(window.path, window.items)
        check("a public tab shows the pictures of its items, fetched once", len(asked_of) == 1 and (255, 0, 255) in {c for _, c in drawn.getcolors(10 ** 6)})
        check("only GGG's image server is asked for pictures", stash_icons.download("https://example.com/x.png") is None)
        window.open_tab("Tab 1")

        window.open_tab(jobs.ALL)
        root.update()
        places = [window.rows.item(r, "values")[3] for r in window.rows.get_children()]
        check("all tabs are one list, each item with its tab", len(places) == len(window.items) and set(places) == {"Tab 1", "public 19"}
              and str(window.shape["state"]) == "disabled" and not problems)
        there = next(i for i in window.items if i["home"][0] == "public 19")
        window.gone(there, "removed")
        check("an item taken off in the list leaves its own tab", "public 19" not in {i["home"][0] for i in window.items} and stash_tab.gone(there["home"][1]))
        window.bring_back()
        there = next(i for i in window.items if i["home"][0] == "public 19")
        window.show_in_tab(there)
        root.update()
        check("and is shown in its tab", window.tab == "public 19" and window.pinned["title"] == there["title"] and window.canvas.winfo_manager() and not problems)
        window.find.set("ring")
        window.field.event_generate("<Return>") if window.field.focus_get() == window.field else window.open_tab(jobs.ALL)
        check("a search goes on in all tabs", window.tab == jobs.ALL and any(window.shown(i) for i in window.items))
        window.let_go()
        check("Escape empties the search first", window.find.get() == "")
        window.open_tab("Tab 1")
        window.next_tab(1)
        after = window.tab
        window.next_tab(-1)
        check("Ctrl+Tab goes through the tabs", after == list(window.tab_buttons)[2] and window.tab == "Tab 1")
        window.pinned = window.items[0]  # at 2,0; the others are at 2,1 and 0,2
        key = types.SimpleNamespace(widget=window.canvas)
        window.step(key, (0, 1))
        right = window.pinned["cell"][:2]
        window.step(key, (0, -1))
        check("the arrows go to the next item", tuple(right) == (2, 1) and tuple(window.pinned["cell"][:2]) == (2, 0))
        window.step(types.SimpleNamespace(widget=window.field), (0, 1))
        check("but not while a search is typed", tuple(window.pinned["cell"][:2]) == (2, 0))
        window.let_go()
        check("then Escape lets go of the item", window.pinned is None and not problems)

        jobs._write(stash_tab.left_file(window.base), {"items": [{"title": "Sold Loop, Ruby Ring", "text": RING.replace("Dire", "Sold"), "tab": "public 19", "asked": 30.0, "time": 0}]})
        window.to_do()
        root.update()
        lines = len(window.todo.lines)
        window.todo.lines[0].buttons["sold"].invoke()
        window.asking_price.done()
        row = sales.Ledger(jobs.LocalMarket(window.rates)).find(RING.replace("Dire", "Sold"))
        check("what is gone is confirmed as sold from the to do window", row and row["state"] == "sold" and row["got"] == 30 and len(window.todo.lines) == lines - 1 and not problems)
        listing = next((line for line in window.todo.lines if "done" in line.buttons), None)
        listing.buttons["note"].invoke()
        copied_note = root.clipboard_get()
        listing.buttons["done"].invoke()
        check("a price is copied and marked as listed there, and the line goes", copied_note.startswith("~price ") and len(window.todo.lines) < lines - 1  # two equal items are one
              and any(i["mark"] and i["mark"]["state"] == "listed" for i in window.items) and not problems)
        window.todo.destroy()
        jobs._write(sales.FILE, {})
        window.read()

        window.left_as()
        kept_place = jobs.options()
        window.open_tab("Rings")
        window.restore()
        check("the window remembers its place and tab, beside the settings", window.tab == "Tab 1" and "place" in kept_place and kept_place["min_sell"] == jobs.DEFAULTS["min_sell"])
        check("a place on a screen that is gone is not used", os.name != "nt" or not m.on_screen(1000, 700, 90000, 50) and m.on_screen(1000, 700, 40, 20))
        window.open_tab("Tab 1")

        history_file = os.path.join(folder, "wealth.json")
        for when, tab, value in ((100, "a", 10.0), (200, "b", 5.0), (300, "a", 1.0)):
            jobs.snapshot(history_file, tab, value, when)
        listed, sold = jobs.wealth(history_file, [{"state": "sold", "ended": 250, "got": 3.0}, {"state": "listed", "ended": 0, "got": 9}])
        check("wealth adds the last price of every tab, and the sales", [v for _, v in listed] == [10.0, 15.0, 6.0] and sold == [(250, 3.0)])
        window.wealth()
        check("the wealth chart opens", window.chart.winfo_exists() and window.chart.canvas.find_all())
        window.chart.destroy()

        check("the items that are not priced have a group", sum(m.in_group(i, "Not done") for i in window.items) == 1)

        window.choose("All")
        window.pin(mouse)
        window.marks["sold"].invoke()
        dialog = window.asking_price
        root.update()
        middle = lambda one: (one.winfo_rootx() + one.winfo_width() / 2, one.winfo_rooty() + one.winfo_height() / 2)
        # a title bar lies between the place asked for and the place of the contents
        check("a small window opens over the middle of the main one", not root.winfo_viewable()
              or all(abs(a - b) <= 60 for a, b in zip(middle(dialog), middle(root))))
        check("the price is asked as a number and an orb from a list", tuple(dialog.orbs["values"]) == ("ex", "chaos", "div")
              and (dialog.amount.get(), dialog.orbs.get()) == ("2", "chaos"))
        dialog.amount.delete(0, "end")
        dialog.amount.insert(0, "2")
        dialog.done()
        check("an item can be marked as sold from the window", window.pinned["mark"]["got"] == 30 and stash_paint.badge(window.pinned, window.rates)[0][0] == "SOLD 2 chaos"
              and "Marked sold for 2" in window.words.get("1.0", "end"))
        window.marks["undo"].invoke()
        check("and the mark can be taken back", window.pinned["mark"] is None and not problems)

        # a job reports progress and the window follows it
        script = ('import json; print("PROGRESS " + json.dumps({"phase": "pricing", "done": 1, "total": 3, "searches": 2, "item": "Dire Loop"}), flush=True)\n'
                  'import time; time.sleep(30)')
        real = jobs.subprocess.Popen
        jobs.subprocess.Popen = lambda command, **more: real([sys.executable, "-u", "-c", script], **more)
        window.price()
        jobs.subprocess.Popen = real
        until = time.time() + 10
        while time.time() < until and window.progress.done != 1:
            root.update()
        check("progress and the time left are shown", "1 of 3 done" in window.doing.get() and "about 2:00 left" in window.doing.get()
              and str(window.actions["Price items"]["state"]) == "disabled" and str(window.actions["Stop"]["state"]) == "normal")
        window.stop()
        check("others see on the board that it ended", not jobs.running() and "stopped in the window" in jobs.last_board()["says"])
        beside = jobs.Board("an agent", "price", ["Tab 1", "Rings"])
        beside.post(done=1, total=4, words="1 of 4 done")
        window.follow()
        check("a job of an agent is shown, and no second one starts", "an agent: pricing 2 tabs together" in window.doing.get() and window.start("price", ["x"]) is False
              and [str(window.actions[n]["state"]) for n in ("Price items", "Price all tabs", "Collect a tab", "Stop")] == ["disabled"] * 3 + ["normal"])
        window.open_tab("Rings")
        window.open_tab("Tab 1")
        window.stop()
        check("the tabs can be looked at meanwhile, and Stop asks it to end", window.tab == "Tab 1" and window.job is None and beside.asked_to_stop())
        beside.end(True, "stopped at Tab 1")
        window.follow()
        check("its end is told", "stopped at Tab 1" in window.doing.get() and str(window.actions["Price items"]["state"]) == "normal" and not problems)
        check("pricing can be stopped", window.job is None and str(window.actions["Price items"]["state"]) == "normal" and not problems)

        jobs._write(jobs.CONFIG, {"league": "A", "character": "B", "build": "C", "skills": ["x"], "budgets": [20], "ehp_weight": 0.5, "kept": 1})
        dialog = m.stash_dialogs.settings_window(root, lambda: None)
        for key, value in (("league", "Next"), ("skills", "Lightning Arrow, Bow Shot"), ("max_cost", "50")):
            dialog.entries[key].delete(0, "end")
            dialog.entries[key].insert(0, value)
        dialog.save()
        written = jobs.settings()
        check("the settings are saved in their types and other keys stay", written["league"] == "Next" and written["skills"] == ["Lightning Arrow", "Bow Shot"]
              and written["budgets"] == [20] and written["kept"] == 1 and jobs.options()["max_cost"] == 50)
        root.destroy()

# what the sales say
sold = lambda kind, ratio, mods=(): {"state": "sold", "class": kind, "rarity": "Rare", "mods": list(mods), "guess": 40.0, "got": 40.0 * ratio, "since": 0}
rows = [sold("Rings", 0.5), sold("Rings", 0.5), sold("Rings", 0.6)] + [sold("Belts", 1.0) for _ in range(4)]
found = rules.price_rules(rows)
check("a kind that sells for less becomes a rule", [(r["when"], round(r["factor"], 2)) for r in found[:1]] == [([("class", "Rings")], 0.5)])
check("the rule holds for another item of that kind only", rules.matching(found, sold("Rings", 1)) and not rules.matching(found, sold("Belts", 1)))
check("two sales make no rule", rules.price_rules(rows[:2] + rows[3:]) == [])
spirit = [sold("Amulets", 2.0, ["+%d to Spirit" % n]) for n in (30, 40, 50)] + [sold("Amulets", 1.0, ["+1 to maximum Life"]) for _ in range(3)]
check("a modifier that brings more is found, whatever its number", ("mod", "+# to spirit") in rules.price_rules(spirit)[0]["when"])
unsold = [dict(sold("Boots", 1), state="withdrawn") for _ in range(3)] + [sold("Rings", 1) for _ in range(3)]
check("what does not sell is said", any(r["kind"] == "unsold" and r["unsold"] == 3 for r in rules.infer(unsold, now=1)))
progress = jobs.Progress(now=100)
progress.take({"phase": "pricing", "done": 0, "total": 4, "searches": 4, "item": "a"}, now=100)
progress.take({"phase": "pricing", "done": 2, "total": 4, "searches": 2, "item": "b"}, now=130)
check("the time left follows the searches made so far", progress.seconds_left(now=130) == 30)
progress.take({"phase": "limit", "wait": 90}, now=130)
reading = jobs.Progress(now=100)
reading.take({"phase": "public", "done": 10, "total": 63}, now=100)
reading.take({"phase": "limit", "wait": 60}, now=100)
check("so is one while the public tabs are read", reading.words(now=110) == "reading your public tabs on the trade site: 10 of 63 | waiting for the trade site limit: 0:50 | 0:10 so far")
check("a wait for the trade site is counted down", "waiting for the trade site limit: 1:30" in progress.words(now=130))


# pricing item by item: a refusal of the trade site is waited out, and each item is saved
class Refusing:
    league, refused, seen = "test", 0, []

    def remembers(self, name):
        return False

    def gear_key(self, item):
        return item["text"]

    def gear(self, item):
        if not self.refused:
            self.refused = 1
            raise triage.RateLimited("wait", 0)
        return {"matches": 9, "how": "x", "low": 5.0, "typical": 30.0}

    def ninja(self):
        return {}

    def value(self, name):
        return None, None

    def divine(self):
        return 300.0

    def _rate(self, currency):
        return 1.0

    def _load(self, path):
        return {}

    def _save(self, path, data):
        if path == triage.DETAILS:
            self.seen.append([i["state"] for i in data["items"]])


events, market = [], Refusing()
triage.sales.FILE, kept_sleep = os.path.join(tempfile.gettempdir(), "no-sales.json"), triage.time.sleep
history.FILE = os.path.join(tempfile.gettempdir(), "no-history.json")
triage.time.sleep = lambda seconds: None
report_file, triage.REPORT = triage.REPORT, os.path.join(tempfile.gettempdir(), "triage_test_report.md")
triage.triage([RING, RING.replace("Dire", "Other")], market=market, progress=events.append)
triage.time.sleep = kept_sleep
events_of_two = list(events)
with tempfile.TemporaryDirectory() as folder:  # a sale marked while a tab is priced
    kept_file, sales.FILE = sales.FILE, os.path.join(folder, "sales.json")
    kept_history, history.FILE = history.FILE, os.path.join(folder, "history.json")
    book = lambda: sales.Ledger(jobs.LocalMarket(rates))

    class Selling(Refusing):
        refused = 1

        def gear(self, item):
            book().mark(RING, "sold", "2 chaos", 30.0)
            return Refusing.gear(self, item)

        _load, _save, league = staticmethod(jobs.Market._load), staticmethod(jobs.Market._save), jobs.LocalMarket(rates).league

    kept_details, triage.DETAILS = triage.DETAILS, os.path.join(folder, "details.json")
    triage.triage([RING.replace("Dire", "Other") + "\n--------\nNote: ~price 5 exalted"], market=Selling(), progress=events.append)
    triage.DETAILS = kept_details
    check("a sale marked while pricing runs is kept", book().find(RING) and len(book().rows) == 2)
    sales.FILE, history.FILE = kept_file, kept_history
os.remove(triage.REPORT)
check("a refusal is waited out and the item still priced", [e["phase"] for e in events_of_two].count("limit") == 1 and events_of_two[-1]["phase"] == "done")
check("the details are saved while it runs", market.seen[0] == ["working", "waiting"] and ["done", "working"] in market.seen and market.seen[-1] == ["done", "done"])



# prices learned before save searches
def band(name, life, extra=""):
    return triage.parse("Item Class: Rings\nRarity: Rare\n%s\nRuby Ring\n--------\nItem Level: 80\n--------\n+%d to maximum Life%s" % (name, life, extra))


class Stored:
    league = "test"
    files = {}

    def _load(self, path):
        return self.files.get(path, {})

    def _save(self, path, data):
        self.files[path] = data


price = lambda value: {"typical": value, "low": value, "matches": 20, "how": "x"}
learned = history.History(Stored(), now=1000)
for n in range(6):
    learned.record(band("Cheap %d" % n, 20 + n), price(1.0))
learned.save()
learned = history.History(Stored(), now=2000)
weak = [band("Weak %d" % n, 10) for n in range(40)]
got = [learned.estimate(item) for item in weak]
check("an item like the cheap ones needs no search, but some are searched as a control", 0 < got.count(None) < 20
      and all(g["history"] == "cheap" and g["typical"] == 1.0 for g in got if g))
check("a higher roll than any cheap one is searched", all(learned.estimate(band("High %d" % n, 90)) is None for n in range(10)))
check("an unknown modifier is searched", all(learned.estimate(band("New %d" % n, 10, "\n+40 to Spirit")) is None for n in range(10)))
check("one like a searched one takes its price", learned.estimate(band("Twin", 25))["typical"] == 1.0)
learned.record(band("Surprise", 12), price(80.0))
learned.record(band("Surprise two", 13), price(90.0))
learned.save()
after = history.History(Stored(), now=3000)
check("expensive finds end the prediction", not any((after.estimate(i) or {}).get("history") == "cheap" for i in weak))
Stored.files[sales.FILE] = {"test": [{"state": "sold", "class": "Rings", "mods": ["+50 to maximum Life"], "got": 45.0, "ended": 900}]}
check("what you sold comes first", history.History(Stored(), now=1000).estimate(band("Sold twin", 55))["typical"] == 45.0)
verdict = triage.judge(market, weak[0], None, 2.0, False, {"history": "cheap", "typical": 1.0, "low": 1.0, "matches": None, "how": "x"})
check("a predicted cheap item is never advised to be destroyed", verdict[0] == "KEEP" and "not searched" in verdict[1])



# uniques that are good for something else
def unique(name, base, kind, extra=""):
    return triage.parse("Item Class: %s\nRarity: Unique\n%s\n%s\n--------\nItem Level: 80\n--------\n+10 to maximum Life%s" % (kind, name, base, extra))


class Ninja:
    def unique(self, item):
        price = {"Loreweave|Ornate Ringmail": 180.0, "Gloom|Runemastered Waxed Jacket": 35.0}.get(item["name"] + "|" + item["base"])
        return price and {"typical": price, "matches": 9}

    def gear(self, item):
        return None


lua = 'return {\n\t["Waxed Jacket"] = {\n\t\t{\n\t\t\t["name"] = "Runemastered Waxed Jacket",\n\t\t},\n\t},\n}\n'
loot = ('Show # $type->uniques $tier->t1 !a\n\tRarity Unique\n\tBaseType == "Ring" "Ruby"\n'
        'Show # $type->uniques $tier->hideable !c\n\tBaseType == "Iron Ring"\n')
known = uses.Uses(Ninja(), recipes=uses.read_recipes(lua), tiers=uses.read_tiers(loot), costs={})
ring_use = known.of(unique("Ming", "Amethyst Ring", "Rings"), 0.9)
check("a unique ring is an ingredient, with what that is worth", [(u["tag"], u["value"]) for u in ring_use] == [("Loreweave", 3.0)])
forge = known.of(unique("Gloom", "Waxed Jacket", "Body Armours"), 0.9)
check("a unique that the anvil makes dear says so", [(u["tag"], u["value"]) for u in forge] == [("forge 35", 35.0)])
rich = known.of(unique("Gloom", "Iron Hat", "Helmets", "\n--------\nSockets: S S\n--------\nTwice Corrupted"), 1.0)
check("a special copy is not trusted to the cheapest price", rich and rich[0]["warning"] and "twice corrupted" in rich[0]["says"] and "2 sockets" in rich[0]["says"])
blank = known.of(triage.parse("Item Class: Jewels\nRarity: Unique\nRuby\n--------\nUnidentified"), None)
check("an unidentified unique on a good base is pointed out", [u["tag"] for u in blank] == ["good base"] and uses.read_tiers(loot) == {"Ring": "t1", "Ruby": "t1"})
check("other items have no such uses", known.of(triage.parse(RING), 5.0) == [])

# nothing of this project may send input to the game
import glob, re
SENDS = re.compile(r"SetCursorPos|keybd_event|mouse_event|SendInput|SendKeys|pyautogui|pynput")
found = [path for path in glob.glob(os.path.join(config.ROOT, "poe2", "**", "*.py"), recursive=True)
         if not path.endswith("pob_engine.py") and SENDS.search(open(path, encoding="utf-8").read())]  # there: names PoB's own stubs
check("no script moves the mouse or presses keys", not found)

print("%d failure(s)" % len(failures))
sys.exit(1 if failures else 0)
