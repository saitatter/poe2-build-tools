"""The picture of a stash tab with the prices on its items. Needs Pillow."""
import json, os, re

from PIL import Image, ImageDraw, ImageFont

from poe2.items import stash_grid
from poe2.items.stash_tab import listed_price, money, unsure

BACK, TEXT, MUTED = "#121316", "#e4e4e4", "#8d929c"
COLOURS = {"CRAFT": "#c58bff", "SELL": "#7fd97f", "EQUIP": "#5fb8ff", "CHECK": "#ffb454", "BASE": "#9fb4c8", "KEEP": "#8d929c",
           "SALVAGE": "#a8806a", "DISENCHANT": "#a8806a", None: "#8d929c"}
RARITY = {"Unique": "#d9803c", "Rare": "#f2e36b", "Magic": "#8a8aff", "Normal": "#d8d8d8", "Currency": "#c9b88a"}
ITEM_BACK, ITEM_EDGE = "#0e0e2a", "#3a3550"  # behind an item, as in the game
PRICE = re.compile(r"(\d[\d.]*) (ex|chaos|div)\b(?! damage| Resist)")  # a price written in words, not a modifier


def empty_stash(grid):
    """A stash tab as the game draws it, for a tab that has no picture of its own: empty places in a golden frame."""
    x, y, cell, columns, rows = grid
    wide, high = round(2 * x + cell * columns), round(2 * y + cell * rows)
    drawn = Image.new("RGB", (wide, high), "#171310")
    pen = ImageDraw.Draw(drawn)
    pen.rectangle((1, 1, wide - 2, high - 2), outline="#6e5530", width=3)
    pen.rectangle((x - 4, y - 4, wide - x + 3, high - y + 3), outline="#3f311c", width=2)
    for row in range(rows):
        for column in range(columns):
            left, top = x + column * cell, y + row * cell
            pen.rectangle((left, top, left + cell, top + cell), fill="#0b0a0c", outline="#2b231b")
            middle, down, arm = left + cell / 2, top + cell / 2, cell * 0.2
            for across, along in ((0, -1), (1, 0), (0, 1), (-1, 0)):  # the faint ornament of an empty place
                pen.ellipse((middle + across * arm - arm * 0.8, down + along * arm - arm * 0.8, middle + across * arm + arm * 0.8,
                             down + along * arm + arm * 0.8), outline="#17141a")
            pen.ellipse((middle - arm * 0.5, down - arm * 0.5, middle + arm * 0.5, down + arm * 0.5), fill="#0b0a0c", outline="#1b171d")
    return drawn


