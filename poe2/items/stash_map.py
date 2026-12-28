"""The last scanned stash tab in a window: the price on every item, and everything known about the one under the mouse.

Usage: python -m poe2.items.stash_map [data/stash_open.txt] [--image SCREENSHOT]        (or stash-map.bat)
Shows what scan_stash and triage_items saved: the picture of the tab, the items and data/triage_items.json. It sends no input to the
game. When a new scan or new prices are saved, the open window shows them. Without a picture (an older scan) the items are drawn as boxes.

Hover: details of the item. Click: keep them on screen, click again to let go. "Plan crafting" asks the trade site what
improving this one item could bring (sell_plan); that can take minutes and buys nothing.
"""
import argparse, json, os, queue, re, subprocess, sys, tempfile, threading, time

from PIL import Image, ImageDraw, ImageFont

from poe2.core import config
from poe2.items.items import is_item, parse
from poe2.items.triage import DETAILS

TITLE = "Stash prices"
OPEN = os.path.join(config.ROOT, "data", "stash_open.txt")
BACK, PANEL, FIELD, TEXT, MUTED, GOLD = "#121316", "#1c1e23", "#2a2d34", "#e4e4e4", "#8d929c", "#d9a441"
COLOURS = {"CRAFT": "#c58bff", "SELL": "#7fd97f", "EQUIP": "#5fb8ff", "CHECK": "#ffb454", "BASE": "#9fb4c8", "KEEP": "#8d929c",
           "SALVAGE": "#a8806a", "DISENCHANT": "#a8806a", None: "#8d929c"}
RARITY = {"Unique": "#d9803c", "Rare": "#f2e36b", "Magic": "#8a8aff", "Normal": "#d8d8d8", "Currency": "#c9b88a"}
GROUPS = (("All", None), ("Craft first", ("CRAFT",)), ("Sell", ("SELL",)), ("Not known yet", ("CHECK", "BASE", None)),
          ("For you", ("EQUIP",)), ("Little value", ("KEEP", "SALVAGE", "DISENCHANT")))
SAYS = {"CRAFT": "CRAFT FIRST, THEN SELL", "SELL": "SELL AS IT IS", "EQUIP": "BETTER THAN WHAT YOU WEAR", "CHECK": "CHECK BY HAND",
        "BASE": "CRAFTING BASE", "KEEP": "LITTLE VALUE", "SALVAGE": "SALVAGE", "DISENCHANT": "DISENCHANT", None: "NOT PRICED YET"}


# -- what is known
def read_scan(path):
    """[(row, column, height, width, text)] of a scan file."""
    with open(path, encoding="utf-8-sig") as f:
        parts = re.split(r"^===== \S+ (\d+),(\d+)(?: (\d+)x(\d+))? =====$", f.read().replace("\r\n", "\n"), flags=re.M)
    rows = zip(parts[1::5], parts[2::5], parts[3::5], parts[4::5], parts[5::5])
    return [(int(r), int(c), int(h or 1), int(w or 1), text.strip()) for r, c, h, w, text in rows if is_item(text.strip())]


def load(path, details=DETAILS):
    """(items, {"divine", "chaos"}, notes). An item is what triage saved for the same text, with its "cell"."""
    known, saved = {}, {}
    if os.path.exists(details):
        with open(details, encoding="utf-8") as f:
            saved = json.load(f)
        known = {item["text"].strip(): item for item in saved["items"]}
    found = []
    for row, column, height, width, text in read_scan(path):
        item = known.get(text)
        if item is None:
            plain = parse(text)
            item = dict({k: plain[k] for k in ("text", "title", "class", "rarity", "ilvl", "corrupted", "unidentified")},
                        verdict=None, why="", worth=None, price=None, craft=None, listed=None, closest=[])
        found.append(dict(item, cell=(row, column, height, width)))
    notes = []
    if saved.get("problem"):
        notes.append("prices stopped: " + saved["problem"])
    if saved.get("left"):
        notes.append("%d items not priced yet" % saved["left"])
    return found, saved.get("rates", {}), notes


def tab_picture(path, items, image=None):
    """(picture, (x, y, cell, columns, rows)). image: a full screenshot of the game given by hand"""
    from poe2.items import stash_scan
    beside = stash_scan.picture_beside(path)
    if image:
        full = Image.open(image).convert("RGB")
        return full, stash_scan.tab_grid(full)
    if os.path.exists(beside):
        with Image.open(beside) as saved:
            grid = saved.info.get("grid")
            if grid:
                return saved.convert("RGB"), stash_scan.parse_grid(grid)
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
    exalted = "%.0f" % value if value >= 9.5 else "%.1f" % value if value % 1 >= 0.05 and value < 5 else "%.0f" % value
    return exalted + ("" if short else " ex" + (" (%.1f chaos)" % (value / chaos) if chaos and value >= chaos else ""))


