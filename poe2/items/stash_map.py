"""The last scanned stash tab in a window: the price on every item, and everything known about the one under the mouse.

Usage: python -m poe2.items.stash_map [data/stash_open.txt] [--image SCREENSHOT]        (or stash-map.bat)
No AI agent is needed, and nothing is sent to the game. Collect a tab: you press PrintScreen once with the stash open (for the picture)
and Ctrl+C on each item; this window only reads the clipboard and where the mouse is. Price items asks the trade site slowly and fills
in one item after the other, Import character refreshes the build, Settings edits config.json.

Hover: details of the item. Click: keep them on screen, click again to let go. With an item kept you can plan crafting for it and
mark it as listed, sold or withdrawn; rules are learned from what really sold (python -m poe2.trade.sales rules).
"""
import argparse, json, os, re, subprocess, sys, tempfile, time

from PIL import Image, ImageDraw, ImageFont

from poe2.core import config
from poe2.items import stash_dialogs, stash_hand, stash_jobs
from poe2.items.items import is_item, parse
from poe2.items.triage import DETAILS

TITLE = "Stash prices"
OPEN = os.path.join(config.ROOT, "data", "stash_open.txt")
BACK, PANEL, FIELD, TEXT, MUTED, GOLD = "#121316", "#1c1e23", "#2a2d34", "#e4e4e4", "#8d929c", "#d9a441"
COLOURS = {"CRAFT": "#c58bff", "SELL": "#7fd97f", "EQUIP": "#5fb8ff", "CHECK": "#ffb454", "BASE": "#9fb4c8", "KEEP": "#8d929c",
           "SALVAGE": "#a8806a", "DISENCHANT": "#a8806a", None: "#8d929c"}
RARITY = {"Unique": "#d9803c", "Rare": "#f2e36b", "Magic": "#8a8aff", "Normal": "#d8d8d8", "Currency": "#c9b88a"}
GROUPS = (("All", None), ("Craft first", ("CRAFT",)), ("Sell", ("SELL",)), ("Not known yet", ("CHECK", "BASE", None)),
          ("For you", ("EQUIP",)), ("Salvage", ("SALVAGE",)), ("Disenchant", ("DISENCHANT",)), ("Little value", ("KEEP",)), ("Not done", ()))
SAYS = {"CRAFT": "CRAFT FIRST, THEN SELL", "SELL": "SELL AS IT IS", "EQUIP": "BETTER THAN WHAT YOU WEAR", "CHECK": "CHECK BY HAND",
        "BASE": "CRAFTING BASE", "KEEP": "LITTLE VALUE", "SALVAGE": "SALVAGE", "DISENCHANT": "DISENCHANT", None: "NOT PRICED YET"}


# -- what is known
def read_scan(path):
    """[(row, column, height, width, text)] of a scan file."""
    with open(path, encoding="utf-8-sig") as f:
        parts = re.split(r"^===== (?!gone)\S+ (\d+),(\d+)(?: (\d+)x(\d+))? =====$", f.read().replace("\r\n", "\n"), flags=re.M)
    rows = zip(parts[1::5], parts[2::5], parts[3::5], parts[4::5], parts[5::5])
    return [(int(r), int(c), int(h or 1), int(w or 1), text.split("\n=====")[0].strip()) for r, c, h, w, text in rows if is_item(text.strip())]


def load(path, details=DETAILS):
    """(items, {"divine", "chaos"}, notes). An item is what triage saved for the same text, with its "cell" and "state"."""
    known, saved = {}, {}
    if os.path.exists(details):
        with open(details, encoding="utf-8") as f:
            saved = json.load(f)
        known = {item["text"].strip(): item for item in saved["items"]}
    found = []
    for row, column, height, width, text in read_scan(path) if os.path.exists(path) else []:
        item = known.get(text)
        if item is None:
            plain = parse(text)
            item = dict({k: plain[k] for k in ("text", "title", "class", "rarity", "ilvl", "corrupted", "unidentified")},
                        verdict=None, why="", worth=None, price=None, craft=None, listed=None, closest=[])
        found.append(dict(item, cell=(row, column, height, width), state=item.get("state") or ("done" if item["verdict"] else "waiting")))
    notes = []
    if saved.get("problem"):
        notes.append("prices stopped: " + saved["problem"])
    if saved.get("left"):
        notes.append("%d items not priced yet" % saved["left"])
    return found, saved.get("rates", {}), notes