def tab_picture(path, items, image=None):
    """(picture, (x, y, cell, columns, rows)). image: a full screenshot of the game given by hand"""
    beside = stash_grid.picture_beside(path)
    if image:
        full = Image.open(image).convert("RGB")
        return full, stash_grid.tab_grid(full)
    if os.path.exists(beside):
        with Image.open(beside) as saved:
            grid = saved.info.get("grid")
            if grid:
                return saved.convert("RGB"), stash_grid.parse_grid(grid)
    size = 24 if any(r + h > 12 or c + w > 12 for r, c, h, w in (i["cell"] for i in items)) else 12
    cell = 840 / size
    grid = (12, 12, cell, size, size)
    drawn = empty_stash(grid)
    pen = ImageDraw.Draw(drawn)
    pictures = os.path.splitext(path)[0] + ".icons.json"  # of a tab from the trade site: the game's picture of each item
    known = {}
    if os.path.exists(pictures):
        with open(pictures, encoding="utf-8") as f:
            known = json.load(f)
    for item in items:
        box = box_of(item, grid)
        pen.rectangle(box, fill=ITEM_BACK, outline=ITEM_EDGE)
        name = known.get("%d,%d" % tuple(item["cell"][:2]))
        if name:
            try:
                with Image.open(os.path.join(os.path.dirname(path), name)) as art:
                    small = art.convert("RGBA")
                small.thumbnail((box[2] - box[0], box[3] - box[1]), Image.LANCZOS)
                drawn.paste(small, ((box[0] + box[2] - small.width) // 2, (box[1] + box[3] - small.height) // 2), small)
                continue
            except OSError:
                pass  # the name instead
        for n, word in enumerate((item["title"].split(", ")[0]).split()[:3]):
            pen.text((box[0] + 4, box[1] + 3 + 12 * n), word[:int((box[2] - box[0]) / 6)], fill=RARITY.get(item["rarity"], TEXT), font=font(10))
    return drawn, grid


def font(size, bold=False):
    try:
        return ImageFont.truetype("arialbd.ttf" if bold else "arial.ttf", size)
    except OSError:
        return ImageFont.load_default()


def box_of(item, grid, scale=1.0, at=(0, 0)):
    x, y, cell = grid[:3]
    row, column, height, width = item["cell"]
    return tuple(round(v) for v in (at[0] + (x + cell * column) * scale + 1, at[1] + (y + cell * row) * scale + 1,
                                    at[0] + (x + cell * (column + width)) * scale - 1, at[1] + (y + cell * (row + height)) * scale - 1))


def badge(item, rates):
    """The words on an item: [(text, colour)]. A question mark after a price: the listings differ a lot or are few."""
    price = money(item["worth"], rates, True) + ("?" if unsure(item) else "")
    mark, state = (item.get("mark") or {}).get("state"), item.get("state", "done")
    if mark == "sold":
        got = item["mark"].get("got")
        return [("SOLD " + money(got, rates, True) if got else "SOLD", COLOURS["SELL"])]
    if state != "done" and item["worth"] is None and not item["unidentified"]:
        waiting = [({"working": "pricing", "failed": "failed"}.get(state, "cheap?" if item.get("likely") == "cheap" else "waiting"), "#ffffff" if state == "working" else COLOURS["CHECK"])]
        asked = listed_price(item)  # known before anything is searched
        # one line is enough while it waits: two would hide a small item
        return [("listed " + money(asked, rates, True), COLOURS["EQUIP"])] if asked and state == "waiting" else waiting
    if item["worth"] is None:  # why there is no price, not a bare question mark
        price = {"SALVAGE": "salvage", "DISENCHANT": "disench.", "BASE": "base"}.get(item["verdict"], "no price")
    lines = [("identify", COLOURS["CHECK"])] if item["unidentified"] else [(price, "#ffffff" if item["worth"] else COLOURS["CHECK"])]
    craft = item["craft"] or {}
    asked = listed_price(item)
    if asked or mark == "listed":
        lines.append(("listed " + money(asked, rates, True) if asked else "listed", COLOURS["EQUIP"]))
    if item.get("uses"):
        best = max(item["uses"], key=lambda u: (u["warning"], u["value"] or 0))
        lines.append((best["tag"], COLOURS["CHECK"]))
    if craft.get("net") is not None:
        lines.append(("craft +" + money(craft["net"], rates, True), COLOURS["CRAFT"]))
    return lines


def with_icon(text, icons):
    """(words before the icon, orb, words after) for a price on an item: the icon stands for the name of the orb."""
    found = PRICE.search(text)
    if not found or found.group(2) not in icons:
        return None
    return text[:found.end(1)], found.group(2), text[found.end():]


def words_picture(parts, icons, letters):
    """A see-through picture of one line, [(text, colour)], with icons instead of the names of the orbs: for places that
    can hold a picture but not pictures between words."""
    side = letters.getbbox("Ag")[3]
    pieces = []  # (text or orb, colour, width)
    for text, colour in parts:
        done = 0
        for found in PRICE.finditer(text):
            if found.group(2) in icons:
                before = text[done:found.end(1)]
                pieces += [(before, colour, letters.getlength(before)), (found.group(2), None, side + 3)]
                done = found.end()
        pieces.append((text[done:], colour, letters.getlength(text[done:])))
    picture = Image.new("RGBA", (max(1, int(sum(p[2] for p in pieces)) + 2), side + 5), (0, 0, 0, 0))
    pen, x = ImageDraw.Draw(picture), 0
    for what, colour, width in pieces:
        if colour is None:
            small = icons[what].resize((side, side), Image.LANCZOS)
            picture.paste(small, (round(x) + 3, 2), small)
        else:
            pen.text((x, picture.height / 2), what, fill=colour, font=letters, anchor="lm")
        x += width
    return picture


def paint(picture, grid, items, rates, size, shown=lambda item: True, marked=None, empty=(), icons=()):
    """(picture of this size with the prices on it, scale, place of the tab in it)"""
    scale = min(size[0] / picture.width, size[1] / picture.height)
    fitted = picture.resize((max(1, round(picture.width * scale)), max(1, round(picture.height * scale))), Image.LANCZOS)
    at = (size[0] - fitted.width) // 2, (size[1] - fitted.height) // 2
    view = Image.new("RGB", size, BACK)
    view.paste(fitted, at)
    pen = ImageDraw.Draw(view, "RGBA")
    letters = font(max(9, min(15, round(grid[2] * scale * 0.2)), round(grid[2] * scale * 0.17)), True)
    for cell in empty:  # the places of the items that left
        pen.rectangle(box_of({"cell": cell}, grid, scale, at), fill=(14, 15, 18, 255))
    for item in items:
        left, top, right, bottom = box = box_of(item, grid, scale, at)
        if not shown(item):
            pen.rectangle(box, fill=(12, 13, 16, 200))
            continue
        working = item.get("state") == "working"
        pen.rectangle(box, outline="#ffffff" if working else COLOURS.get(item["verdict"], MUTED), width=4 if item is marked or working else 2)
        for number, (text, colour) in enumerate(reversed(badge(item, rates))):
            high = letters.getbbox("Ag")[3] + 3
            def wide(some):  # with the icon in the place of the orb's name
                parts = with_icon(some, icons) if icons else None
                return letters.getlength(parts[0]) + high + letters.getlength(parts[2]) if parts else letters.getlength(some)
            if wide(text) > right - left - 4 and text.startswith(("listed ", "SOLD ")):
                text = text.split(" ", 1)[1]  # the colour still says which it is
            while text and wide(text) > right - left - 4 and " " in text:
                text = text.rsplit(" ", 1)[0] if text.startswith("identify") else text.replace(" ", "", 1)
            if right - left < 8:
                break
            pen.rectangle((left + 2, bottom - high * (number + 1) - 1, right - 2, bottom - high * number - 2), fill=(0, 0, 0, 190))
            middle = bottom - high * (number + 0.5) - 1
            split = with_icon(text, icons) if icons else None
            if not split:
                pen.text(((left + right) / 2, middle), text, fill=colour, font=letters, anchor="mm")
                continue
            before, orb, after = split
            side = letters.getbbox("Ag")[3]
            x = (left + right - letters.getlength(before) - side - 3 - letters.getlength(after)) / 2
            pen.text((x, middle), before, fill=colour, font=letters, anchor="lm")
            x += letters.getlength(before) + 3
            small = icons[orb].resize((side, side), Image.LANCZOS)
            view.paste(small, (round(x), round(middle - side / 2)), small)
            pen.text((x + side, middle), after, fill=colour, font=letters, anchor="lm")
    return view, scale, at


def item_at(items, grid, scale, at, x, y):
    for item in items:
        left, top, right, bottom = box_of(item, grid, scale, at)
        if left <= x <= right and top <= y <= bottom:
            return item
    return None