def unsure(item):
    """Whether the asking prices say little: few listings, or some that are far cheaper."""
    price = item["price"] or {}
    return bool(item["worth"] and price.get("matches") and (price["matches"] < 20 or price.get("low") and item["worth"] > 4 * price["low"]))


def badge(item, rates):
    """The words on an item: [(text, colour)]. A question mark after a price: the listings differ a lot or are few."""
    price = money(item["worth"], rates, True) + ("?" if unsure(item) else "")
    lines = [("identify", COLOURS["CHECK"])] if item["unidentified"] else [(price, "#ffffff" if item["worth"] else COLOURS["CHECK"])]
    craft = item["craft"] or {}
    if craft.get("net") is not None:
        lines.append(("craft +%.0f" % craft["net"], COLOURS["CRAFT"]))
    return lines


def paint(picture, grid, items, rates, size, shown=lambda item: True, marked=None):
    """(picture of this size with the prices on it, scale, place of the tab in it)"""
    scale = min(size[0] / picture.width, size[1] / picture.height)
    fitted = picture.resize((max(1, round(picture.width * scale)), max(1, round(picture.height * scale))), Image.LANCZOS)
    at = (size[0] - fitted.width) // 2, (size[1] - fitted.height) // 2
    view = Image.new("RGB", size, BACK)
    view.paste(fitted, at)
    pen = ImageDraw.Draw(view, "RGBA")
    letters = font(max(9, min(15, round(grid[2] * scale * 0.2))), True)
    for item in items:
        left, top, right, bottom = box = box_of(item, grid, scale, at)
        if not shown(item):
            pen.rectangle(box, fill=(12, 13, 16, 200))
            continue
        pen.rectangle(box, outline=COLOURS.get(item["verdict"], MUTED), width=4 if item is marked else 2)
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
    price, worth, craft = item["price"] or {}, item["worth"], item["craft"]
    out.append(("head", "PRICE"))
    if worth is not None:
        out.append(("good", "Ask about " + cost(worth)))
        if price.get("matches"):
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
class Window:
    def __init__(self, root, path, image=None, details_file=DETAILS):
        import tkinter as tk
        self.root, self.path, self.given, self.file = root, path, image, details_file
        self.items, self.rates, self.group, self.over, self.pinned = [], {}, "All", None, None
        self.stamp, self.due, self.process, self.answers, self.plans = None, None, None, queue.Queue(), {}
        root.title(TITLE)
        root.configure(background=BACK)
        bar = tk.Frame(root, background=PANEL)
        bar.pack(side="top", fill="x")
        self.buttons = {}
        for name, _ in GROUPS:
            made = tk.Button(bar, text=name, command=lambda name=name: self.choose(name), relief="flat", borderwidth=0, padx=12, pady=5, takefocus=0,
                             cursor="hand2", font=("Segoe UI", 10))
            made.pack(side="left", padx=(8 if name == "All" else 0, 6), pady=8)
            self.buttons[name] = made
        self.status = tk.StringVar()
        tk.Label(bar, textvariable=self.status, background=PANEL, foreground=GOLD, font=("Segoe UI", 11)).pack(side="left", padx=12)
        side = tk.Frame(root, background=PANEL, width=430)
        side.pack(side="right", fill="y")
        side.pack_propagate(False)
        self.plan = tk.Button(side, text="Plan crafting", command=self.ask, relief="flat", borderwidth=0, pady=7, takefocus=0, cursor="hand2",
                              background=GOLD, foreground="#1a1a1a", font=("Segoe UI", 10, "bold"))
        self.plan.pack(side="bottom", fill="x", padx=12, pady=12)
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
        self.canvas.bind("<MouseWheel>", lambda event: self.words.yview_scroll(-1 if event.delta > 0 else 1, "pages"))
        root.protocol("WM_DELETE_WINDOW", self.close)
        self.watch()

    def saved(self):
        from poe2.items.stash_scan import picture_beside
        return [os.path.getmtime(p) if os.path.exists(p) else 0 for p in (self.path, self.file, picture_beside(self.path))]

    def watch(self):
        """Reads the files again when a scan or a triage has written them."""
        now = self.saved()
        if now != self.stamp and time.time() - max(now) > 0.5:
            try:
                self.items, self.rates, notes = load(self.path, self.file)
                self.picture, self.grid = tab_picture(self.path, self.items, self.given)
                self.stamp = now
            except (OSError, ValueError, KeyError) as error:
                notes = ["cannot read the scan: %s" % error]
            else:
                same = lambda old: next((i for i in self.items if old and (i["cell"], i["text"]) == (old["cell"], old["text"])), None)
                self.pinned, self.over = same(self.pinned), None
            self.status.set(" | ".join([total(self.items, self.rates)] + notes))
            self.choose(self.group)
        while not self.answers.empty():
            text, answer = self.answers.get()
            self.plans[text], self.process = answer, None
            self.tell()
        self.root.after(1000, self.watch)

    def choose(self, group):
        self.group = group
        for name, button in self.buttons.items():
            kinds = dict(GROUPS)[name]
            count = sum(kinds is None or i["verdict"] in kinds for i in self.items)
            button.configure(text="%s (%d)" % (name, count), background=GOLD if name == group else FIELD, foreground="#1a1a1a" if name == group else TEXT)
        self.redraw()
        self.tell()

    def shown(self, item):
        kinds = dict(GROUPS)[self.group]
        return kinds is None or item["verdict"] in kinds

    def redraw(self):
        if self.due is None:
            self.due = self.root.after_idle(self.show)

    def show(self):
        from PIL import ImageTk
        self.due = None
        size = self.canvas.winfo_width(), self.canvas.winfo_height()
        if not self.stamp or min(size) < 100:  # not laid out yet; <Configure> comes with the real size
            return
        view, self.scale, self.at = paint(self.picture, self.grid, self.items, self.rates, size, self.shown, self.pinned)
        self.photo = ImageTk.PhotoImage(view, master=self.root)
        self.canvas.delete("all")
        self.canvas.create_image(0, 0, image=self.photo, anchor="nw")
        self.outline()

    def outline(self):
        self.canvas.delete("over")
        if self.over:
            self.canvas.create_rectangle(box_of(self.over, self.grid, self.scale, self.at), outline="#ffffff", width=2, tags="over")

    def under(self, event):
        found = item_at(self.items, self.grid, self.scale, self.at, event.x, event.y) if self.stamp and hasattr(self, "scale") else None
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
        self.words.configure(state="normal")
        self.words.delete("1.0", "end")
        for style, text in parts:
            self.words.insert("end", text + "\n", style)
        self.words.configure(state="disabled")
        if item:
            self.words.tag_configure("title", foreground=RARITY.get(item["rarity"], TEXT))
            self.words.tag_configure("big", foreground=COLOURS.get(item["verdict"], TEXT))
        can = bool(self.pinned) and not self.process and not self.pinned["corrupted"] and not self.pinned["unidentified"] and self.pinned["rarity"] in ("Normal", "Magic", "Rare")
        self.plan.configure(state="normal" if can else "disabled", background=GOLD if can else FIELD,
                            text="Planning... (the trade site is asked slowly)" if self.process else "Plan crafting for this item" if self.pinned else "Click an item to plan crafting")

    def ask(self):
        """sell_plan in a process of its own: it loads Path of Building and waits for the limits of the trade site."""
        item = self.pinned
        if not item or self.process:
            return
        handle, name = tempfile.mkstemp(suffix=".txt")
        with os.fdopen(handle, "w", encoding="utf-8") as f:
            f.write(item["text"])
        command = [sys.executable, "-m", "poe2.crafting.sell_plan", name] + (["--price", "%g" % item["worth"]] if item["worth"] else [])
        self.process = process = subprocess.Popen(command, cwd=config.ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE, encoding="utf-8", errors="replace",
                                                  stdin=subprocess.DEVNULL, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))

        def wait():
            out, problem = process.communicate()
            os.remove(name)
            self.answers.put((item["text"], out.strip() or "No plan: " + (problem.strip().splitlines() or ["unknown problem"])[-1]))
        threading.Thread(target=wait, daemon=True).start()
        self.tell()

    def close(self):
        if self.process:
            self.process.kill()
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
    """Opens the window in a process of its own, for the MCP server and the scanner."""
    flags = getattr(subprocess, "DETACHED_PROCESS", 0) | getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
    subprocess.Popen([sys.executable, "-m", "poe2.items.stash_map"], cwd=config.ROOT, creationflags=flags, stdin=subprocess.DEVNULL,
                     stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, close_fds=True)


def main():
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("file", nargs="?", default=OPEN, help="a scan file, default data/stash_open.txt")
    options.add_argument("--image", help="screenshot of the whole game window with this tab open, when the scan has no picture")
    args = options.parse_args()
    path = os.path.abspath(args.file)
    if not os.path.exists(path):
        sys.exit("no scan yet: " + path)
    if already_open():
        return
    if os.name == "nt":
        import ctypes
        ctypes.windll.user32.SetProcessDPIAware()  # sharp text on scaled screens
    import tkinter as tk
    root = tk.Tk()
    root.geometry("%dx%d+40+20" % (min(root.winfo_screenwidth() - 80, 1500), min(root.winfo_screenheight() - 120, 1080)))
    Window(root, path, args.image)
    root.mainloop()


if __name__ == "__main__":
    main()