def tab_picture(path, items, image=None):
    """(picture, (x, y, cell, columns, rows)). image: a full screenshot of the game given by hand"""
    from poe2.items import stash_grid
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
    drawn = Image.new("RGB", (864, 864), BACK)
    pen = ImageDraw.Draw(drawn)
    for n in range(size + 1):
        pen.line((12 + n * cell, 12, 12 + n * cell, 852), fill="#24262c")
        pen.line((12, 12 + n * cell, 852, 12 + n * cell), fill="#24262c")
    for item in items:
        box = box_of(item, grid)
        pen.rectangle(box, fill=FIELD)
        for n, word in enumerate((item["title"].split(", ")[0]).split()[:3]):
            pen.text((box[0] + 4, box[1] + 3 + 12 * n), word[:int((box[2] - box[0]) / 6)], fill=RARITY.get(item["rarity"], TEXT), font=font(10))
    return drawn, grid


# -- the picture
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


def money(value, rates, short=False):
    divine, chaos = rates.get("divine"), rates.get("chaos")
    if value is None:
        return "?"
    if divine and value >= 0.95 * divine:
        return "%.1f div" % (value / divine)
    number = lambda some: ("%.1f" % some).replace(".0", "") if some < 10 else "%.0f" % some
    if chaos and value >= 0.95 * chaos:  # asked in the orb a buyer would be asked for
        return "%s chaos" % number(value / chaos) + ("" if short else " (%.0f ex)" % value)
    return number(value) + " ex"


def unsure(item):
    """Whether the asking prices say little: few listings, or some that are far cheaper."""
    price = item["price"] or {}
    return bool(item["worth"] and price.get("matches") and (price["matches"] < 20 or price.get("low") and item["worth"] > 4 * price["low"]))


def badge(item, rates):
    """The words on an item: [(text, colour)]. A question mark after a price: the listings differ a lot or are few."""
    price = money(item["worth"], rates, True) + ("?" if unsure(item) else "")
    mark, state = (item.get("mark") or {}).get("state"), item.get("state", "done")
    if mark == "sold":
        return [("SOLD", COLOURS["SELL"])]
    if state != "done" and item["worth"] is None and not item["unidentified"]:
        return [({"working": "pricing", "failed": "failed"}.get(state, "waiting"), "#ffffff" if state == "working" else COLOURS["CHECK"])]
    if item["worth"] is None:  # why there is no price, not a bare question mark
        price = {"SALVAGE": "salvage", "DISENCHANT": "disench.", "BASE": "base"}.get(item["verdict"], "no price")
    lines = [("identify", COLOURS["CHECK"])] if item["unidentified"] else [(price, "#ffffff" if item["worth"] else COLOURS["CHECK"])]
    craft = item["craft"] or {}
    if mark == "listed":
        lines.append(("listed", COLOURS["EQUIP"]))
    if item.get("uses"):
        best = max(item["uses"], key=lambda u: (u["warning"], u["value"] or 0))
        lines.append((best["tag"], COLOURS["CHECK"]))
    if craft.get("net") is not None:
        lines.append(("craft +" + money(craft["net"], rates, True), COLOURS["CRAFT"]))
    return lines


def paint(picture, grid, items, rates, size, shown=lambda item: True, marked=None, empty=()):
    """(picture of this size with the prices on it, scale, place of the tab in it)"""
    scale = min(size[0] / picture.width, size[1] / picture.height)
    fitted = picture.resize((max(1, round(picture.width * scale)), max(1, round(picture.height * scale))), Image.LANCZOS)
    at = (size[0] - fitted.width) // 2, (size[1] - fitted.height) // 2
    view = Image.new("RGB", size, BACK)
    view.paste(fitted, at)
    pen = ImageDraw.Draw(view, "RGBA")
    letters = font(max(9, min(15, round(grid[2] * scale * 0.2))), True)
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
            while text and letters.getlength(text) > right - left - 4 and " " in text:
                text = text.rsplit(" ", 1)[0] if text.startswith("identify") else text.replace(" ", "", 1)
            if right - left < 8:
                break
            pen.rectangle((left + 2, bottom - high * (number + 1) - 1, right - 2, bottom - high * number - 2), fill=(0, 0, 0, 190))
            pen.text(((left + right) / 2, bottom - high * (number + 0.5) - 1), text, fill=colour, font=letters, anchor="mm")
    return view, scale, at


