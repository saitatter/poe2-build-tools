"""The Expedition planner in a window: mark on the map what you checked by hand, and the chain is planned around it.

Left click an icon: important, planned before everything else. Left drag: everything in the circle is important; a click or a
circle on empty ground marks the place itself. Right click an icon: no blast may touch it. Right drag: no explosive there.
The same click again takes a mark away. Shift + click: where the detonator is. Mouse wheel: zoom, middle button: move.
"""
import hashlib, json, os, queue, threading

from PIL import Image, ImageGrab

from poe2.items import expedition as e

NEAR = 16   # a click this close to an icon means the icon
DRAG = 8    # a shorter pull is a click


class Marks:
    """What the user marked, in pixels of the screenshot. Targets are named by place, so that saved marks fit again."""

    def __init__(self, targets, start=None):
        self.found, self.start = [tuple(t) for t in targets], start
        self.added, self.must, self.forbid, self.avoid = [], [], [], []
        self.past = []

    @property
    def targets(self):
        return self.found + self.added

    def state(self):
        return {"start": self.start, "added": list(self.added), "must": list(self.must), "forbid": list(self.forbid),
                "avoid": list(self.avoid)}

    def restore(self, state):
        self.start = tuple(state["start"]) if state["start"] else self.start
        self.added = [tuple(t) for t in state["added"]]
        places = {t[1:3] for t in self.targets}
        self.must, self.forbid = ([p for p in map(tuple, state[k]) if p in places] for k in ("must", "forbid"))
        self.avoid = [tuple(a) for a in state["avoid"]]

    def remember(self):
        self.past.append(self.state())

    def undo(self):
        if self.past:
            state = self.past.pop()
            self.start = None
            self.restore(state)

    def clear(self):
        self.remember()
        self.added, self.must, self.forbid, self.avoid = [], [], [], []

    def at(self, x, y, within=NEAR):
        near = sorted((((t[1] - x) ** 2 + (t[2] - y) ** 2) ** 0.5, t[1:3]) for t in self.targets)
        return near[0][1] if near and near[0][0] <= within else None

    def inside(self, x, y, r):
        return [t[1:3] for t in self.targets if (t[1] - x) ** 2 + ((t[2] - y) / e.SQUASH) ** 2 <= r * r]

    def add(self, x, y):
        place = (int(x), int(y))
        self.added.append(("marked place",) + place)
        self.must.append(place)

    def important(self, x, y, r=0):
        """A click (r = 0) or a circle."""
        self.remember()
        if r:
            places = self.inside(x, y, r)
            self.must += [p for p in places if p not in self.must]
            self.forbid = [p for p in self.forbid if p not in places]
            if not places:
                self.add(x, y)
            return
        place = self.at(x, y)
        if place is None:
            self.add(x, y)
        elif place in self.must:
            self.must.remove(place)
            self.added = [t for t in self.added if t[1:3] != place]
        else:
            self.must.append(place)
            self.forbid = [p for p in self.forbid if p != place]

    def keep_off(self, x, y, r=0):
        """A click on an icon: no blast on it. A circle: no explosive placed in it. A click in a circle removes the circle."""
        self.remember()
        if r:
            self.avoid.append((int(x), int(y), int(r)))
            return
        place = self.at(x, y)
        if place is None:
            self.avoid = [a for a in self.avoid if (a[0] - x) ** 2 + ((a[1] - y) / e.SQUASH) ** 2 > a[2] ** 2]
        elif place in self.forbid:
            self.forbid.remove(place)
        else:
            self.forbid.append(place)
            self.must = [p for p in self.must if p != place]

    def indexes(self, places):
        return [i for i, t in enumerate(self.targets) if t[1:3] in places]

    def plan(self, count, reach, radius, values, max_remnants=None, quick=False):
        return e.plan(self.targets, self.start, count, reach * e.MARGIN, radius * e.MARGIN, values, max_remnants, self.avoid,
                      self.indexes(self.must), self.indexes(self.forbid), quick)

    def summary(self, chain):
        uncovered = {i for c in chain for i in c[2]}
        must = self.indexes(self.must)
        text = "Uncovers: " + (e.counted(self.targets, uncovered) or "nothing")
        if must:
            text += "  |  important: %d of %d" % (len(uncovered & set(must)), len(must))
            if not set(must) <= uncovered:
                text += " - no chain found for all (reach, explosives, remnant limit, red marks)"
        return text


def picture(path):
    """The screenshot to work on: the file, else the copied picture, else one chosen in a dialog."""
    if not path:
        copied = ImageGrab.grabclipboard()
        if isinstance(copied, Image.Image):
            return copied
        path = next((f for f in copied or [] if f.lower().endswith((".png", ".jpg", ".jpeg"))), None)
    if not path:
        from tkinter import filedialog
        path = filedialog.askopenfilename(title="Screenshot with the map overlay open", filetypes=[("Pictures", "*.png *.jpg *.jpeg")])
    return Image.open(path) if path else None


