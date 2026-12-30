"""Offline tests of the prices on a stash tab and of finding items in a picture of a drawn stash tab; needs numpy and Pillow. Usage: python test_stash_scan.py
With data/test/stash_tab1.png and .txt (a real tab and its full scan, not in the repository) that tab is checked too."""
import collections, os, sys, tempfile, time, types

from PIL import Image, ImageDraw

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from poe2.core import config, store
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
import json

from poe2.items import stash_jobs as jobs, stash_paint, stash_tab, triage
from poe2.trade import combos, history, rules, sales, uses, worth

kept_data = tempfile.TemporaryDirectory()  # the sales and prices of the user are not touched
sales.FILE, history.FILE, combos.PRICES = (os.path.join(kept_data.name, name) for name in ("sales", "history", "combos"))
worth.LISTINGS, worth.MODEL = (os.path.join(kept_data.name, name) for name in ("listings", "weights"))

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
    store.save(prices, {"items": [known], "rates": rates, "left": 3})
    items, got, notes = stash_tab.load(scan_file, prices)
    check("two equal items both get the price, an unknown one waits", [i["verdict"] for i in items] == ["CRAFT", "CRAFT", None] and notes == ["3 items not priced yet"])
    relisted, noted_file = os.path.join(folder, "relisted.txt"), "===== x 0,0 1x1 =====\n%s\n--------\nNote: ~price 3 chaos\n" % RING
    with open(relisted, "w", encoding="utf-8") as f:
        f.write(noted_file)
    again = stash_tab.load(relisted, prices)[0][0]
    check("a new price note keeps the price that was found", (again["worth"], again["listed"]) == (30.0, 45.0) and "~price 3" in again["text"])
    check("each tab keeps its own prices", triage.details_of(triage.OPEN) == triage.DETAILS and len({triage.details_of(p) for p in (
        triage.OPEN, triage.ITEMS, os.path.join(triage.TABS, "a.txt"))}) == 3 and triage.details_of(os.path.join(triage.TABS, "a.txt")) == jobs.tabs(triage.OPEN).get(
        "a", (0, os.path.join(triage.TABS, "a")))[1])
    check("the tier after Unidentified is understood", items[2]["unidentified"] and stash_paint.badge(items[2], got)[0][0] == "identify")
    s.save_picture(image, GRID, s.picture_beside(scan_file))
    picture, grid = stash_paint.tab_picture(scan_file, items)
    check("the picture of the tab keeps the place of its grid", picture.width < image.width and picture.getpixel((round(grid[0] + CELL), round(grid[1] + 5)))
          == image.getpixel((round(X + CELL), round(Y + 5))))
    view, scale, at = stash_paint.paint(picture, grid, items, got, (500, 500))
    centre = lambda item: tuple((a + b) / 2 for a, b in zip(stash_paint.box_of(item, grid, scale, at)[:2], stash_paint.box_of(item, grid, scale, at)[2:]))
    check("the item under the mouse is found", all(stash_paint.item_at(items, grid, scale, at, *centre(i)) is i for i in items) and stash_paint.item_at(items, grid, scale, at, 499, 499) is None)
    check("an item without a price says why", [stash_paint.badge(dict(items[0], worth=None, craft=None, uses=[], verdict=v), got)[0][0]
                                             for v in ("CHECK", "SALVAGE", "DISENCHANT")] == ["no price", "salvage", "disench."])
    jewel = {"class": "Jewels", "rarity": "Magic", "mods": ["10% increased Fire Damage"], "ilvl": 60}
    check("a magic jewel is priced whatever its level", triage.worth_pricing(jewel) and not triage.worth_pricing(dict(jewel, mods=[]))
          and not triage.worth_pricing(dict(jewel, **{"class": "Rings"})))
    check("a price is given in the nearest orb", [stash_tab.money(v, got, True) for v in (0.9, 12, 30, 300, 450)] == ["0.9 ex", "12 ex", "2 chaos", "1.0 div", "1.5 div"])
    one_item = dict(items[0], craft=None, uses=[], listed=None)
    check("the price an item is listed for is on it", [stash_paint.badge(dict(one_item, **more), got)[-1][0] for more in (
        {"mark": {"state": "listed", "asked": 45.0}}, {"listed": 9.0}, {"mark": {"state": "sold", "got": 30.0}}, {"mark": {"state": "withdrawn"}, "listed": 9.0})]
        == ["listed 3 chaos", "listed 9 ex", "SOLD 2 chaos", "2 chaos?"])
    check("uncertain prices carry a question mark", stash_paint.badge(items[0], got) == [("2 chaos?", "#ffffff"), ("listed 6 chaos", stash_paint.COLOURS["EQUIP"]), ("craft +1.3 chaos", stash_paint.COLOURS["CRAFT"])])
    said = "\n".join(text for _, text in stash_tab.details(items[0], got))
    check("the details have the steps, when to stop and what is missing", all(part in said for part in (
        "1. Exalted Orb", "2. Chaos Orb", "less than 3 chaos", "needs +80 to maximum Life (50% there)", "has 80+ total", "probably too much")))
    untried = dict(items[0], craft={"says": "not tried: x", "why": "not tried: x"})
    check("not tried is not called not worth it", "Not tried: x." in [text for _, text in stash_tab.details(untried, got)])
    from poe2.items import stash_icons
    check("the icon stands for the name of the orb", stash_paint.with_icon("listed 2 chaos", dict.fromkeys(stash_icons.ORBS)) == ("listed 2", "chaos", "")
          and stash_paint.with_icon("2 chaos?", {"chaos": 1}) == ("2", "chaos", "?") and stash_paint.with_icon("no price", {"chaos": 1}) is None
          and not stash_paint.PRICE.search("Adds 1 to 5 chaos damage"))
    drawn = {word: Image.new("RGBA", (32, 32), (0, 255, 255, 255)) for word in stash_icons.ORBS}
    slim = dict(items[0], cell=(0, 0, 4, 1), worth=15.0, craft=None, listed=None, mark=None, uses=[])
    narrow = stash_paint.paint(picture, (12, 12, 60, 12, 12), [slim], got, (800, 800), icons=drawn)[0]
    check("a narrow item has the icon too", (0, 255, 255) in {c for _, c in narrow.getcolors(10 ** 6)})
    check("only GGG's image server is asked for pictures", stash_icons.download("https://example.com/x.png") is None)
    sorts = {v: [name for name, _ in stash_tab.GROUPS[1:-1] if stash_tab.in_group({"verdict": v}, name)] for v in stash_tab.SAYS}
    check("what to salvage and what to disenchant have groups of their own, and every verdict has one group",
          sorts["SALVAGE"] == ["Salvage"] and sorts["DISENCHANT"] == ["Disenchant"] and all(len(names) == 1 for names in sorts.values()))
    check("2.7 divine is asked in chaos, not rounded to 3 divine", jobs.price_note(2.7 * 375.7, {"divine": 375.7, "chaos": 22.9}) == "~price 44 chaos")
    check("a price note is in the nearest orb", [jobs.price_note(v, rates) for v in (5, 30, 450)]
          == ["~price 5 exalted", "~price 2 chaos", "~price 30 chaos"])
    history_file = os.path.join(folder, "wealth")
    for when, name, value in ((100, "a", 10.0), (200, "b", 5.0), (300, "a", 1.0)):
        jobs.snapshot(history_file, name, value, when)
    listed, sold = jobs.wealth(history_file, [{"state": "sold", "ended": 250, "got": 3.0}, {"state": "listed", "ended": 0, "got": 9}])
    check("wealth adds the last price of every tab, and the sales", [v for _, v in listed] == [10.0, 15.0, 6.0] and sold == [(250, 3.0)])

    from poe2.items import public_tabs
    entry = {"listing": {"price": {"type": "~b/o", "amount": 2, "currency": "chaos"}, "stash": {"name": "19", "x": 10, "y": 0}},
             "item": {"name": "Phoenix Fingers", "typeLine": "Grim Gloves", "baseType": "Grim Gloves", "rarity": "Rare", "ilvl": 66, "w": 2, "h": 2,
                      "frameType": 2, "properties": [{"name": "[EnergyShield|Energy Shield]", "values": [["88", 1]], "type": 18}],
                      "explicitMods": [{"description": "+66 to maximum Life"}], "implicitMods": [{"description": "Immune to [Curse|Curses]"}]}}
    copied = public_tabs.text_of(entry, {"Grim Gloves": "Gloves"})
    got_back = public_tabs.parse(copied)
    check("a listing becomes the text of an item", (got_back["class"], got_back["title"], got_back["mods"], got_back["note"])
          == ("Gloves", "Phoenix Fingers, Grim Gloves", ["+66 to maximum Life"], "~b/o 2 chaos") and "Energy Shield: 88" in copied)

    from poe2.items import affixes
    part = lambda name, tier, *ends: {"name": name, "tier": tier, "level": 9, "magnitudes": [{"min": str(a), "max": str(b)} for a, b in ends]}
    site_mods = affixes.of_listing({"explicitMods": [
        {"description": "Adds 5 to 9 [Physical|Physical] Damage", "mods": [part("Honed", "P6", (4, 6), (8, 11))]},
        {"description": "60% increased Armour", "mods": [part("A", "P4", (10, 20)), part("B", "P2", (35, 45))]},
        {"description": "35% reduced Requirements", "mods": [part("of C", "S1", (-35, -35))]},
        {"description": "20% more for 4 seconds", "mods": [part("D", "P1", (15, 25))]}, "plain text"],
        "desecratedMods": [{"description": "+5 to Spirit", "mods": [part("E", "P1", (3, 6))]}]})
    check("ranges stand behind their numbers, added up for two modifiers in one line", [affixes.bare_words(m["shown"]) for line, m in site_mods.items() if line] == [
        "Adds 5(4-6) to 9(8-11) Physical Damage", "60%(45-65) increased Armour".replace("%(45-65)", "(45-65)%"), "35% reduced Requirements", "20(15-25)% more for 4 seconds",
        "+5(3-6) to Spirit"] and "\ue000Physical\ue001" in site_mods["Adds 5 to 9 Physical Damage"]["shown"])
    check("and the tiers are kept", [(p["side"], p["tier"]) for p in site_mods["60% increased Armour"]["parts"]] == [("Prefix", 4), ("Prefix", 2)])
    bow = {"rarity": "Rare", "name": "X", "typeLine": "Long Bow", "baseType": "Long Bow", "ilvl": 80, "properties": [
        {"name": "[Bow]", "values": [], "displayMode": 0}, {"name": "[Physical] Damage", "values": [["84-160", 1]], "displayMode": 0},
        {"name": "Lasts {0} Seconds", "values": [["4", 0]], "displayMode": 3}],
        "requirements": [{"name": "Level", "values": [["78", 0]]}, {"name": "[Dexterity|Dex]", "values": [["114", 1]]}],
        "explicitMods": [{"description": "+30 to Dexterity", "flags": {"fractured": True, "forgemarked": True}, "mods": [part("of F", "S1", (28, 30))]},
                         {"description": "+9 to Strength", "flags": {"desecrated": True}, "mods": [part("of G", "S2", (5, 9))]}]}
    written = public_tabs.text_of({"item": bow}, {"Long Bow": "Bows"})
    check("fractured and desecrated modifiers are marked at import", public_tabs.parse(written)["fractured"] == ["+30 to Dexterity"]
          and public_tabs.parse(written)["mods"] == ["+30 to Dexterity", "+9 to Strength"] and "+9 to Strength (desecrated)" in written)
    drawn = affixes.rows(written, affixes.of_listing(bow), folder)
    check("properties and requirements are kept as the site sends them", ("values", ("\ue000Physical\ue001 Damage", [["84-160", 1]])) in drawn
          and ("values", ("Lasts 4 Seconds", [])) in drawn and ("values", ("Requires", [["Level 78", 0], ["114 \ue000Dex\ue001", 1]])) in drawn
          and ("fractured", "+30(28-30) to Dexterity") in drawn and ("desecrated", "+9(5-9) to Strength") in drawn)
    sent = affixes.of_listing(dict(bow, frameTypeId="RunicUnique", mutated=True, flavourText=["One, \r", "two"], grantedSkills=[
        {"name": "Grants Skill", "values": [["Level 18 [Warmth]", 25]]}]))
    told = affixes.rows(written, sent, folder)
    item = public_tabs.parse(written)
    check("a granted skill and the words of a unique are on the card", ("skill", "Grants Skill: \ue000Level 18 Warmth\ue001") in told
          and told[-2:] == [("flavour", "One,"), ("flavour", "two")])
    check("the frame follows the kind of the item, runeforged, and its sign", [
        affixes.look(item, told, sent), affixes.look(item, drawn, affixes.of_listing(bow)), affixes.look(dict(item, title="X, Runeforged Bow"), [], None),
        affixes.look(item, [], {"": {"frame": "Relic", "sign": ""}})]
        == [("Rare", True, "mutated"), ("Rare", False, "desecrated"), ("Rare", True, ""), ("Foil", False, "")])
    data = os.path.join(folder, "pob")
    os.makedirs(os.path.join(data, "Data"))
    line = '["L%d"] = { type = "Prefix", affix = "%s", "+(%d-%d) to maximum Life", statOrder = { 1 }, level = %d, group = "Life", weightKey = { "gloves", "default", }, weightVal = { 1, 0 }, x\n'
    with open(os.path.join(data, "Data", "ModItem.lua"), "w") as f:
        f.writelines(line % row for row in ((1, "Low", 10, 19, 1), (2, "Mid", 60, 69, 24), (3, "Top", 70, 90, 50)))
    guessed = affixes.rows(copied, None, data)
    check("without the site the tier comes from the value, and says so", [(w["name"], w["tier"], w["of"], w["guess"]) for s, w in guessed if s == "affix"] == [("Mid", 2, 3, True)]
          and ("mod", "+66(60-69) to maximum Life") in guessed and ("implicit", "Immune to Curses") in guessed)
    game = ('Item Class: Gloves\nRarity: Rare\nX\nGrim Gloves\n--------\nItem Level: 66\n--------\n{ Prefix Modifier "Top" (Tier: 1) \u2014 Life }\n+80(70-90) to maximum Life')
    told = affixes.rows(game, None, data)
    check("the detailed text of the game is exact", [(w["name"], w["tier"], w["of"], w.get("guess")) for s, w in told if s == "affix"] == [("Top", 1, 3, None)]
          and told[-1] == ("mod", "+80(70-90) to maximum Life"))


    class Site:
        league, calls, asked = "Test", [], []

        def get(self, url, payload=None, policy=None):
            self.calls.append(policy)
            self.asked.append(payload)
            return {"total": 1, "result": ["a"], "id": "q"} if policy == "search" else {"result": [entry]}


    site = Site()
    check("one search and one page for a single listing", public_tabs.listings(site, "Me#1") == ([entry], 1) and site.calls == ["search", "fetch"])
    check("items without a price are asked for too", site.asked[0]["query"]["filters"]["trade_filters"]["filters"]["sale_type"] == {"option": "any"})
    class Big(Site):
        """120 listings, two of each of the levels 1 to 60; a search names 50 at most."""
        def get(self, url, payload=None, policy=None):
            if policy == "fetch":
                return {"result": [{"id": i} for i in url.split("/fetch/")[1].split("?")[0].split(",")]}
            levels = payload["query"]["filters"].get("type_filters", {}).get("filters", {}).get("ilvl", {"min": 0, "max": 100})
            inside = [str(n) for n in range(120) if levels["min"] <= n // 2 + 1 <= levels["max"]]
            return {"total": len(inside), "result": inside[:50], "id": "q"}


    found, total = public_tabs.listings(Big(), "Me#1")
    check("more listings than one search names are all read", total == 120 and sorted(int(e["id"]) for e in found) == list(range(120)))
    shop = __import__("poe2.trade.market", fromlist=["Market"]).Market("Test")
    shop.divine, shop.rate = lambda: 300.0, lambda currency: {"chaos": 15.0, "exalted": 1.0}.get(currency)

    class Pages(Big):
        def get(self, url, payload=None, policy=None):
            self.calls.append(url)
            return super().get(url, payload, policy)

    seen = {str(n): [1000 + n, None] for n in range(100)}
    pages, answers = Pages(), []
    pages.calls = []
    public_tabs.listings(pages, "Me#1", seen=seen, got=lambda page: answers.append([e["id"] for e in page]))
    check("listings not read before come first, then the oldest, each answer handed on",
          sorted(map(int, answers[0] + answers[1])) == list(range(100, 120)) and answers[2][0] == "0" and len(answers) == 12 and len(seen) == 120)
    partial = os.path.join(os.path.dirname(scan_file), "partial.txt")
    ring = lambda name: "Item Class: Rings\nRarity: Rare\n%s\nRuby Ring\n--------\n+5 to Strength" % name
    first = stash_tab.add(partial, [(0, 0, 1, 1, ring("One")), (0, 1, 1, 1, ring("Two"))])
    stash_tab.take_out(partial, (0, 1), "salvaged")
    more = stash_tab.add(partial, [(0, 0, 1, 1, ring("Three")), (1, 0, 1, 1, ring("One")), (2, 0, 1, 1, ring("Two")),
                                   (0, 0, 1, 1, ring("One") + "\n--------\nNote: ~price 1 chaos"), (3, 0, 1, 1, ring("Four"))])
    check("a part of an import adds to a tab and takes nothing away", first == [(0, 0), (0, 1)] and more == [(0, 0), (3, 0)]
          and [row[:2] for row in stash_tab.read_scan(partial)] == [(0, 0), (3, 0)] and "~price 1 chaos" in stash_tab.read_scan(partial)[0][4]
          and stash_tab.gone(partial))
    os.remove(partial)
    public_tabs.save(shop, scan_file, [entry], {"Grim Gloves": "Gloves"}, partial=True)
    public_tabs.save(shop, scan_file, [dict(entry, item=dict(entry["item"], name="Other Fingers"),
                                               listing={"stash": {"name": "19", "x": 0, "y": 0}})], {"Grim Gloves": "Gloves"}, partial=True)
    check("a part of an import makes a tab and adds to it",
          len(stash_tab.read_scan(jobs.tabs(scan_file)["public 19"][0])) == 2)
    os.remove(jobs.tabs(scan_file)["public 19"][0])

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
finding = jobs.Progress(100)
finding.take({"phase": "listing", "done": 40, "total": 277}, now=100)
check("the searches before the reading have a count too", "finding your public items on the trade site: 40 of 277" in finding.words(100))
check("so is one while the public tabs are read", reading.words(now=110) == "reading your public tabs on the trade site: 10 of 63 | waiting for the trade site limit: 0:50 | 0:10 so far")
progress.take({"phase": "pricing", "done": 3, "total": 9, "searches": 4, "cheap": True}, now=99)
check("the progress says when only cheap looking items are left", "you can stop here" in progress.words(now=99))
progress.take({"phase": "limit", "wait": 120}, now=100)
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

    def rate(self, currency):
        return 1.0


class Watched:
    """The database, with nothing in it: only what the details say is noted."""
    load = staticmethod(lambda path: {})
    save = staticmethod(lambda path, data: path == triage.DETAILS and market.seen.append([i["state"] for i in data["items"]]))


events, market = [], Refusing()
kept_store, triage.store = triage.store, Watched
kept_sleep = triage.time.sleep
sales.FILE, history.FILE = (os.path.join(kept_data.name, name) for name in ("no sales", "no history"))
triage.time.sleep = lambda seconds: None
report_file, triage.REPORT = triage.REPORT, os.path.join(tempfile.gettempdir(), "triage_test_report.md")
triage.triage([RING, RING.replace("Dire", "Other")], market=market, progress=events.append)
triage.time.sleep, triage.store = kept_sleep, kept_store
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

        league = jobs.LocalMarket(rates).league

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


sales.FILE, history.FILE = (os.path.join(kept_data.name, name) for name in ("learned sales", "learned history"))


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
store.put(sales.FILE, {"test|1": {"state": "sold", "class": "Rings", "mods": ["+50 to maximum Life"], "got": 45.0, "ended": 900}})
check("what you sold comes first", history.History(Stored(), now=1000).estimate(band("Sold twin", 55))["typical"] == 45.0)
from poe2.items import stash_tab as shown
scored = triage.detail(Stored(), None, dict(weak[0], worth=5.0, grade={"score": 91, "typical": 40.0, "within": 2.3, "parts": [[["+# to maximum life"], 4.0]]}), "SELL", "x", None, 1)
said = "\n".join(text for _, text in shown.details(scored, {}))
check("the value score is shown with its reasons", "91 of 100" in said and "to maximum life: x4" in said and "The searched price counts" in said)
order = lambda grade: triage.promise(Stored(), types.SimpleNamespace(combos={}), history.History(Stored(), now=2000), dict(weak[0], grade=grade), None)
check("what the weights call valuable is searched first", order({"typical": 500.0, "within": 2.0}) > order(None) + 100)
check("a graded item goes by its grade, not by its rarity", order({"typical": 1.5, "within": 2.0}) == 1.5 < order({"typical": 3.0, "within": 2.0}) < order(None))
book = sales.Ledger(Stored())
book.rows = [{"id": "Twin", "state": "sold", "ended": 5000, "title": "x"}, {"id": "Twin", "state": "sold", "ended": 10, "title": "y"}]
kept_prices, sales.estimated = sales.estimated, lambda league: {"Twin": (1000, 8.0)}
check("a sale gets the estimate made before it, not one from after", book.remember_estimates() == 1 and book.rows[0]["guess"] == 8.0 and not book.rows[1].get("guess"))
sales.estimated = kept_prices
book.rows[0]["got"] = 4.0
check("and is compared with what was paid", "1 with an estimate, half of them within x2.0" in book.accuracy() and "50%" in book.accuracy())
verdict = triage.judge(market, weak[0], None, 2.0, False, {"history": "cheap", "typical": 1.0, "low": 1.0, "matches": None, "how": "x"})
check("a predicted cheap item is never advised to be destroyed", verdict[0] == "KEEP" and "not searched" in verdict[1])
# prices found for this item, or taken over from another one


class Found(Stored):
    def __init__(self, price):
        self.price = price

    def gear(self, item):
        return self.price

    def rate(self, name):
        return {"exalted": 1.0, "chaos": 15.0, "divine": 300.0}.get(name)

    divine = lambda self: 300.0
    ninja = lambda self: {}


one = lambda value, matches=2966, **more: dict({"typical": value, "low": value, "matches": matches, "how": "x"}, **more)
plain = band("Plain", 10)
bare_base = dict(plain, rarity="Normal", mods=[], note="", ilvl=60, text="Rarity: Normal\nUtility Belt", **{"class": "Belts"})
check("a plain base is not left to look at by hand, one with an enchantment is", triage.judge(Found(None), bare_base, None, 2.0, True)[0] != "CHECK"
      and triage.judge(Found(None), dict(bare_base, text="Allocates Warding Potions (enchant)", **{"class": "Amulets"}), None, 2.0, True)[0] == "CHECK")
check("tablets of a tab are priced, flasks only when asked for", triage.worth_pricing(dict(plain, **{"class": "Tablet"})) and not triage.worth_pricing(dict(plain, **{"class": "Life Flasks"})))
check("prices of few listings from before the cheap quarter are not used again", [history.sound(row) for row in (
    {"price": {"matches": 12}}, {"price": {"matches": 12}, "by": "x"}, {"price": {"matches": 200}}, {"price": {"matches": None}})] == [False, True, True, True])
says = lambda price, note="": triage.judge(Found(price), dict(plain, note=note, ilvl=60), None, 2.0, True)[0]
check("a cheap item is destroyed on its own price", says(one(1.0)) == "DISENCHANT")
borrowed = triage.judge(Found(None), dict(plain, note="", ilvl=60), None, 2.0, True, one(1.0, history="same"))
check("but never on the price of another item", borrowed[0] == "KEEP" and borrowed[2] == 1.0)
check("nor when the user asks much more for it", says(one(1.0), "~b/o 6 chaos") == "CHECK" and says(one(1.0), "~b/o 1 exalted") == "DISENCHANT")
check("few listings that differ a lot are no sure price", says(one(22.0, 4, high=900.0)) == "CHECK" and says(one(22.0, 4, high=60.0)) == "SELL"
      and says(one(22.0, 400, high=900.0)) == "SELL")


# the sales that the trade site lists
from poe2.items import public_tabs, sold, stash, stash_tab
with tempfile.TemporaryDirectory() as folder:
    kept_file, sales.FILE = sales.FILE, os.path.join(folder, "sales.json")
    base, tab_file = os.path.join(folder, "open.txt"), os.path.join(folder, "tabs", "public 1.txt")
    os.makedirs(os.path.dirname(tab_file))
    here = jobs.LocalMarket({}).league
    made = lambda name, life=30: {"name": name, "typeLine": "Ruby Ring", "baseType": "Ruby Ring", "rarity": "Rare", "ilvl": 80, "frameType": 2, "properties": [],
                                  "explicitMods": [{"description": "+%d to maximum Life" % life}], "league": here}
    orb = {"typeLine": "Regal Orb", "baseType": "Regal Orb", "frameType": 5, "stackSize": 3, "properties": []}
    text = lambda item, price=None: public_tabs.text_of({"item": item, "listing": {"price": price}}, {"Ruby Ring": "Rings"})
    asked = {"type": "~price", "amount": 5, "currency": "chaos"}
    with open(tab_file, "w", encoding="utf-8") as f:
        f.write("===== public 0,0 1x1 =====\n%s\n===== public 0,1 1x1 =====\n%s\n===== public 0,2 1x1 =====\n%s\n" % (
            text(made("One"), asked), text(made("Two"), asked), text(orb)))
    store.save(os.path.join(folder, "tabs", "public 1"), {"items": [{"text": text(made("One")), "worth": 60.0}]})
    store.save(stash_tab.left_file(base), {"items": [{"title": "Three", "text": text(made("Three"), asked), "tab": "public 1", "asked": 75.0, "time": 0}]})
    sale = lambda name, item, amount=4, unit="chaos", when="2026-12-28T10:00:00Z": {"item_id": name, "time": when, "price": {"amount": amount, "currency": unit}, "item": item}
    answer = {"result": [sale("1", made("One")), sale("3", made("Three")), sale("4", orb), sale("5", made("Five"), 1, "strange-orb"),
                         sale("6", dict(made("Six"), league="Another")), {"item_id": "7"}]}
    rates_ = {"divine": 300.0, "chaos": 15.0}
    # as older versions wrote it: without item level and modifiers
    store.put(sales.FILE, {here + "|1": {"id": "x", "title": "One, Ruby Ring", "class": "Rings", "state": "listed", "asked": 75.0, "guess": None, "since": 0, "seen": 0},
                             here + "|2": {"id": "y", "title": "Old, Bow", "class": "Bows", "state": "withdrawn", "asked": None, "since": 0, "seen": 0, "ended": 1}})
    first = sold.record(base, rates_, answer, {"Ruby Ring": "Rings"})
    whole = next(r for r in sales.Ledger(jobs.LocalMarket(rates_)).rows if r.get("sale"))
    check("a sale keeps the whole item and its modifiers one by one", whole["item"] and whole["text"] and [a["line"].startswith("+30") for a in whole["affixes"]] == [True])
    listed = dict(whole["item"], explicitMods=[{"description": mod, "mods": [{"tier": "P3", "name": "Kept", "level": 30, "magnitudes": []}]} for mod in whole["mods"]])
    sales.keep_items(jobs.LocalMarket(rates_).league, sales.FILE, {whole["text"]: listed})
    ledger = sales.Ledger(jobs.LocalMarket(rates_))
    next(r for r in ledger.rows if r.get("sale") == whole["sale"])["seen"] += 1
    ledger.save()
    tiers = next(r for r in sales.Ledger(jobs.LocalMarket(rates_)).rows if r.get("sale") == whole["sale"])["affixes"][0]["parts"]
    check("with the side and tier of its listing", tiers and (tiers[0]["side"], tiers[0]["tier"], tiers[0]["name"]) == ("Prefix", 3, "Kept"))
    check("a listing of an older version is closed, not doubled", len([r for r in sales.Ledger(jobs.LocalMarket(rates_)).rows if r["title"] == "One, Ruby Ring"]) == 1)
    rows = {r["title"]: r for r in sales.Ledger(jobs.LocalMarket(rates_)).rows}
    check("sales are recorded once, others are counted as unknown", first["new"] == ["One, Ruby Ring", "Three, Ruby Ring", "Regal Orb"] and first["unknown"] == 2)
    check("with the real price, what was asked and the estimate", [rows["One, Ruby Ring"][k] for k in ("got", "asked", "guess")] == [60.0, 75.0, 60.0])
    check("and the day it was sold", rows["One, Ruby Ring"]["ended"] == sold.moment("2026-12-28T10:00:00Z") == 1798452000)
    check("what was sold leaves its tab, another stack of an orb does not", [r[4].split("\n")[2] for r in stash_tab.read_scan(tab_file)] == ["Two", "Regal Orb"])
    check("and the list of what to settle", store.load(stash_tab.left_file(base))["items"] == [])
    check("the same answer again changes nothing", sold.record(base, rates_, answer, {"Ruby Ring": "Rings"})["new"] == [])
    sales.Ledger(jobs.LocalMarket(rates_)).mark(text(made("Two")), "sold", "5 chaos")
    sold.record(base, rates_, {"result": [sale("2", made("Two"), 3, when=time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()))]}, {"Ruby Ring": "Rings"})
    twice = [r["got"] for r in sales.Ledger(jobs.LocalMarket(rates_)).rows if r["title"].startswith("Two")]
    check("a sale marked by hand gets the real price, not a second row", twice == [45.0])
    # what left the public tabs without a sale was taken back
    entry = lambda item: {"title": item, "text": text(made(item), asked), "tab": "public 1", "asked": 75.0, "time": 1000000}
    stack = dict(entry("Orb"), text=text(dict(orb, stackSize=7)))
    file, names = stash_tab.left_file(base), {"Ruby Ring": "Rings"}
    store.save(file, {"items": [entry("Mine"), stack]})
    read = lambda minutes, *found: sold.record(base, rates_, {"result": list(found)}, names, now=1000000 + 60 * minutes)["back"]
    check("one reading, or two at once, do not decide", [read(5), read(30), read(31)] == [[], [], []])
    check("a sale that cannot be read decides nothing", read(60, {"item_id": "9"}) == [])
    check("the second reading without a sale does, but not for currency", read(61) == ["Mine"] and [e["title"] for e in stash.unsettled(base)] == ["Orb"])
    newest = lambda name: [r for r in sales.Ledger(jobs.LocalMarket(rates_)).rows if r["title"].startswith(name)]
    check("it is recorded as not sold, and shown to be corrected", newest("Mine")[0]["state"] == "withdrawn" and [r["do"] for r in stash.to_do(base)][:2] == ["sold?", "withdrawn"])
    stash.settle(base, stash.withdrawn(base)[0], True, "4 chaos", rates_)
    check("a direct trade replaces it", [(r["state"], r["got"]) for r in newest("Mine")] == [("sold", 60.0)] and not stash.withdrawn(base))
    store.save(file, {"items": [entry("Late")]})
    read(30), read(60)
    read(90, sale("8", made("Late"), when=time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(1000000 + 600))))
    check("so does a sale that the site lists late", [(r["state"], r["got"]) for r in newest("Late")] == [("sold", 60.0)] and not stash.withdrawn(base))
    sales.FILE = kept_file