def item_at(items, grid, scale, at, x, y):
    for item in items:
        left, top, right, bottom = box_of(item, grid, scale, at)
        if left <= x <= right and top <= y <= bottom:
            return item
    return None


# -- the details
def details(item, rates):
    """[(style, text)] about one item. Styles: title, head, big, plain, good, bad, quiet"""
    cost = lambda value: money(value, rates)
    out = [("title", item["title"]), ("quiet", " | ".join(filter(None, [item["rarity"], item["class"], "item level %d" % item["ilvl"] if item["ilvl"] else "",
                                                                       "corrupted" if item["corrupted"] else ""]))),
           ("big", SAYS[item["verdict"]])]
    state, mark, learned = item.get("state", "done"), item.get("mark"), item.get("learned") or {}
    if state != "done":
        out.append(("bad", {"working": "Being priced now.", "failed": "Pricing failed; press Price items to try again."}.get(state, "Waiting to be priced.")))
    if mark:
        value = mark.get("got") if mark["state"] == "sold" else mark.get("asked")
        out.append(("good", "Marked %s%s" % (mark["state"], " for " + cost(value) if value and mark["state"] != "withdrawn" else "")))
    price, worth, craft = item["price"] or {}, item["worth"], item["craft"]
    out.append(("head", "PRICE"))
    if worth is not None:
        out.append(("good", "Ask about " + cost(worth)))
        if price.get("history"):
            out.append(("quiet", "Not searched now: " + price["how"]))
        elif price.get("matches"):
            out.append(("plain", "Cheapest similar: %s | %s listings" % (cost(price.get("low")), price["matches"])))
            out.append(("quiet", "Compared by: " + price["how"]))
            if price["matches"] < 20:
                out.append(("bad", "Few listings: this price is uncertain."))
            if price.get("low") and worth > 4 * price["low"]:
                out.append(("bad", "The asking prices are far apart: lower it step by step if it does not sell."))
        if item["listed"] and item["listed"] > 1.5 * worth:
            out.append(("bad", "You list it for %s: probably too much." % cost(item["listed"])))
        elif item["listed"] and item["listed"] < 0.7 * worth:
            out.append(("bad", "You list it for %s: probably too little." % cost(item["listed"])))
    else:
        out.append(("bad", "Identify it first." if item["unidentified"] else "No price known. Do not destroy it before checking."))

    if learned.get("says"):
        out.append(("head", "YOUR SALES SAY"))
        if learned.get("price"):
            out.append(("good", "Ask about %s instead" % cost(learned["price"])))
        out += [("quiet", line) for line in learned["says"]]
    if item.get("uses"):
        out.append(("head", "OTHER USES"))
        out += [("bad" if use["warning"] else "good" if use["value"] else "plain", use["says"]) for use in item["uses"]]
    out.append(("head", "CRAFTING FOR PROFIT"))
    if craft and craft.get("steps"):
        out.append(("good", "About +%s on average, for ~%s of materials" % (cost(craft["net"]), cost(craft["cost"]))))
        out.append(("plain", "Profit in %.0f%% of the tries, worth less than now in %.0f%%." % (craft["better"] * 100, craft["worse"] * 100)))
        for number, step in enumerate(craft["steps"], 1):
            stop = "" if step["stop"] is None else "\n    only while it would list for less than " + cost(step["stop"])
            out.append(("plain", "%d. %s (~%s)%s" % (number, step["name"], cost(step["cost"]), stop)))
        out += [("quiet", "%.0f%%: %s (%s)" % (hit["chance"] * 100, hit["name"], hit["needs"])) for hit in craft["hits"]]
        out.append(("quiet", "An average from community odds, not a promise. Copy the item and plan again after every step."))
    elif craft is None:
        out.append(("bad", "Not tried."))
    elif craft["says"] == "no":
        out.append(("plain", "Not worth it: " + craft["why"] + "."))
    else:
        out.append(("plain" if craft["says"] == "-" else "bad", craft["why"][:1].upper() + craft["why"][1:] + "."))
    if item["closest"]:
        out.append(("quiet", "Better paid combinations it is closest to:"))
        for name, asked, needs in item["closest"]:
            out.append(("plain", "%s: ~%s" % (name, cost(asked))))
            out += [("good" if part >= 1 else "quiet", "    %s %s%s" % ("has" if part >= 1 else "needs", need, " (%.0f%% there)" % (part * 100) if 0 < part < 1 else ""))
                    for need, part in needs]
    notes = [n for n in item["why"].split("; ") if n and not n.startswith(("~", "on trade only ~", "listed now", "no price:", "unidentified"))]
    if notes:
        out += [("head", "NOTES")] + [("plain", n[:1].upper() + n[1:]) for n in notes]
    if item["text"]:
        lines = [l for l in item["text"].splitlines() if not l.startswith(("Item Class:", "Rarity:", "{", "Note:")) and l.strip("- ")]
        out += [("head", "ITEM"), ("quiet", "\n".join(re.sub(r"(\d)\(-?[\d.]+--?[\d.]+\)", r"\1", l) for l in lines))]
    return out