class Window:
    def __init__(self, root, image, marks, count, max_remnants, reach, radius, values, measured, saved, output=None):
        import tkinter as tk
        self.root, self.image, self.marks, self.saved = root, image, marks, saved
        self.output = output or os.path.join(e.FOLDER, "plan.png")
        self.reach, self.radius, self.values, self.measured = reach, radius, values, measured
        self.chain, self.run, self.pressed, self.answers = [], 0, None, queue.Queue()
        root.title("Expedition planner")
        bar = tk.Frame(root)
        bar.pack(side="top", fill="x")
        self.count, self.most = tk.StringVar(value=str(count)), tk.StringVar(value="" if max_remnants is None else str(max_remnants))
        for label, variable in (("Explosives", self.count), ("Most remnants (empty = any)", self.most)):
            tk.Label(bar, text=label).pack(side="left", padx=(8, 2))
            tk.Spinbox(bar, from_=0, to=40, width=4, textvariable=variable).pack(side="left")
        # a new Spinbox turns an empty variable into 0, which would mean no remnants at all
        self.most.set("" if max_remnants is None else str(max_remnants))
        for label, command in (("Plan (Enter)", self.start), ("Undo (Ctrl+Z)", self.undo), ("Clear marks", self.clear)):
            tk.Button(bar, text=label, command=command).pack(side="left", padx=4, pady=4)
        tk.Label(bar, text="Left: important (click or circle)   Right click icon: never blast it   Right circle: no explosive there   "
                           "Shift+click: detonator   Wheel: zoom   Middle: move").pack(side="left", padx=8)
        self.status = tk.StringVar()
        tk.Label(root, textvariable=self.status, anchor="w", font=("Segoe UI", 11)).pack(side="bottom", fill="x", padx=8, pady=4)
        self.canvas = tk.Canvas(root, background="black", highlightthickness=0, cursor="crosshair")
        self.canvas.pack(fill="both", expand=True)
        places = [t[1:3] for t in marks.targets] + ([marks.start] if marks.start else [])
        if places:
            xs, ys = zip(*places)
            self.view = [max(min(xs) - 80, 0), max(min(ys) - 80, 0), min(max(xs) + 80, image.width), min(max(ys) + 80, image.height)]
        else:
            self.view = [0, 0, image.width, image.height]
        for button in (1, 3):
            self.canvas.bind("<ButtonPress-%d>" % button, self.press)
            self.canvas.bind("<B%d-Motion>" % button, self.pull)
            self.canvas.bind("<ButtonRelease-%d>" % button, self.release)
        self.canvas.bind("<ButtonPress-2>", self.press)
        self.canvas.bind("<B2-Motion>", self.move)
        self.canvas.bind("<MouseWheel>", self.zoom)
        self.canvas.bind("<Configure>", lambda _: self.show())
        root.bind("<Return>", lambda _: self.start())
        root.bind("<Control-z>", lambda _: self.undo())
        root.protocol("WM_DELETE_WINDOW", self.close)
        self.redraw()
        if marks.start:
            self.start()
        else:
            self.status.set("The detonator was not found: Shift+click on it.")

    def scale(self):
        left, top, right, bottom = self.view
        return min(max(self.canvas.winfo_width(), 50) / (right - left), max(self.canvas.winfo_height(), 50) / (bottom - top))

    def place(self, event):
        return self.view[0] + event.x / self.scale(), self.view[1] + event.y / self.scale()

    def redraw(self):
        """Draw the marks and the chain again; show() only cuts out the visible part."""
        m = self.marks
        self.drawn = e.draw(self.image, m.targets, m.start, self.chain, self.radius, m.indexes(m.must), m.indexes(m.forbid), m.avoid)
        self.show()

    def show(self):
        from PIL import ImageTk
        scale = self.scale()
        box = tuple(int(v) for v in self.view)
        size = (max(int((box[2] - box[0]) * scale), 1), max(int((box[3] - box[1]) * scale), 1))
        self.photo = ImageTk.PhotoImage(self.drawn.crop(box).resize(size, Image.BILINEAR), master=self.root)
        self.canvas.delete("all")
        self.canvas.create_image(0, 0, image=self.photo, anchor="nw")

    def press(self, event):
        self.pressed = (event.x, event.y) + self.place(event)

    def pull(self, event):
        if not self.pressed:
            return
        r = self.pulled(event) * self.scale()
        x, y = self.pressed[:2]
        self.canvas.delete("circle")
        self.canvas.create_oval(x - r, y - r * e.SQUASH, x + r, y + r * e.SQUASH, tags="circle", width=3,
                                outline="#ff40ff" if event.state & 0x100 else "#ff3030")

    def pulled(self, event):
        """The radius of the circle on the ground, in sideways pixels of the screenshot."""
        x, y = self.place(event)
        return float(e.apart([self.pressed[2:]], [(x, y)])[0, 0])

    def release(self, event):
        if not self.pressed:
            return
        x, y = self.pressed[2:]
        r = self.pulled(event)
        far = max(abs(event.x - self.pressed[0]), abs(event.y - self.pressed[1])) >= DRAG
        self.pressed = None
        if event.num == 1 and event.state & 0x1:
            self.marks.remember()
            self.marks.start = (int(x), int(y))
        elif event.num == 1:
            self.marks.important(x, y, r if far else 0)
        else:
            self.marks.keep_off(x, y, r if far else 0)
        self.changed()

    def move(self, event):
        if not self.pressed:
            return
        x, y = self.place(event)
        dx, dy = self.pressed[2] - x, self.pressed[3] - y
        self.look(self.view[0] + dx, self.view[1] + dy, self.view[2] - self.view[0], self.view[3] - self.view[1])

    def zoom(self, event):
        x, y = self.place(event)
        factor = 0.8 if event.delta > 0 else 1.25
        width, height = (self.view[2] - self.view[0]) * factor, (self.view[3] - self.view[1]) * factor
        if width >= 150:
            self.look(x - (x - self.view[0]) * factor, y - (y - self.view[1]) * factor, width, height)

    def look(self, left, top, width, height):
        width, height = min(width, self.image.width), min(height, self.image.height)
        left, top = min(max(left, 0), self.image.width - width), min(max(top, 0), self.image.height - height)
        self.view = [left, top, left + width, top + height]
        self.show()

    def undo(self):
        self.marks.undo()
        self.changed()

    def clear(self):
        self.marks.clear()
        self.changed()

    def changed(self):
        """The old chain no longer fits the marks."""
        self.run += 1
        self.chain = []
        self.redraw()
        self.status.set("Marks changed - press Enter to plan." if self.marks.start else "Shift+click on the detonator.")
        with open(self.saved, "w", encoding="utf-8") as f:
            json.dump(self.marks.state(), f)

    def start(self):
        if not self.marks.start:
            self.status.set("Shift+click on the detonator first.")
            return
        try:
            count, most = int(self.count.get()), int(self.most.get()) if self.most.get().strip() else None
        except ValueError:
            self.status.set("Explosives and remnants have to be whole numbers.")
            return
        self.run += 1
        run, marks = self.run, Marks(self.marks.found)
        marks.restore(self.marks.state())
        self.status.set("Planning...")

        def work():
            try:
                for quick in (True, False):
                    if run == self.run:
                        self.answers.put((run, quick, marks.plan(count, self.reach, self.radius, self.values, most, quick), None))
            except Exception as error:
                self.answers.put((run, False, None, error))

        threading.Thread(target=work, daemon=True).start()
        self.root.after(100, self.wait, run)

    def wait(self, run):
        """Tk may only be touched from its own thread, so the answers are fetched here."""
        if run != self.run:
            return
        while not self.answers.empty():
            asked, quick, found, error = self.answers.get()
            if asked != run:
                continue
            if error:
                self.status.set("Planning failed: %s" % error)
                return
            self.chain = found[0]
            self.redraw()
            text = self.marks.summary(self.chain)
            if quick:
                text += "  |  looking for a better one..."
            elif not self.measured:
                text += "  |  distances ESTIMATED: see --calibrate"
            self.status.set(text)
            if not quick:
                self.drawn.save(self.output)
                return
        self.root.after(100, self.wait, run)

    def close(self):
        self.run += 1
        self.root.destroy()


def show(path, count, max_remnants, reach, radius, values, measured):
    import tkinter as tk
    root = tk.Tk()
    root.withdraw()
    image = picture(path)
    if image is None:
        return
    image = e.fit_height(image)
    found = e.read(image)
    os.makedirs(e.FOLDER, exist_ok=True)
    marks = Marks([f[:3] for f in found if f[0] not in e.MARKERS], next((f[1:3] for f in found if f[0] == "detonator"), None))
    # the marks of the same screenshot come back
    saved = os.path.join(e.FOLDER, "marks %s.json" % hashlib.md5(image.tobytes()).hexdigest()[:12])
    if os.path.exists(saved):
        with open(saved, encoding="utf-8") as f:
            marks.restore(json.load(f))
    root.deiconify()
    root.geometry("%dx%d+0+0" % (root.winfo_screenwidth() * 0.9, root.winfo_screenheight() * 0.85))
    root.update()
    Window(root, image, marks, count, max_remnants, reach, radius, values, measured, saved)
    root.mainloop()
