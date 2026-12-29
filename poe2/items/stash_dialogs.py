"""The small windows of stash_map: the settings and long texts."""
from poe2.core import builds, config
from poe2.items import stash_jobs

FIELDS = (("league", "League"), ("character", "Character"), ("account", "Account name, Name#1234"), ("build", "Path of Building file"), ("skills", "Skills, comma separated"),
          ("disabled_skills", "Skills to switch off"), ("budgets", "Upgrade budgets, exalted"), ("ehp_weight", "EHP weight (0.5: 2% EHP = 1% damage)"),
          ("planner", "Maxroll planner id"), ("guide_build", "Guide build"))
NUMBERS = (("max_cost", "Most exalted to spend crafting one item"), ("min_sell", "Worth listing from, exalted"))
SWITCHES = (("craft", "When pricing, also check whether crafting first pays"), ("price_after_collecting", "Price right after collecting a tab"),
            ("reuse_history", "Use learned prices where possible, so the trade site is asked less"))


def centred(top, root, size=None):
    """Puts a small window over the middle of the main one, not in the corner of the screen. size: (width, height), else what it needs."""
    top.update_idletasks()
    width, height = size or (top.winfo_reqwidth(), top.winfo_reqheight())
    x = root.winfo_rootx() + (root.winfo_width() - width) // 2
    y = root.winfo_rooty() + (root.winfo_height() - height) // 2
    top.geometry(("%dx%d" % size if size else "") + "+%d+%d" % (max(0, x), max(0, y)))


def text_window(root, title, text, colours):
    import tkinter as tk
    top = tk.Toplevel(root)
    top.title(title)
    words = tk.Text(top, wrap="word", background=colours[0], foreground=colours[1], relief="flat", padx=12, pady=10, font=("Consolas", 10))
    slide = tk.Scrollbar(top, command=words.yview)
    words.configure(yscrollcommand=slide.set)
    slide.pack(side="right", fill="y")
    words.pack(side="left", fill="both", expand=True)
    words.insert("end", text)
    words.configure(state="disabled")
    centred(top, root, (900, 600))
    return top


ORBS = ("ex", "chaos", "div")


def price_window(root, title, name, value, rates, chosen):
    """A number and the orb it is in. value: the suggestion in exalted or None; chosen(text such as "2 chaos") when it is confirmed."""
    import tkinter as tk
    from tkinter import ttk
    worth = {"ex": 1.0, "chaos": rates.get("chaos"), "div": rates.get("divine")}
    orb = next((o for o in ("div", "chaos") if value and worth[o] and value >= 0.95 * worth[o]), "ex")
    top = tk.Toplevel(root)
    top.title(title)
    top.resizable(False, False)
    top.transient(root)
    ttk.Label(top, text=name).grid(row=0, column=0, columnspan=2, sticky="w", padx=10, pady=(10, 4))
    amount = ttk.Entry(top, width=14)
    if value:
        amount.insert(0, "%g" % round(value / worth[orb], 1))
    amount.grid(row=1, column=0, padx=(10, 4), pady=4)
    orbs = ttk.Combobox(top, values=ORBS, state="readonly", width=8)
    orbs.set(orb)
    orbs.grid(row=1, column=1, padx=(0, 10), pady=4, sticky="w")

    def done(*_):
        text, orb = amount.get().strip().replace(",", "."), orbs.get()
        top.destroy()
        if text:
            chosen("%s %s" % (text, orb))

    buttons = ttk.Frame(top)
    buttons.grid(row=2, column=0, columnspan=2, sticky="e", padx=10, pady=(4, 10))
    ttk.Button(buttons, text="OK", command=done).pack(side="left", padx=4)
    ttk.Button(buttons, text="Cancel", command=top.destroy).pack(side="left")
    top.bind("<Return>", done)
    top.bind("<Escape>", lambda _: top.destroy())
    amount.focus_set()
    amount.select_range(0, "end")
    centred(top, root)
    top.amount, top.orbs, top.done = amount, orbs, done
    return top


def mods_window(root, name, choices, search, page):
    """Which modifiers to compare by. choices: [(modifier, value or None, ticked)]; search(chosen) and page(chosen) get
    [(modifier, lowest value or None)]."""
    import tkinter as tk
    from tkinter import messagebox, ttk
    top = tk.Toplevel(root)
    top.title("Modifiers to search for")
    top.resizable(False, False)
    top.transient(root)
    ttk.Label(top, text=name).grid(row=0, column=0, columnspan=2, sticky="w", padx=10, pady=(10, 4))
    ttk.Label(top, text="at least").grid(row=0, column=1, sticky="e", padx=10)
    rows = []
    for number, (mod, value, ticked) in enumerate(choices, 1):
        on = tk.BooleanVar(top, ticked)
        ttk.Checkbutton(top, text=mod, variable=on).grid(row=number, column=0, sticky="w", padx=10, pady=1)
        entry = ttk.Entry(top, width=8)
        if value is not None:
            entry.insert(0, "%g" % value)
            entry.grid(row=number, column=1, sticky="e", padx=10, pady=1)
        rows.append((mod, on, entry))

    def chosen():
        picked = []
        for mod, on, entry in rows:
            if on.get():
                text = entry.get().strip().replace(",", ".")
                picked.append((mod, float(text) if text else None))
        return picked

    def run(then, close):
        try:
            picked = chosen()
        except ValueError:
            return messagebox.showerror("Modifiers", "A lowest value has to be a number.", parent=top)
        if not picked:
            return messagebox.showerror("Modifiers", "Tick at least one modifier.", parent=top)
        if close:
            top.destroy()
        then(picked)

    buttons = ttk.Frame(top)
    buttons.grid(row=len(choices) + 1, column=0, columnspan=2, sticky="e", padx=10, pady=10)
    for text, then, close in (("Search", search, True), ("Open on trade", page, False)):
        ttk.Button(buttons, text=text, command=lambda then=then, close=close: run(then, close)).pack(side="left", padx=4)
    ttk.Button(buttons, text="Close", command=top.destroy).pack(side="left")
    centred(top, root)
    top.rows, top.chosen, top.run = rows, chosen, run
    return top