def total(items, rates):
    selling = [i["worth"] for i in items if i["verdict"] in ("SELL", "CRAFT") and i["worth"]]
    gain = sum((i["craft"] or {}).get("net") or 0 for i in items if i["verdict"] == "CRAFT")
    return "%d items | %d to sell, asking up to %s together%s" % (len(items), len(selling), money(sum(selling), rates),
                                                           " | crafting first: about +%s" % money(gain, rates) if gain else "")


# -- the window
OFF, OFF_INK = "#202228", "#565b66"  # a button that cannot be pressed: nearly the panel, whatever its colour was


def lighter(colour, share=0.2):
    """The colour mixed with white."""
    return "#%02x%02x%02x" % tuple(round(int(colour[n:n + 2], 16) * (1 - share) + 255 * share) for n in (1, 3, 5))


def flat_button(parent, text, command, colour, ink):
    """A flat button that lights up under the mouse and fades when it is off. tk does neither on Windows.
    configure(state=, background=, foreground=, text=) keeps working: the colours given are those of the button when it is on."""
    import tkinter as tk

    class Flat(tk.Button):
        look, inside = (colour, ink), False

        def configure(self, **given):
            self.look = given.pop("background", self.look[0]), given.pop("foreground", self.look[1])
            super().configure(**given)
            self.paint()

        def paint(self):
            on = str(self["state"]) != "disabled"
            back = OFF if not on else lighter(self.look[0]) if self.inside else self.look[0]
            super().configure(background=back, foreground=self.look[1] if on else OFF_INK, activebackground=lighter(self.look[0], 0.35),
                              activeforeground=self.look[1], cursor="hand2" if on else "arrow")

        def over(self, inside):
            self.inside = inside
            self.paint()

    made = Flat(parent, text=text, command=command, relief="flat", borderwidth=0, padx=12, pady=5, takefocus=0, font=("Segoe UI", 10),
                disabledforeground=OFF_INK, highlightthickness=0)
    made.bind("<Enter>", lambda _: made.over(True))
    made.bind("<Leave>", lambda _: made.over(False))
    made.paint()
    return made


def in_group(item, group):
    if group == "Not done":
        return item.get("state", "done") != "done"
    kinds = dict(GROUPS)[group]
    return kinds is None or item["verdict"] in kinds