# the price models only choose the order
from poe2.items import estimates
from poe2.trade import market as market_module
HELD = estimates.HOME, estimates.MODELS, estimates.READY, estimates.ask
kinds = [triage.parse(t) for t in (RING, RING.replace("Dire", "Cheap"), RING.replace("Item Class: Rings", "Item Class: Bows"), RING.replace("Rare", "Unique"))]
with tempfile.TemporaryDirectory() as folder:
    estimates.READY = os.path.join(folder, "ready.json")
    calls = []
    estimates.ask = lambda texts: calls.append(texts) or [400.0 if "Dire" in t else 10.0 for t in texts]
    check("without the models nothing is asked", estimates.of(kinds, "L") == ({}, None) and not calls)
    with open(estimates.READY, "w") as f:
        json.dump({"league": "L", "commit": estimates.COMMIT, "release": "v1", "time": 0}, f)
    check("they are asked about rares, not about weapons and uniques", estimates.of(kinds, "L") == ({0: 400.0, 1: 10.0}, None) and len(calls[0]) == 2)
    check("models of another league are not used", estimates.of(kinds, "Next") == ({}, None))

    class Order(jobs.Market):
        def __init__(self):
            super().__init__("L")
            self.asked = []

        def ninja(self):
            return {}

        def divine(self):
            return 300.0

        def get(self, *_, **__):
            raise market_module.MarketError("a test sends nothing")

        def gear(self, item):
            self.asked.append(item["title"])
            waiting.append([(i["title"], i["state"], i["likely"], i["worth"]) for i in store.load(triage.DETAILS)["items"]])
            return {"matches": 9, "how": "x", "low": 1.0, "typical": 1.0}

    saves, waiting = (triage.DETAILS, triage.REPORT, history.FILE, sales.FILE), []
    triage.DETAILS, triage.REPORT, sales.FILE = (os.path.join(folder, n) for n in ("details.json", "report.md", "sales.json"))
    history.FILE = os.path.join(folder, "history.json")
    site = Order()
    triage.triage([kinds[1]["text"], kinds[0]["text"]], market=site, progress=lambda event: None, reuse=False)
    check("the item that looks valuable is searched first", [t[:4] for t in site.asked] == ["Dire", "Chea"])
    check("the other one says probably cheap meanwhile, without a price", waiting[0][0][1:] == ("waiting", "cheap", None) and waiting[0][1][2] is None)
    check("and no longer once it is priced", [i["likely"] for i in store.load(triage.DETAILS)["items"]] == [None, None])

    def broken(texts):
        raise estimates.EstimateError("no answer")

    estimates.ask, site = broken, Order()
    said = triage.triage([kinds[1]["text"]], market=site, reuse=False)
    check("models that fail do not stop the pricing", len(site.asked) == 1 and "did not answer: no answer" in said)
    triage.DETAILS, triage.REPORT, history.FILE, sales.FILE = saves