def wealth_window(root, listed, sold, divine, colours):
    """Two lines over time: what the priced tabs ask together, and everything sold so far. listed, sold: [(time, exalted)]"""
    import time, tkinter as tk
    back, ink, first, second = colours
    top = tk.Toplevel(root)
    top.title("Wealth")
    canvas = tk.Canvas(top, width=900, height=460, background=back, highlightthickness=0)
    canvas.pack()
    points = listed + sold
    unit, per = ("div", divine) if divine and max((v for _, v in points), default=0) >= divine else ("ex", 1.0)
    if not points:
        canvas.create_text(450, 230, fill=ink, text="Nothing yet: price a tab, and mark what you sell.")
    else:
        start, end = min(t for t, _ in points), max(t for t, _ in points)
        high = max(v for _, v in points) / per or 1
        at = lambda t, v: (70 + 800 * ((t - start) / (end - start) if end > start else 0.5), 400 - 340 * v / per / high)
        for share in (0, 0.5, 1):
            y = 400 - 340 * share
            canvas.create_line(70, y, 870, y, fill="#2a2d34")
            canvas.create_text(62, y, anchor="e", fill=ink, text="%.3g %s" % (high * share, unit))
        for moment, side in ((start, "w"), (end, "e")):
            canvas.create_text(at(moment, 0)[0], 420, anchor=side, fill=ink, text=time.strftime("%d %b %H:%M", time.localtime(moment)))
        for n, (name, series, colour) in enumerate((("asked for the tabs, as last priced", listed, first), ("sold so far", sold, second))):
            spots = [at(t, v) for t, v in series]
            if len(spots) > 1:
                canvas.create_line(*[c for spot in spots for c in spot], fill=colour, width=2)
            for x, y in spots:
                canvas.create_oval(x - 3, y - 3, x + 3, y + 3, fill=colour, outline="")
            canvas.create_text(80 + 320 * n, 25, anchor="w", fill=colour, text="%s: %.3g %s" % (name, series[-1][1] / per if series else 0, unit))
    centred(top, root)
    top.canvas = canvas
    return top


def settings_window(root, saved):
    """saved(): called after the settings are written."""
    import tkinter as tk
    from tkinter import messagebox, ttk
    values, chosen = stash_jobs.settings(), stash_jobs.options()
    top = tk.Toplevel(root)
    top.title("Settings")
    top.resizable(False, False)
    top.transient(root)
    entries, switches = {}, {}
    try:
        names = sorted(f[:-4] for f in __import__("os").listdir(config.BUILDS) if f.endswith(".xml"))
    except OSError:
        names = [builds.WORKING]
    row = 0
    for key, label in FIELDS + NUMBERS:
        value = chosen[key] if (key, label) in NUMBERS else values.get(key, "")
        if isinstance(value, list):
            value = ", ".join(map(str, value))
        ttk.Label(top, text=label).grid(row=row, column=0, sticky="w", padx=10, pady=3)
        entry = ttk.Combobox(top, values=names, width=45) if key == "build" else ttk.Entry(top, width=48)
        entry.insert(0, "%g" % value if isinstance(value, float) else str(value))
        entry.grid(row=row, column=1, padx=10, pady=3)
        entries[key] = entry
        row += 1
    for key, label, value in [(k, t, chosen[k]) for k, t in SWITCHES] + [
            ("trade_login", "Trade searches use the PoB login (a refusal may count against your account)", values.get("trade_login", False))]:
        switches[key] = tk.BooleanVar(top, bool(value))
        ttk.Checkbutton(top, text=label, variable=switches[key]).grid(row=row, column=0, columnspan=2, sticky="w", padx=10, pady=2)
        row += 1

    def save():
        changed = {key: entries[key].get() for key, _ in FIELDS}
        changed["trade_login"] = switches["trade_login"].get()
        mine = {key: entries[key].get() for key, _ in NUMBERS}
        mine.update({key: switches[key].get() for key, _ in SWITCHES})
        try:
            stash_jobs.save_settings(changed, mine)
        except (ValueError, OSError) as error:
            messagebox.showerror("Settings", str(error), parent=top)
            return
        top.destroy()
        saved()

    ttk.Button(top, text="Save", command=save).grid(row=row, column=1, sticky="e", padx=10, pady=10)
    centred(top, root)
    top.entries, top.save = entries, save
    return top