class Window:
    def __init__(self, root, path, image=None, details_file=DETAILS):
        import tkinter as tk
        from tkinter import ttk
        self.root, self.path, self.given, self.file = root, path, image, details_file
        self.items, self.rates, self.notes, self.group, self.over, self.pinned = [], {}, [], "All", None, None
        self.stamp, self.due, self.job, self.progress, self.message, self.plans, self.written = None, None, None, None, "", {}, None
        self.asking = None  # the item a plan is asked for
        self.left = []  # items marked as no longer in the tab
        self.hand, self.copied = None, None  # collecting by hand, and the clipboard seen last
        root.title(TITLE)
        root.configure(background=BACK)

        def button(parent, text, command, colour=FIELD, ink=TEXT, **pack):
            made = flat_button(parent, text, command, colour, ink)
            made.pack(**pack)
            return made

        actions = tk.Frame(root, background=PANEL)
        actions.pack(side="top", fill="x")
        self.actions = {}
        for name, command, colour, ink in (("Collect a tab", self.collect, GOLD, "#1a1a1a"), ("Price items", self.price, GOLD, "#1a1a1a"), ("Stop", self.stop, FIELD, TEXT),
                                           ("Import character", self.refresh, FIELD, TEXT), ("Sales and rules", self.history, FIELD, TEXT),
                                           ("Settings", lambda: stash_dialogs.settings_window(self.root, lambda: self.say("settings saved")), FIELD, TEXT)):
            self.actions[name] = button(actions, name, command, colour, ink, side="left", padx=(8, 0), pady=8)
        self.status = tk.StringVar()
        tk.Label(actions, textvariable=self.status, background=PANEL, foreground=GOLD, font=("Segoe UI", 11)).pack(side="left", padx=12)
        work = tk.Frame(root, background=PANEL)
        work.pack(side="top", fill="x")
        ttk.Style(root).configure("Stash.Horizontal.TProgressbar", background=GOLD, troughcolor=FIELD)
        self.bar = ttk.Progressbar(work, style="Stash.Horizontal.TProgressbar", length=260, maximum=100)
        self.bar.pack(side="left", padx=8, pady=(0, 6))
        self.doing = tk.StringVar()
        tk.Label(work, textvariable=self.doing, background=PANEL, foreground=TEXT, font=("Segoe UI", 10)).pack(side="left", padx=4, pady=(0, 6))
        tabs = tk.Frame(root, background=PANEL)
        tabs.pack(side="top", fill="x")
        self.buttons = {name: button(tabs, name, lambda name=name: self.choose(name), side="left", padx=(8 if name == "All" else 0, 6), pady=(0, 8))
                        for name, _ in GROUPS}
        side = tk.Frame(root, background=PANEL, width=430)
        side.pack(side="right", fill="y")
        side.pack_propagate(False)
        self.plan = button(side, "Plan crafting", self.ask, GOLD, "#1a1a1a", side="bottom", fill="x", padx=12, pady=(4, 12))
        marks = tk.Frame(side, background=PANEL)
        marks.pack(side="bottom", fill="x", padx=12)
        self.marks = {state: button(marks, text, lambda state=state: self.note(state), side="left", expand=True, fill="x", padx=2)
                      for state, text in (("listed", "Listed for..."), ("sold", "Sold for..."), ("withdrawn", "Withdrawn"), ("undo", "Undo"))}
        slide = tk.Scrollbar(side)
        slide.pack(side="right", fill="y")
        self.words = tk.Text(side, wrap="word", background=PANEL, foreground=TEXT, relief="flat", borderwidth=0, padx=14, pady=10, cursor="arrow",
                             font=("Segoe UI", 10), yscrollcommand=slide.set, state="disabled", highlightthickness=0)
        self.words.pack(side="left", fill="both", expand=True)
        slide.configure(command=self.words.yview)
        for style, colour, letters, above in (("title", TEXT, ("Segoe UI", 14, "bold"), 0), ("big", TEXT, ("Segoe UI", 11, "bold"), 8), ("plain", TEXT, None, 1),
                                              ("head", GOLD, ("Segoe UI", 9, "bold"), 12), ("good", "#8fdc8f", None, 1), ("bad", "#ff9a80", None, 1), ("quiet", MUTED, None, 1)):
            self.words.tag_configure(style, foreground=colour, spacing1=above, **({"font": letters} if letters else {}))
        self.canvas = tk.Canvas(root, background=BACK, highlightthickness=0)
        self.canvas.pack(side="left", fill="both", expand=True)
        self.canvas.bind("<Configure>", lambda _: self.redraw())
        self.canvas.bind("<Motion>", self.hover)
        self.canvas.bind("<Leave>", lambda _: self.look(None))
        self.canvas.bind("<Button-1>", self.pin)
        self.canvas.bind("<Button-3>", self.context)
        self.canvas.bind("<MouseWheel>", lambda event: self.words.yview_scroll(-1 if event.delta > 0 else 1, "pages"))
        root.protocol("WM_DELETE_WINDOW", self.close)
        self.watch()

    # -- what is on disk
    def saved(self):
        from poe2.items.stash_grid import picture_beside
        return [os.path.getmtime(p) if os.path.exists(p) else 0 for p in (self.path, self.file, picture_beside(self.path))]

    def read(self):
        try:
            items, rates, notes = load(self.path, self.file)
            stash_jobs.learn(items, rates)
            left = stash_hand.gone(self.path)
            picture, grid = tab_picture(self.path, items, self.given)
            self.left = left
        except (OSError, ValueError, KeyError) as error:
            self.notes = ["cannot read the scan: %s" % error]
            return False
        if not (self.job and self.job.kind == "price"):  # left behind by a pricing that was stopped
            for item in items:
                item["state"] = "waiting" if item["state"] == "working" else item["state"]
        same = lambda old: next((i for i in items if old and (i["cell"], i["text"]) == (old["cell"], old["text"])), None)
        self.items, self.rates, self.notes, self.picture, self.grid = items, rates, notes, picture, grid
        self.pinned, self.over = same(self.pinned), same(self.over)
        return True

    def watch(self):
        """Reads the files again when a scan or a price job has written them, and follows the running job."""
        now = self.saved()
        if now != self.stamp and time.time() - max(now) > 0.5:
            if self.read():
                self.stamp = now
            self.choose(self.group)
        self.follow()
        self.root.after(500, self.watch)

    def show_status(self):
        parts = [total(self.items, self.rates) if self.items else "no scan yet: open the stash in the game and press Collect a tab"]
        self.status.set(" | ".join(parts + self.notes))

    # -- jobs
    def say(self, text):
        self.message = text
        self.controls()

    def start(self, kind, command):
        if self.job:
            return False
        self.job, self.progress, self.message = stash_jobs.Job(kind, command), stash_jobs.Progress(), ""
        self.controls()
        return True

    def collect(self):
        """Starts and ends collecting by hand."""
        if self.job:
            return
        if self.hand:
            return self.collected()
        self.hand = stash_hand.Collector(self.path, (self.root.winfo_screenwidth(), self.root.winfo_screenheight()))
        self.copied, self.stamp, self.pinned = stash_hand.clipboard_change(), None, None
        self.say("In the game, with the stash open: press PrintScreen (for the picture), then Ctrl+C on each item.")
        self.listen()

    def listen(self):
        """One change of the clipboard is one key press of the user; it is read once."""
        if not self.hand:
            return
        change = stash_hand.clipboard_change()
        if change != self.copied:
            content = stash_hand.clipboard()
            if content is not None:  # otherwise another program holds it: try again
                self.copied = change
                said = self.hand.take(content, stash_hand.cursor())
                if said:
                    self.say(said)
        self.root.after(100, self.listen)

    def collected(self):
        hand, self.hand, self.stamp = self.hand, None, None
        if not hand.finish():
            return self.say("nothing was copied; the earlier list is back")
        self.say("%d items collected" % len(hand.items))
        if stash_jobs.options()["price_after_collecting"] and self.read():
            self.price()

    def price(self):
        if not self.items:
            return self.say("nothing to price: scan the stash first")
        self.start("price", stash_jobs.price_command(self.path, stash_jobs.options()))

    def refresh(self):
        self.start("import", stash_jobs.import_command())

    def ask(self):
        """sell_plan for the kept item: it loads Path of Building and waits for the limits of the trade site."""
        item = self.pinned
        if not item or self.job:
            return
        handle, name = tempfile.mkstemp(suffix=".txt")
        with os.fdopen(handle, "w", encoding="utf-8") as f:
            f.write(item["text"])
        command = ["poe2.crafting.sell_plan", name, "--max-cost", "%g" % stash_jobs.options()["max_cost"]]
        self.asking = item["text"], name
        self.start("plan", command + (["--price", "%g" % item["worth"]] if item["worth"] else []))

    def stop(self):
        if self.job:
            self.job.stop()
            self.job, self.message = None, "stopped; what was priced is kept, Price items goes on from there"
            self.stamp = None
            self.controls()

    def follow(self):
        job = self.job
        if not job:
            return
        for event in job.events():
            self.progress.take(event)
        if job.over:
            self.job = None
            self.finished(job)
        self.controls()

    def finished(self, job):
        self.stamp = None  # read the files again, also to settle items left as "working"
        if job.kind == "price":
            self.message = "pricing failed: " + job.last_line() if job.failed else "all items are done"
        elif job.kind == "import":
            self.message = "import failed: " + job.last_line() if job.failed else "character imported"
            stash_dialogs.text_window(self.root, "Import character", job.text, (BACK, TEXT))
        else:
            text, name = self.asking
            os.remove(name)
            self.plans[text] = "No plan: " + job.last_line() if job.failed else job.text
            self.message = "crafting plan ready" if not job.failed else "no plan"
            self.tell()

    def controls(self):
        job = self.job
        for name in ("Price items", "Import character"):
            self.actions[name].configure(state="disabled" if job or self.hand else "normal")
        self.actions["Collect a tab"].configure(state="disabled" if job else "normal", text="Done collecting" if self.hand else "Collect a tab")
        self.actions["Stop"].configure(state="normal" if job else "disabled")
        if job and job.kind == "price":
            share = 100 * self.progress.done / self.progress.total if self.progress.total else 0
            self.bar.configure(mode="determinate", value=share)
            self.doing.set(self.progress.words())
        elif job:
            self.bar.configure(mode="indeterminate")
            self.bar.step(8)
            self.doing.set({"import": "importing the character",
                            "plan": "planning, the trade site is asked slowly"}[job.kind] + " | " + stash_jobs.clock(time.time() - self.progress.began))
        elif self.hand:
            self.bar.configure(mode="determinate", value=0)
            self.doing.set(self.message)
        else:
            done = sum(i.get("state", "done") == "done" for i in self.items)
            self.bar.configure(mode="determinate", value=100 * done / len(self.items) if self.items else 0)
            self.doing.set(" | ".join(filter(None, ["%d of %d priced" % (done, len(self.items)) if self.items else "", self.message])))
        self.planning()

    # -- sales
    def note(self, state, item=None, leaves=False):
        item = item or self.pinned
        if not item:
            return
        if state not in ("listed", "sold"):
            return self.marked(item, state)
        suggested = (item.get("mark") or {}).get("asked") or item["worth"]
        self.asking_price = stash_dialogs.price_window(self.root, "%s for" % state.title(), item["title"], suggested, self.rates,
                                                       lambda price: self.marked(item, state, price) and leaves and self.gone(item, "sold"))

    def marked(self, item, state, price=None):
        try:
            stash_jobs.mark(self.rates, item, state, price)
        except ValueError as error:
            return self.say(str(error))
        self.read()
        self.message = "%s: %s" % (item["title"], "mark removed" if state == "undo" else "marked " + state)
        self.choose(self.group)
        return True

    def context(self, event):
        """The right click menu of an item: what happened to it."""
        item = self.under(event)
        if item:
            self.pinned = item
            self.redraw()
            self.tell()
        menu = self.menu_for(item)
        if menu.index("end") is not None:
            menu.tk_popup(event.x_root, event.y_root)

    def menu_for(self, item):
        import tkinter as tk
        self.menu = menu = tk.Menu(self.root, tearoff=False)
        if self.hand:  # the list is being written
            return menu
        if item:
            for label, how in (("Salvaged: take it off the tab", "salvaged"), ("Disenchanted: take it off the tab", "disenchanted")):
                menu.add_command(label=label, command=lambda how=how: self.gone(item, how))
            menu.add_command(label="Sold for... and take it off", command=lambda: self.note("sold", item, leaves=True))
            menu.add_command(label="Take it off the tab", command=lambda: self.gone(item, "removed"))
            menu.add_separator()
            menu.add_command(label="Listed for...", command=lambda: self.note("listed", item))
            if item.get("mark"):
                menu.add_command(label="Withdrawn", command=lambda: self.note("withdrawn", item))
        if self.left:
            menu.add_command(label="Bring back the last one taken off", command=self.bring_back)
        return menu

    def gone(self, item, how):
        if stash_hand.take_out(self.path, item["cell"], how):
            self.pinned = self.over = None
            self.reread("%s: %s, off the tab" % (item["title"], how))

    def bring_back(self):
        if not self.left:
            return
        _, how, cell = self.left[-1]
        if not stash_hand.bring_back(self.path):
            return
        self.reread("brought back")
        item = next((i for i in self.items if tuple(i["cell"][:2]) == cell[:2]), None)
        if how == "sold" and item and item.get("mark"):  # it was not sold after all
            self.marked(item, "undo")

    def reread(self, message):
        self.read()
        self.stamp, self.message = self.saved(), message
        self.choose(self.group)

    def history(self):
        stash_dialogs.text_window(self.root, "Sales and rules", stash_jobs.history(self.rates), (BACK, TEXT))

    # -- the picture and the panel
    def choose(self, group):
        self.group = group
        for name, button in self.buttons.items():
            count = sum(in_group(i, name) for i in self.items)
            button.configure(text="%s (%d)" % (name, count), background=GOLD if name == group else FIELD, foreground="#1a1a1a" if name == group else TEXT)
        self.show_status()
        self.controls()
        self.redraw()
        self.tell()

    def shown(self, item):
        return in_group(item, self.group)

    def redraw(self):
        if self.due is None:
            self.due = self.root.after_idle(self.show)

    def show(self):
        from PIL import ImageTk
        self.due = None
        size = self.canvas.winfo_width(), self.canvas.winfo_height()
        if self.stamp is None and not hasattr(self, "picture") or min(size) < 100:  # not laid out yet; <Configure> comes with the real size
            return
        view, self.scale, self.at = paint(self.picture, self.grid, self.items, self.rates, size, self.shown, self.pinned, [cell for _, _, cell in self.left])
        self.photo = ImageTk.PhotoImage(view, master=self.root)
        self.canvas.delete("all")
        self.canvas.create_image(0, 0, image=self.photo, anchor="nw")
        self.outline()

    def outline(self):
        self.canvas.delete("over")
        if self.over:
            self.canvas.create_rectangle(box_of(self.over, self.grid, self.scale, self.at), outline="#ffffff", width=2, tags="over")

    def under(self, event):
        found = item_at(self.items, self.grid, self.scale, self.at, event.x, event.y) if hasattr(self, "scale") else None
        return found if found and self.shown(found) else None

    def hover(self, event):
        self.look(self.under(event))

    def look(self, item):
        if item is not self.over:
            self.over = item
            self.outline()
            if not self.pinned:
                self.tell()

    def pin(self, event):
        item = self.under(event)
        self.pinned = None if item is self.pinned else item
        self.redraw()
        self.tell()

    def tell(self):
        """Writes the panel: the kept item, else the one under the mouse."""
        item = self.pinned or self.over
        parts = details(item, self.rates) if item else [("title", "Point at an item"), ("quiet", "Click keeps it here. Mouse wheel: scroll this text.")] + [
            (("quiet", "\nPrices are what sellers ask, not sales."))]
        if item and item["text"] in self.plans:
            parts[3:3] = [("head", "CRAFTING PLAN, ASKED NOW"), ("plain", self.plans[item["text"]])]
        if parts != self.written:  # writing the same again would scroll back to the top
            self.written = parts
            self.words.configure(state="normal")
            self.words.delete("1.0", "end")
            for style, text in parts:
                self.words.insert("end", text + "\n", style)
            self.words.configure(state="disabled")
        if item:
            self.words.tag_configure("title", foreground=RARITY.get(item["rarity"], TEXT))
            self.words.tag_configure("big", foreground=COLOURS.get(item["verdict"], TEXT))
        self.planning()

    def planning(self):
        item = self.pinned
        can = bool(item) and not self.job and not item["corrupted"] and not item["unidentified"] and item["rarity"] in ("Normal", "Magic", "Rare")
        self.plan.configure(state="normal" if can else "disabled", background=GOLD if can else FIELD,
                            text="Planning..." if self.job and self.job.kind == "plan" else "Plan crafting for this item" if item else "Click an item to plan crafting")
        for state, button in self.marks.items():
            possible = bool(item) and (state != "undo" or bool(item.get("mark")))
            button.configure(state="normal" if possible else "disabled")

    def close(self):
        if self.job:
            self.job.stop()
        self.root.destroy()


