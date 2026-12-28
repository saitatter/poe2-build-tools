"""The Expedition planner in a window: mark on the map what you checked by hand, and the chain is planned around it.

Left click an icon: important, planned before everything else. Left drag: everything in the circle is important; a click or a
circle on empty ground marks the place itself. Right click an icon: no blast may touch it. Right drag: no explosive there.
The same click again takes a mark away. Shift + click: where the detonator is. Mouse wheel: zoom, middle button: move.
The sliders make the lines, the numbers and the frames see-through; holding the space bar hides them all.
"""
import hashlib, json, os, queue, threading
from concurrent.futures import ProcessPoolExecutor

from PIL import Image, ImageDraw, ImageFont, ImageGrab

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

    def plan(self, count, reach, radius, values, max_remnants=None, pool=None, step=None):
        return e.plan(self.targets, self.start, count, reach * e.MARGIN, radius * e.MARGIN, values, max_remnants, self.avoid,
                      self.indexes(self.must), self.indexes(self.forbid), pool, step)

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


BACK, PANEL, FIELD, TEXT, MUTED, GOLD = "#121316", "#1c1e23", "#2a2d34", "#e4e4e4", "#8d929c", "#d9a441"
TONES = {"ask": "#ff9a80", "busy": "#7ab8ff", "done": "#8fdc8f", "note": GOLD}
SHOWN = {"lines": 60, "numbers": 80, "frames": 70}  # opacity in percent
FINE = 2  # the marks are drawn this many times larger and shrunk, for smooth edges
VIEW = os.path.join(e.FOLDER, "view.json")


def look():
    """The opacities of the last time."""
    try:
        with open(VIEW, encoding="utf-8") as f:
            saved = json.load(f)
        return {name: min(max(int(saved.get(name, value)), 0), 100) for name, value in SHOWN.items()}
    except (OSError, ValueError, AttributeError, TypeError):
        return dict(SHOWN)


def marks_layer(size, place, scale, marks, chain, radius, shown):
    """The marks as a transparent picture of the canvas; place(x, y) gives canvas pixels. Lines stay equally thin at every zoom."""
    layer = Image.new("RGBA", (size[0] * FINE, size[1] * FINE), (0, 0, 0, 0))
    pen = ImageDraw.Draw(layer)
    at = lambda p: tuple(v * FINE for v in place(*p))
    faded = lambda colour, kind: colour + "%02x" % round(shown[kind] * 2.55)

    def ring(p, r, colour, kind, width, squash=1.0):
        x, y = at(p)
        r *= scale * FINE
        pen.ellipse((x - r, y - r * squash, x + r, y + r * squash), outline=faded(colour, kind), width=width * FINE)

    def cross(p, r, colour, kind, width, squash=1.0):
        x, y = at(p)
        r *= scale * FINE
        for turn in (1, -1):
            pen.line((x - r, y - r * squash * turn, x + r, y + r * squash * turn), fill=faded(colour, kind), width=width * FINE)

    if shown["frames"]:
        for kind, tx, ty in marks.targets:
            (x, y), r = at((tx, ty)), 13 * scale * FINE
            pen.rectangle((x - r, y - r, x + r, y + r), outline=faded(e.KINDS[kind][2], "frames"), width=FINE)
    # what the user marked stays visible: only the plan and the frames fade
    full = dict.fromkeys(shown, 100)
    shown, plan = full, shown
    for x, y, r in marks.avoid:
        ring((x, y), r, "#ff3030", "frames", 2, e.SQUASH)
        cross((x, y), r * 0.7, "#ff3030", "frames", 2, e.SQUASH)
    for p in marks.must:
        ring(p, 19, "#ff40ff", "frames", 3)
    for p in marks.forbid:
        cross(p, 14, "#ff3030", "frames", 3)
    shown = plan
    if shown["lines"] and marks.start:
        route = [marks.start] + [c[:2] for c in chain]
        for a, b in zip(route, route[1:]):
            pen.line(at(a) + at(b), fill=faded("#00ff60", "lines"), width=2 * FINE)
        for p in route[1:]:
            ring(p, radius, "#00ff60", "lines", 1, e.SQUASH)
    if shown["numbers"]:
        try:
            font = ImageFont.truetype("arialbd.ttf", 14 * FINE)
        except OSError:
            font = ImageFont.load_default()
        for n, p in enumerate(([marks.start] if marks.start else []) + [c[:2] for c in chain], 0 if marks.start else 1):
            pen.text(at(p), str(n) if n else "START", fill=faded("#ffffff", "numbers"), font=font, anchor="mm", stroke_width=2 * FINE,
                     stroke_fill=faded("#000000", "numbers"))
    return layer.reduce(FINE)


