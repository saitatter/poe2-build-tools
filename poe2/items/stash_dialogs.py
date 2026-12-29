"""The small windows of stash_map: the settings and long texts."""
from poe2.core import builds, config
from poe2.items import stash_jobs

FIELDS = (("league", "League"), ("character", "Character"), ("build", "Path of Building file"), ("skills", "Skills, comma separated"),
          ("disabled_skills", "Skills to switch off"), ("budgets", "Upgrade budgets, exalted"), ("ehp_weight", "EHP weight (0.5: 2% EHP = 1% damage)"),
          ("planner", "Maxroll planner id"), ("guide_build", "Guide build"))
NUMBERS = (("max_cost", "Most exalted to spend crafting one item"), ("min_sell", "Worth listing from, exalted"))
SWITCHES = (("craft", "When pricing, also check whether crafting first pays"), ("price_after_collecting", "Price right after collecting a tab"),
            ("reuse_history", "Use learned prices where possible, so the trade site is asked less"))


def text_window(root, title, text, colours):
    import tkinter as tk
    top = tk.Toplevel(root)
    top.title(title)
    top.geometry("900x600")
    words = tk.Text(top, wrap="word", background=colours[0], foreground=colours[1], relief="flat", padx=12, pady=10, font=("Consolas", 10))
    slide = tk.Scrollbar(top, command=words.yview)
    words.configure(yscrollcommand=slide.set)
    slide.pack(side="right", fill="y")
    words.pack(side="left", fill="both", expand=True)
    words.insert("end", text)
    words.configure(state="disabled")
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
    top.entries, top.save = entries, save
    return top