def already_open():
    """Brings an open window to the front; it reads new files by itself."""
    if os.name != "nt":
        return False
    import ctypes
    window = ctypes.windll.user32.FindWindowW(None, TITLE)
    if window:
        ctypes.windll.user32.ShowWindow(window, 9)
        ctypes.windll.user32.SetForegroundWindow(window)
    return bool(window)


def start():
    """Opens the window in a process of its own, for the MCP server."""
    flags = getattr(subprocess, "DETACHED_PROCESS", 0) | getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
    subprocess.Popen([sys.executable, "-m", "poe2.items.stash_map"], cwd=config.ROOT, creationflags=flags, stdin=subprocess.DEVNULL,
                     stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, close_fds=True)


def main():
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("file", nargs="?", default=OPEN, help="a scan file, default data/stash_open.txt")
    options.add_argument("--image", help="screenshot of the whole game window with this tab open, when the scan has no picture")
    args = options.parse_args()
    path = os.path.abspath(args.file)
    if already_open():
        return
    if os.name == "nt":
        import ctypes
        ctypes.windll.user32.SetProcessDPIAware()  # sharp text on scaled screens
    import tkinter as tk
    root = tk.Tk()
    root.minsize(1000, 620)
    root.geometry("%dx%d+40+20" % (min(root.winfo_screenwidth() - 80, 1500), min(root.winfo_screenheight() - 120, 1080)))
    Window(root, path, args.image)
    root.mainloop()


if __name__ == "__main__":
    main()