class Window:
    def __init__(self, root, image, marks, count, max_remnants, reach, radius, values, measured, saved, output=None, guessed=False,
                 pool=None):
        import tkinter as tk
        self.root, self.image, self.marks, self.saved, self.pool = root, image, marks, saved, pool
        self.output = output or os.path.join(e.FOLDER, "plan.png")
        self.reach, self.radius, self.values, self.measured, self.guessed = reach, radius, values, measured, guessed
        self.chain, self.run, self.pressed, self.answers = [], 0, None, queue.Queue()
        self.shown, self.hidden, self.due, self.ground = look(), False, None, None
        root.title("Expedition planner")
        root.configure(background=BACK)
        self.count, self.most = tk.StringVar(value=str(count)), tk.StringVar(value="" if max_remnants is None else str(max_remnants))
        self.controls(tk)
        # a new Spinbox turns an empty variable into 0, which would mean no remnants at all
        self.most.set("" if max_remnants is None else str(max_remnants))
        self.canvas = tk.Canvas(root, background=BACK, highlightthickness=0, cursor="crosshair")
        self.canvas.pack(fill="both", expand=True)
        self.centre, self.zoomed = (image.width / 2, image.height / 2), 0
        for button in (1, 3):
            self.canvas.bind("<ButtonPress-%d>" % button, self.press)
            self.canvas.bind("<B%d-Motion>" % button, self.pull)
            self.canvas.bind("<ButtonRelease-%d>" % button, self.release)
        self.canvas.bind("<ButtonPress-2>", self.press)
        self.canvas.bind("<B2-Motion>", self.move)
        self.canvas.bind("<MouseWheel>", self.zoom)
        self.canvas.bind("<Configure>", lambda _: self.redraw())
        root.bind("<Return>", lambda _: self.start())
        root.bind("<Control-z>", lambda _: self.undo())
        root.bind("<KeyPress-space>", lambda _: self.hide(True))
        root.bind("<KeyRelease-space>", lambda _: self.hide(False))
        root.protocol("WM_DELETE_WINDOW", self.close)
        if marks is not None:
            self.ready(marks, guessed)

    def controls(self, tk):
        bar = tk.Frame(self.root, background=PANEL)
        bar.pack(side="top", fill="x")
        small = ("Segoe UI", 9)

        def label(text, **more):
            tk.Label(bar, text=text, background=PANEL, foreground=MUTED, font=small).pack(side="left", **more)

        def button(text, command, main=False):
            back, over = (GOLD, "#efbd5e") if main else (FIELD, "#3a3e47")
            made = tk.Button(bar, text=text, command=command, relief="flat", borderwidth=0, padx=14, pady=5, takefocus=0, cursor="hand2",
                             background=back, foreground="#1a1a1a" if main else TEXT, activebackground=over,
                             font=("Segoe UI", 10, "bold" if main else "normal"))
            made.bind("<Enter>", lambda _: made.configure(background=over))
            made.bind("<Leave>", lambda _: made.configure(background=back))
            made.pack(side="left", padx=(0, 6), pady=8)

        label("Explosives", padx=(12, 5))
        for text, variable in ((None, self.count), ("Most remnants", self.most)):
            if text:
                label(text, padx=(0, 5))
            tk.Spinbox(bar, from_=0, to=40, width=4, textvariable=variable, relief="flat", background=FIELD, foreground=TEXT,
                       buttonbackground=FIELD, insertbackground=TEXT, font=("Segoe UI", 10)).pack(side="left", padx=(0, 14), ipady=3)
        button("Plan", self.start, main=True)
        button("Undo", self.undo)
        button("Clear marks", self.clear)
        self.sliders = {}
        for name, text in (("lines", "Lines"), ("numbers", "Numbers"), ("frames", "Icon frames")):
            label(text, padx=(16, 4))
            slider = tk.Scale(bar, from_=0, to=100, orient="horizontal", showvalue=False, length=110, width=10, sliderlength=18, takefocus=0,
                              background=GOLD, troughcolor=FIELD, activebackground="#efbd5e", highlightthickness=0, borderwidth=0,
                              sliderrelief="flat")
            slider.set(self.shown[name])
            slider.configure(command=lambda value, name=name: self.fade(name, value))
            slider.pack(side="left")
            self.sliders[name] = slider
        line = tk.Frame(self.root, background=PANEL)
        line.pack(side="top", fill="x")
        self.status = tk.StringVar()
        self.message = tk.Label(line, textvariable=self.status, anchor="w", background=PANEL, foreground=TEXT, font=("Segoe UI", 12), padx=12)
        self.message.pack(side="top", fill="x", pady=(0, 6))
        # three pixels under the text, empty unless something is being worked out
        self.track = tk.Frame(line, background=PANEL, height=3)
        self.track.pack(side="bottom", fill="x")
        self.fill = tk.Frame(self.track, background=GOLD, height=3)
        tk.Label(self.root, text="Click or drag a circle: important     Right click an icon: never blast it     Right drag: no explosive there     "
                 "Shift+click: detonator     Wheel: zoom     Middle button: move     Hold Space: hide everything     Enter: plan     Ctrl+Z: undo",
                 background=PANEL, foreground=MUTED, font=small, anchor="w", padx=12, pady=5).pack(side="bottom", fill="x")

    def say(self, text, tone="note", done=None):
        """The line above the map; done: how much of the work is finished, 0 to 1. Without it there is no bar."""
        self.status.set(text)
        self.message.configure(foreground=TONES[tone])
        if done is None:
            self.fill.place_forget()
        else:
            self.fill.place(x=0, y=0, relheight=1, relwidth=max(done, 0.02))

    def ready(self, marks, guessed):
        """The icons are known: look at them and plan."""
        self.marks, self.guessed = marks, guessed
        places = [t[1:3] for t in marks.targets] + ([marks.start] if marks.start else [])
        if places:
            xs, ys = zip(*places)
            self.centre = ((min(xs) + max(xs)) / 2, (min(ys) + max(ys)) / 2)
            width, height = self.size()
            self.zoomed = min(width / (max(xs) - min(xs) + 160), height / (max(ys) - min(ys) + 160))
        self.redraw()
        if marks.start:
            self.start()
        else:
            self.say("The detonator was not found: Shift+click on it, the plan then starts by itself.", "ask")

    def size(self):
        return max(self.canvas.winfo_width(), 50), max(self.canvas.winfo_height(), 50)

    def scale(self):
        """Canvas pixels per screenshot pixel; the whole screenshot is the smallest."""
        width, height = self.size()
        return min(max(self.zoomed, min(width / self.image.width, height / self.image.height)), 8)

    def corner(self):
        """The place of the screenshot in the upper left corner of the canvas; there is no empty border where the picture can fill it."""
        out = []
        for middle, seen, whole in zip(self.centre, self.size(), (self.image.width, self.image.height)):
            seen /= self.scale()
            out.append((whole - seen) / 2 if seen >= whole else min(max(middle - seen / 2, 0), whole - seen))
        return out

    def place(self, event):
        left, top = self.corner()
        return left + event.x / self.scale(), top + event.y / self.scale()

    def on_canvas(self, x, y):
        left, top = self.corner()
        return (x - left) * self.scale(), (y - top) * self.scale()

    def redraw(self):
        """Draws once however many changes came in before Tk is idle."""
        if self.due is None:
            self.due = self.root.after_idle(self.show)

    def show(self):
        from PIL import ImageTk
        self.due = None
        size, scale, (left, top) = self.size(), self.scale(), self.corner()
        if not self.ground or self.ground[0] != (size, scale, left, top):
            view = Image.new("RGB", size, BACK)
            box = [max(left, 0), max(top, 0), min(left + size[0] / scale, self.image.width), min(top + size[1] / scale, self.image.height)]
            part = self.image.resize((max(round((box[2] - box[0]) * scale), 1), max(round((box[3] - box[1]) * scale), 1)), Image.BILINEAR, box=box)
            view.paste(part, (round(max(-left, 0) * scale), round(max(-top, 0) * scale)))
            self.ground = ((size, scale, left, top), view)
        view = self.ground[1]
        if self.marks is not None and not self.hidden:
            layer = marks_layer(size, self.on_canvas, scale, self.marks, self.chain, self.radius, self.shown)
            view = view.copy()
            view.paste(layer, (0, 0), layer)
        self.photo = ImageTk.PhotoImage(view, master=self.root)
        self.canvas.delete("all")
        self.canvas.create_image(0, 0, image=self.photo, anchor="nw")

    def fade(self, name, value):
        if self.shown[name] != int(value):
            self.shown[name] = int(value)
            self.redraw()

    def hide(self, hidden):
        if self.hidden != hidden:
            self.hidden = hidden
            self.redraw()

    def press(self, event):
        self.canvas.focus_set()
        self.pressed = (event.x, event.y) + self.place(event) if self.marks is not None else None

    def pull(self, event):
        if not self.pressed:
            return
        r = self.pulled(event) * self.scale()
        x, y = self.pressed[:2]
        self.canvas.delete("circle")
        self.canvas.create_oval(x - r, y - r * e.SQUASH, x + r, y + r * e.SQUASH, tags="circle", width=2,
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
            self.marks.start, self.guessed = (int(x), int(y)), False
            self.changed()
            self.start()
            return
        if event.num == 1:
            self.marks.important(x, y, r if far else 0)
        else:
            self.marks.keep_off(x, y, r if far else 0)
        self.changed()

    def move(self, event):
        if not self.pressed:
            return
        x, y = self.place(event)
        left, top = self.corner()
        width, height = self.size()
        self.centre = (left + width / self.scale() / 2 + self.pressed[2] - x, top + height / self.scale() / 2 + self.pressed[3] - y)
        self.redraw()

    def zoom(self, event):
        x, y = self.place(event)
        self.zoomed = self.scale() * (1.25 if event.delta > 0 else 0.8)
        self.zoomed = self.scale()
        width, height = self.size()
        self.centre = (x + (width / 2 - event.x) / self.zoomed, y + (height / 2 - event.y) / self.zoomed)
        self.redraw()

    def undo(self):
        if self.marks is not None:
            self.marks.undo()
            self.changed()

    def clear(self):
        if self.marks is not None:
            self.marks.clear()
            self.changed()

    def changed(self):
        """The old chain no longer fits the marks."""
        self.run += 1
        self.chain = []
        self.redraw()
        self.say("Marks changed: press Enter to plan." if self.marks.start else "Shift+click on the detonator.")
        with open(self.saved, "w", encoding="utf-8") as f:
            json.dump(self.marks.state(), f)

    def start(self):
        if self.marks is None:
            return
        if not self.marks.start:
            self.say("No plan yet: Shift+click on the detonator first.", "ask")
            return
        try:
            count, most = int(self.count.get()), int(self.most.get()) if self.most.get().strip() else None
        except ValueError:
            self.say("Explosives and remnants have to be whole numbers.", "ask")
            return
        self.run += 1
        run, marks = self.run, Marks(self.marks.found)
        marks.restore(self.marks.state())
        self.say("Planning...", "busy", 0)

        def step(done, total, best):
            self.answers.put((run, done / total, best, None))
            return run == self.run

        def work():
            try:
                self.answers.put((run, None, marks.plan(count, self.reach, self.radius, self.values, most, self.pool, step), None))
            except Exception as error:
                self.answers.put((run, None, None, error))

        threading.Thread(target=work, daemon=True).start()
        self.root.after(50, self.wait, run)

    def wait(self, run):
        """Tk may only be touched from its own thread, so the answers are fetched here."""
        if run != self.run:
            return
        while not self.answers.empty():
            asked, done, found, error = self.answers.get()
            if asked != run:
                continue
            if error:
                self.say("Planning failed: %s" % error, "ask")
                return
            if self.chain != found[0]:
                self.chain = found[0]
                self.redraw()
            text = self.marks.summary(self.chain)
            if done is not None:
                self.say(text + "   (looking for a better one)", "busy", done)
                continue
            if self.guessed:
                text = "START is a guess, Shift+click if it is wrong.   " + text
            self.say(text + ("" if self.measured else "   (distances are estimated)"), "done")
            m = self.marks
            e.draw(self.image, m.targets, m.start, self.chain, self.radius, m.indexes(m.must), m.indexes(m.forbid), m.avoid).save(self.output)
            return
        self.root.after(50, self.wait, run)

    def close(self):
        self.run += 1
        try:
            with open(VIEW, "w", encoding="utf-8") as f:
                json.dump(self.shown, f)
        except OSError:
            pass  # only the sliders
        self.root.destroy()


def show(path, count, max_remnants, reach, radius, values, measured):
    import tkinter as tk
    root = tk.Tk()
    root.withdraw()
    image = picture(path)
    if image is None:
        return
    image = e.fit_height(image)
    os.makedirs(e.FOLDER, exist_ok=True)
    # the marks of the same screenshot come back
    saved = os.path.join(e.FOLDER, "marks %s.json" % hashlib.md5(image.tobytes()).hexdigest()[:12])
    root.deiconify()
    root.geometry("%dx%d+0+0" % (root.winfo_screenwidth() * 0.9, root.winfo_screenheight() * 0.85))
    root.update()
    pool, answer = ProcessPoolExecutor(4), queue.Queue()
    window = Window(root, image, None, count, max_remnants, reach, radius, values, measured, saved, pool=pool)
    window.say("Reading the map...", "busy", 0.1)

    def read():
        try:
            for _ in range(4):
                pool.submit(e.saved_scale)  # starts the processes while the icons are looked for
            found = e.read(image)
            marks = Marks([f[:3] for f in found if f[0] not in e.MARKERS], None)
            state = None
            if os.path.exists(saved):
                with open(saved, encoding="utf-8") as f:
                    state = json.load(f)
            sure = bool(state and state["start"])
            if not sure:
                marks.start, sure = e.detonator(image, found)
            if state:
                marks.restore(state)
            answer.put((marks, bool(marks.start) and not sure))
        except Exception as error:
            answer.put(error)

    def wait():
        if answer.empty():
            root.after(50, wait)
            return
        result = answer.get()
        if isinstance(result, Exception):
            window.say("The map could not be read: %s" % result, "ask")
        else:
            window.ready(*result)

    threading.Thread(target=read, daemon=True).start()
    root.after(50, wait)
    root.mainloop()
    pool.shutdown(wait=False)