files = [{"name": "my-league__super_models__ring_xgb_model.pkl", "browser_download_url": "u", "digest": "sha256:ab"},
         {"name": "my-league__super_models__ring_scoring.json", "browser_download_url": "u"}, {"name": "old__super_models__ring_xgb_model.pkl", "browser_download_url": "u"}]
check("only the price models of the league are downloaded", estimates.wanted({"assets": files}, "My League") == [("ring_xgb_model.pkl", "u", "ab")])
estimates.HOME, estimates.MODELS, estimates.READY, estimates.ask = HELD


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

# nothing of this project may send input to the game, but for the one Ctrl+C that the user allowed for each Alt+E (AGENTS.md)
import glob, re
SENDS = re.compile(r"SetCursorPos|keybd_event|mouse_event|SendInput|SendKeys|pyautogui|pynput")
sources = {os.path.relpath(path, config.ROOT).replace(os.sep, "/"): open(path, encoding="utf-8").read() for path in glob.glob(os.path.join(config.ROOT, "poe2", "**", "*.py"), recursive=True)
           if not path.endswith("pob_engine.py")}  # there: names PoB's own stubs
over = sources.pop("poe2/app/overlay.py")
check("no script moves the mouse or presses keys", not [name for name, text in sources.items() if SENDS.search(text)])
allowed = over[over.index("def copy():"):over.index("def game():")]
check("but for one Ctrl+C", SENDS.findall(over) == ["keybd_event"] and SENDS.search(allowed) and "keys, up = (0x11, 0x43), 2" in allowed)
check("which only Alt+E asks for, in one place", [(name, text.count("overlay.copy")) for name, text in sources.items() if "overlay.copy" in text] == [("poe2/app/stash_work.py", 1)]
      and "overlay.copy()" in sources["poe2/app/stash_work.py"].split("def look(self)")[1].split("    def ")[0] and not [name for name, text in sources.items() if "overlay import" in text])

print("%d failure(s)" % len(failures))
sys.exit(1 if failures else 0)
