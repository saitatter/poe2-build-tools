"""The last scanned stash tab in a window: the price on every item, and everything known about the one under the mouse.

Usage: python -m poe2.items.stash_map [data/stash_open.txt] [--image SCREENSHOT]        (or stash-map.bat)
No AI agent is needed, and nothing is sent to the game. Collect a tab: you press PrintScreen once with the stash open (for the picture)
and Ctrl+C on each item; this window only reads the clipboard and where the mouse is. Price items asks the trade site slowly and fills
in one item after the other, Import character refreshes the build, Settings edits config.json.

"All tabs" lists the items of every tab; To do names what to list, reprice or confirm as sold.
Keys: Ctrl+F search (Enter: in all tabs), arrows the next item, Ctrl+Tab the next tab, Escape lets go of the item and the search.

For one item: Open on trade, choose the modifiers it is compared by, search it again, or copy the price note for the game.
Price check: every item you copy with Ctrl+C is priced, also one that is in no tab. Tabs are kept side by side.

Hover: details of the item. Click: keep them on screen, click again to let go. With an item kept you can plan crafting for it and
mark it as listed, sold or withdrawn; rules are learned from what really sold (python -m poe2.trade.sales rules).
"""
import argparse, json, os, re, subprocess, sys, tempfile, time, webbrowser

from PIL import Image

from poe2.core import config
from poe2.items import one, stash, stash_dialogs, stash_hand, stash_icons, stash_jobs, stash_run, stash_tab
from poe2.items.items import is_item, parse
from poe2.items.stash_paint import BACK, COLOURS, MUTED, PRICE, RARITY, TEXT, box_of, font, item_at, paint, tab_picture, words_picture
from poe2.items.stash_tab import GROUPS, LEGEND, SAYS, details, in_group, listed_price, load, matches, money, total, unsure
from poe2.items.triage import DETAILS, OPEN
from poe2.trade.market import Market, MarketError

TITLE = "Stash prices"
PANEL, FIELD, GOLD = "#1c1e23", "#2a2d34", "#d9a441"
TAB, TAB_INK, TAB_ON, TAB_INK_ON = "#35291a", "#b9a780", "#8a6a36", "#fff2c6"  # the stash tabs: leather and parchment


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


class Window:
    def __init__(self, root, path, image=None, details_file=DETAILS):
        import tkinter as tk
        from tkinter import ttk
        self.root, self.path, self.given, self.file = root, path, image, details_file
        self.items, self.rates, self.notes, self.group, self.over, self.pinned = [], {}, [], "All", None, None
        self.stamp, self.due, self.job, self.progress, self.message, self.plans, self.written = None, None, None, None, "", {}, None
        self.board, self.outside = None, None  # what the own job tells others, and a job of stash_run that runs beside the window
        self.asking = None  # the item a plan is asked for
        self.left = []  # items marked as no longer in the tab
        self.base, self.tab, self.files = path, "Tab 1", (path, details_file)  # the tab of the command line, and the file of its prices
        self.wealth_file = os.path.join(os.path.dirname(path), "wealth.json")
        self.single, self.waiting_single, self.checking, self.checked = None, None, False, None
        self.icon_folder, self.icons, self.small = os.path.join(os.path.dirname(path), "icons"), {}, {}
        self.listing, self.sorted_by, self.listening, self.pictures = False, ("price", True), False, {}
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
        for name, command, colour, ink in (("Collect a tab", self.collect, GOLD, "#1a1a1a"), ("Price items", self.price, GOLD, "#1a1a1a"),
                                           ("Price all tabs", self.price_all, FIELD, TEXT), ("Import listings", self.import_listings, FIELD, TEXT),
                                           ("Stop", self.stop, FIELD, TEXT), ("Price check", self.price_check, FIELD, TEXT),
                                           ("To do", self.to_do, FIELD, TEXT), ("More", self.more, FIELD, TEXT)):
            self.actions[name] = button(actions, name, command, colour, ink, side="left", padx=(6, 0), pady=8)
        self.status = tk.StringVar()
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
        view = tk.Frame(root, background=PANEL)
        view.pack(side="top", fill="x")
        tk.Label(view, text="Search", background=PANEL, foreground=MUTED).pack(side="left", padx=(8, 4), pady=(0, 8))
        self.find = tk.StringVar()
        self.field = tk.Entry(view, textvariable=self.find, width=22, background=FIELD, foreground=TEXT, insertbackground=TEXT, relief="flat")
        self.field.pack(side="left", ipady=4, pady=(0, 8))
        self.field.bind("<Return>", lambda _: self.find.get().strip() and self.open_tab(stash_jobs.ALL))
        self.find.trace_add("write", lambda *_: self.redraw())
        self.shape = button(view, "Show as list", self.toggle_list, side="left", padx=8, pady=(0, 8))
        self.total = tk.Label(view, textvariable=self.status, background=PANEL, foreground=GOLD, font=("Segoe UI", 11))
        self.total.pack(side="left", padx=8, pady=(0, 8))
        side = tk.Frame(root, background=PANEL, width=430)
        side.pack(side="right", fill="y")
        side.pack_propagate(False)
        self.plan = button(side, "Plan crafting", self.ask, GOLD, "#1a1a1a", side="bottom", fill="x", padx=12, pady=(4, 12))
        marks = tk.Frame(side, background=PANEL)
        marks.pack(side="bottom", fill="x", padx=12)
        self.marks = {state: button(marks, text, lambda state=state: self.note(state), side="left", expand=True, fill="x", padx=2)
                      for state, text in (("listed", "Listed for..."), ("sold", "Sold for..."), ("withdrawn", "Withdrawn"), ("undo", "Undo"))}
        tools = tk.Frame(side, background=PANEL)
        tools.pack(side="bottom", fill="x", padx=12, pady=(0, 4))
        self.tools = {key: button(tools, text, command, side="left", expand=True, fill="x", padx=2)
                      for key, text, command in (("page", "Open on trade", self.open_page), ("mods", "Modifiers...", self.choose_mods),
                                                 ("again", "Search again", self.search_again), ("note", "Copy note", self.copy_note))}
        slide = tk.Scrollbar(side)
        slide.pack(side="right", fill="y")
        self.words = tk.Text(side, wrap="word", background=PANEL, foreground=TEXT, relief="flat", borderwidth=0, padx=14, pady=10, cursor="arrow",
                             font=("Segoe UI", 10), yscrollcommand=slide.set, state="disabled", highlightthickness=0)
        self.words.pack(side="left", fill="both", expand=True)
        slide.configure(command=self.words.yview)
        for style, colour, letters, above in (("title", TEXT, ("Segoe UI", 14, "bold"), 0), ("big", TEXT, ("Segoe UI", 11, "bold"), 8), ("plain", TEXT, None, 1),
                                              ("head", GOLD, ("Segoe UI", 9, "bold"), 12), ("good", "#8fdc8f", None, 1), ("bad", "#ff9a80", None, 1), ("quiet", MUTED, None, 1)):
            self.words.tag_configure(style, foreground=colour, spacing1=above, **({"font": letters} if letters else {}))
        # the tabs side by side above the items, as in the game's stash; the mouse wheel slides them when there are many
        self.strip = tk.Canvas(root, background=BACK, highlightthickness=0, height=34)
        self.strip.pack(side="top", fill="x", padx=(8, 0))
        self.tab_row = tk.Frame(self.strip, background=BACK)
        self.strip.create_window(0, 0, window=self.tab_row, anchor="nw")
        self.tab_row.bind("<Configure>", lambda _: self.strip.configure(scrollregion=self.strip.bbox("all")))
        self.strip.bind("<MouseWheel>", self.slide_tabs)
        self.tab_buttons = {}
        self.fill_tabs()
        self.canvas = tk.Canvas(root, background=BACK, highlightthickness=0)
        self.canvas.pack(side="left", fill="both", expand=True)
        self.canvas.bind("<Configure>", lambda _: self.redraw())
        self.canvas.bind("<Motion>", self.hover)
        self.canvas.bind("<Leave>", lambda _: self.look(None))
        self.canvas.bind("<Button-1>", self.pin)
        self.canvas.bind("<Button-3>", self.context)
        self.canvas.bind("<MouseWheel>", lambda event: self.words.yview_scroll(-1 if event.delta > 0 else 1, "pages"))
        self.list = tk.Frame(root, background=BACK)
        style = ttk.Style(root)
        style.configure("Stash.Treeview", background=BACK, fieldbackground=BACK, foreground=TEXT, rowheight=24, font=("Segoe UI", 10))
        # on Windows tk 8.6.9 paints every row in the theme's colour unless its own "not selected" entry is taken out
        inherited = [state for state in style.map("Treeview", "foreground") if state[:2] != ("!disabled", "!selected")]
        style.map("Stash.Treeview", background=[("selected", FIELD)], foreground=inherited)
        self.rows = ttk.Treeview(self.list, style="Stash.Treeview", columns=("item", "class", "verdict", "tab"), displaycolumns=("item", "class", "verdict"), show="tree headings", selectmode="browse")
        # the price is the first column: the only one that can hold the icon of the orb
        for column, key, width in (("#0", "price", 180), ("item", "item", 270), ("class", "class", 130), ("verdict", "verdict", 160), ("tab", "tab", 90)):
            self.rows.heading(column, text=key.title(), command=lambda key=key: self.sort_by(key))
            self.rows.column(column, width=width, anchor="w")
        along = ttk.Scrollbar(self.list, command=self.rows.yview)
        self.rows.configure(yscrollcommand=along.set)
        along.pack(side="right", fill="y")
        self.rows.pack(side="left", fill="both", expand=True)
        self.rows.bind("<<TreeviewSelect>>", self.picked)
        self.rows.bind("<Button-3>", self.context_row)
        self.rows.bind("<Double-Button-1>", lambda _: self.show_in_tab())
        self.todo = None  # the to do window
        for keys, what in (("<Control-f>", self.to_search), ("<Escape>", self.let_go), ("<Control-Tab>", lambda _: self.next_tab(1)),
                           ("<Control-Shift-Tab>", lambda _: self.next_tab(-1))):
            root.bind(keys, what)
        for key, step in (("Left", (0, -1)), ("Right", (0, 1)), ("Up", (-1, 0)), ("Down", (1, 0))):
            root.bind("<%s>" % key, lambda event, step=step: self.step(event, step))
        root.protocol("WM_DELETE_WINDOW", self.close)
        self.watch()

    # -- what is on disk
    def homes(self):
        """[(name, scan file, file of its prices)] of the tabs that are shown: the open one or all."""
        if self.tab != stash_jobs.ALL:
            return [(self.tab, self.path, self.file)]
        return [(name, path, prices or self.files[1]) for name, (path, prices) in stash_jobs.tabs(self.base).items()]

    def saved(self):
        from poe2.items.stash_grid import picture_beside
        files = [p for _, path, prices in self.homes() for p in (path, prices, picture_beside(path))] + [stash_jobs.sales.FILE]  # an agent marks sales too
        return [os.path.getmtime(p) if os.path.exists(p) else 0 for p in files]

    def read(self):
        try:
            items, rates, notes, left = [], {}, [], []
            for home in self.homes():
                inside, known, said = load(*home[1:])
                items += [dict(item, home=home) for item in inside]
                rates, notes = rates if rates.get("divine") else known, notes + said
                left += [entry + (home[1],) for entry in stash_tab.gone(home[1])]
            if self.tab == stash_jobs.ALL:
                notes = []  # the list says it for each item
                picture, grid = getattr(self, "picture", None), getattr(self, "grid", None)
            else:
                picture, grid = tab_picture(self.path, items, self.given)
            stash_jobs.learn(items, rates)
            self.left = sorted(left)
        except (OSError, ValueError, KeyError) as error:
            self.notes = ["cannot read the scan: %s" % error]
            return False
        if not self.pricing():  # left behind by a pricing that was stopped
            for item in items:
                item["state"] = "waiting" if item["state"] == "working" else item["state"]
        if self.checked:
            stash_jobs.learn([self.checked], rates)
        same = lambda old: next((i for i in items if old and (i["cell"], i["text"], i["home"][0]) == (old["cell"], old["text"], old.get("home", ("",))[0])), None)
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
        if self.orbs():
            from PIL import ImageTk
            self.total_picture = ImageTk.PhotoImage(words_picture([(self.status.get(), GOLD)], self.orbs(), font(15)), master=self.root)
            self.total.configure(image=self.total_picture)

    # -- jobs
    def say(self, text):
        self.message = text
        self.controls()

    def pricing(self):
        """Whether this tab is being priced, by the window or beside it."""
        beside = self.outside
        return bool(self.job and self.job.kind == "price" or beside and beside["kind"] == "price" and (self.tab == stash_jobs.ALL or self.tab in beside["steps"]))

    def start(self, kind, command):
        if self.job:
            return False
        self.outside = stash_jobs.running()
        if self.outside:
            self.controls()
            return False
        self.board = stash_jobs.Board("the stash window", kind, [self.tab])
        self.job, self.progress, self.message = stash_jobs.Job(kind, command), stash_jobs.Progress(), ""
        self.controls()
        return True

    def collect(self):
        """Starts and ends collecting by hand."""
        if self.job or self.outside:
            return
        if self.hand:
            return self.collected()
        if self.tab == stash_jobs.ALL:
            return self.say("open the tab to collect first, or a new one with +")
        self.checking = False
        self.hand = stash_hand.Collector(self.path, (self.root.winfo_screenwidth(), self.root.winfo_screenheight()))
        self.copied, self.stamp, self.pinned = stash_hand.clipboard_change(), None, None
        self.say("In the game, with the stash open: press PrintScreen (for the picture), then Ctrl+C on each item.")
        self.listen()

    def listen(self):
        """One change of the clipboard is one key press of the user; it is read once. Runs while collecting or price checking."""
        if self.listening:
            return
        if not (self.hand or self.checking):
            return
        change = stash_hand.clipboard_change()
        if change != self.copied:
            content = stash_hand.clipboard()
            if content is not None:  # otherwise another program holds it: try again
                self.copied = change
                if self.hand:
                    said = self.hand.take(content, stash_hand.cursor())
                    if said:
                        self.say(said)
                elif isinstance(content, str) and is_item(content.replace("\r\n", "\n").strip()):
                    self.price_one({"text": content.replace("\r\n", "\n").strip()})
        self.listening = True
        self.root.after(100, self.listen_again)

    def listen_again(self):
        self.listening = False
        self.listen()

    def collected(self):
        hand, self.hand, self.stamp = self.hand, None, None
        if not hand.finish():
            return self.say("nothing was copied; the earlier list is back")
        self.say("%d items collected" % len(hand.items))
        if stash_jobs.options()["price_after_collecting"] and self.read():
            self.price()

    def import_listings(self):
        """What is in the public tabs, from the trade site."""
        from tkinter import simpledialog
        if self.job or self.hand or self.outside:
            return
        account = stash_jobs.settings().get("account")
        if not account:
            account = (simpledialog.askstring("Import listings", "Your account name, as the site shows it (Name#1234).\n"
                                              "Only public tabs can be seen.", parent=self.root) or "").strip()
            if not account:
                return
            try:
                stash_jobs.save_account(account)
            except (ValueError, OSError) as error:
                return self.say(str(error))
        self.imported = None
        self.start("public", stash_jobs.public_command(account, self.base))

    def listings_read(self, job):
        found = self.imported
        if job.failed or not found:
            self.message = "import failed: " + job.last_line()
            return
        if not found["tabs"]:
            self.message = "the site shows no listing of this account: is a tab public, and is the league right?"
            return
        if self.tab not in found["tabs"]:
            self.open_tab(sorted(found["tabs"])[0])
        self.message = stash_jobs.imported_words(found)

    def price(self):
        if self.tab == stash_jobs.ALL:
            return self.price_all()
        if not self.items:
            return self.say("nothing to price: scan the stash first")
        self.start("price", stash_jobs.price_command(self.path, stash_jobs.options(), self.file))

    def price_all(self):
        """Every tab with items that are not priced yet, together, beside the window: the tabs can be looked at meanwhile."""
        if self.job or self.hand or self.single:
            return
        try:
            stash_run.start("price", by="Price all tabs", base=self.base)
        except (ValueError, OSError) as error:
            return self.say(str(error))
        self.message = ""
        self.beside()
        self.controls()

    def beside(self):
        """Follows a job that an agent or Price all tabs started."""
        before, self.outside = self.outside, None if self.job else stash_jobs.running()
        if before and not self.outside:
            state = stash_jobs.last_board()
            self.message = (state.get("says") or "it ended without a message") if state.get("id") == before["id"] else ""
            self.fill_tabs()
            self.stamp = None
        return bool(before or self.outside)

    def refresh(self):
        self.start("import", stash_jobs.import_command())

    def ask(self):
        """sell_plan for the kept item: it loads Path of Building and waits for the limits of the trade site."""
        item = self.current()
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
            reading = self.job.kind == "public"
            self.job, self.message = None, ("stopped; what was read is kept, Import listings reads the rest first" if reading
                                            else "stopped; what was priced is kept, Price items goes on from there")
            self.board.end(True, "stopped in the window; " + ("what was read is kept" if reading else "what was priced is kept"))
            self.stamp = None
            self.controls()
        elif self.outside:
            stash_jobs.ask_to_stop()

    def follow(self):
        self.follow_single()
        job = self.job
        if not job:
            if self.beside():
                self.controls()
            return
        if self.board.asked_to_stop():
            return self.stop()
        self.board.post(done=self.progress.done, total=self.progress.total, words=self.progress.words())
        for event in job.events():
            if event["phase"] == "imported":
                self.imported = event
            elif event["phase"] == "saved":
                self.fill_tabs()  # a tab may be new
            else:
                self.progress.take(event)
        if job.over:
            self.job = None
            self.finished(job)
            self.board.end(job.failed, self.message)
        self.controls()

    def finished(self, job):
        self.stamp = None  # read the files again, also to settle items left as "working"
        if job.kind == "price" and not job.failed and self.read():
            stash_jobs.snapshot(self.wealth_file, self.tab, stash_tab.selling(self.items))
        if job.kind == "price":
            self.message = "pricing failed: " + job.last_line() if job.failed else "all items are done"
        elif job.kind == "public":
            self.listings_read(job)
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
        for name in ("Price items", "Price all tabs", "Import listings"):
            self.actions[name].configure(state="disabled" if job or self.hand or self.outside else "normal")
        self.actions["Collect a tab"].configure(state="disabled" if job or self.outside else "normal", text="Done collecting" if self.hand else "Collect a tab")
        self.actions["Stop"].configure(state="normal" if job or self.outside else "disabled")
        self.actions["Price check"].configure(state="disabled" if self.hand else "normal", text="Stop price check" if self.checking else "Price check")
        if job and job.kind == "price":
            share = 100 * self.progress.done / self.progress.total if self.progress.total else 0
            self.bar.configure(mode="determinate", value=share)
            self.doing.set(self.progress.words())
        elif job:
            self.bar.configure(mode="indeterminate")
            self.bar.step(8)
            if job.kind == "public":
                return self.doing.set(self.progress.words())
            self.doing.set({"import": "importing the character", "plan": "planning, the trade site is asked slowly"}[job.kind] + " | " + stash_jobs.clock(time.time() - self.progress.began))
        elif self.outside and not self.single:
            state = self.outside
            self.bar.configure(mode="determinate", value=100 * state["done"] / state["total"] if state["total"] else 0)
            self.doing.set("%s: %s" % (state["by"], stash_jobs.board_words(state)))
        elif self.hand or self.checking or self.single:
            self.bar.configure(mode="determinate", value=0)
            self.doing.set(self.message)
        else:
            done = sum(i.get("state", "done") == "done" for i in self.items)
            self.bar.configure(mode="determinate", value=100 * done / len(self.items) if self.items else 0)
            self.doing.set(" | ".join(filter(None, ["%d of %d priced" % (done, len(self.items)) if self.items else "", self.message])))
        self.planning()

    # -- sales
    def note(self, state, item=None, leaves=False):
        item = item or self.current()
        if not item:
            return
        if state not in ("listed", "sold"):
            return self.marked(item, state)
        suggested = (item.get("mark") or {}).get("asked") or item["worth"]
        self.asking_price = stash_dialogs.price_window(self.root, "%s for" % state.title(), item["title"], suggested, self.rates,
                                                       lambda price: self.marked(item, state, price) and leaves and self.gone(item, "sold"))

    def marked(self, item, state, price=None, rates=None):
        try:
            stash_jobs.mark(rates or self.rates, item, state, price)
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
            if self.tab == stash_jobs.ALL:
                menu.add_command(label="Show it in its tab", command=lambda: self.show_in_tab(item))
            if item.get("mark"):
                menu.add_command(label="Withdrawn", command=lambda: self.note("withdrawn", item))
        if self.left:
            menu.add_command(label="Bring back the last one taken off", command=self.bring_back)
        return menu

    def gone(self, item, how):
        if stash_tab.take_out(item["home"][1], item["cell"], how):
            self.pinned = self.over = None
            self.reread("%s: %s, off the tab" % (item["title"], how))

    def bring_back(self):
        if not self.left:
            return
        _, how, cell, path = self.left[-1]
        if not stash_tab.bring_back(path):
            return
        self.reread("brought back")
        item = next((i for i in self.items if tuple(i["cell"][:2]) == cell[:2] and i["home"][1] == path), None)
        if how == "sold" and item and item.get("mark"):  # it was not sold after all
            self.marked(item, "undo")

    def reread(self, message):
        self.read()
        self.stamp, self.message = self.saved(), message
        self.choose(self.group)

    # -- the icons of the orbs
    def orbs(self):
        """The pictures of the orbs, looked for again while some are missing."""
        if len(self.icons) < len(stash_icons.ORBS):
            self.icons = stash_icons.load(self.icon_folder)
        return self.icons

    def panel_icons(self):
        from PIL import ImageTk
        for word, picture in self.orbs().items():
            if word not in self.small:
                self.small[word] = ImageTk.PhotoImage(picture.resize((17, 17), Image.LANCZOS), master=self.root)
        return self.small

    # -- one item
    def current(self):
        return self.pinned or self.checked

    def open_page(self, chosen=None):
        item = self.current()
        if not item:
            return
        try:
            webbrowser.open(one.link(Market(), parse(item["text"]), chosen))
        except (MarketError, OSError) as error:
            self.say(str(error))

    def choose_mods(self):
        item = self.current()
        if not item:
            return
        try:
            choices = one.choices(Market(), parse(item["text"]))
        except (MarketError, OSError) as error:
            return self.say(str(error))
        if not choices:
            return self.say("the trade site cannot search for any modifier of this item")
        self.asking_mods = stash_dialogs.mods_window(self.root, item["title"], choices, lambda chosen: self.price_one(item, chosen),
                                                     lambda chosen: self.open_page(chosen))

    def search_again(self):
        item = self.current()
        if item:
            self.price_one(item)

    def price_one(self, item, chosen=None):
        """item: one of the tab, or what was copied ({"text"} is enough). One search at a time; the last one asked waits."""
        if self.single:
            self.waiting_single = item, chosen
            return
        files = []
        for content in (item["text"], None if chosen is None else json.dumps(chosen)):
            if content is None:
                files.append(None)
                continue
            handle, name = tempfile.mkstemp(suffix=".txt")
            with os.fdopen(handle, "w", encoding="utf-8") as f:
                f.write(content)
            files.append(name)
        inside = next((i["home"][2] for i in self.items if i["text"] == item["text"]), None)  # the file its price is written in
        self.single = stash_jobs.Job("one", stash_jobs.one_command(files[0], files[1], inside))
        self.single_of = inside, [f for f in files if f], item["text"]
        self.say("searching the trade site for %s" % item.get("title", "the copied item"))

    def follow_single(self):
        job = self.single
        if not job:
            return
        inside, files, asked = self.single_of
        for event in job.events():
            if event["phase"] == "limit":
                self.message = "waiting %s for the trade site limit" % stash_jobs.clock(event["wait"])
            elif event["phase"] == "result":
                entry = event["item"]
                if inside:
                    self.read()
                    self.stamp = self.saved()
                    # show it, also when it was only copied and not the one in the panel
                    self.checked = None
                    self.pinned = next((i for i in self.items if i["text"] == asked), self.pinned)
                else:
                    self.pinned, self.checked = None, entry
                    stash_jobs.learn([entry], self.rates)
                self.message = "%s: %s" % (entry["title"], money(entry["worth"], self.rates) if entry["worth"] is not None else "no price")
                self.choose(self.group)
        if job.over:
            self.single = None
            if job.failed:
                self.message = "no price: " + job.last_line()
            for name in files:
                os.remove(name)
            if self.waiting_single:
                (item, chosen), self.waiting_single = self.waiting_single, None
                self.price_one(item, chosen)
        self.controls()

    def price_check(self):
        """While on, every item copied with Ctrl+C is priced."""
        if self.hand:
            return
        self.checking = not self.checking
        if self.checking:
            self.copied = stash_hand.clipboard_change()  # not what was copied before
            self.say("price check: hover an item in the game and press Ctrl+C")
            self.listen()
        else:
            self.say("price check is off")

    def copy_note(self):
        item = self.current()
        value = item and ((item.get("learned") or {}).get("price") or item.get("worth"))
        if value is None:
            return
        self.copy_text(stash_jobs.price_note(value, self.rates))

    def copy_text(self, note):
        self.root.clipboard_clear()
        self.root.clipboard_append(note)
        self.say("copied \"%s\": paste it in the price field of the item" % note)

    # -- tabs
    def busy(self):
        """Whether what runs keeps the tab open. An import of the public tabs does not: its items can be looked at as they come."""
        return bool(self.job and self.job.kind != "public" or self.hand or self.single)

    def open_tab(self, name):
        if self.busy():
            return self.say("wait until what is running has ended")
        if name == stash_jobs.ALL:
            self.tab = name
        else:
            path, prices = stash_jobs.tabs(self.base)[name]
            self.tab, self.path, self.file = name, path, prices or self.files[1]
        self.fill_tabs()
        self.lay()
        self.pinned = self.over = self.checked = None
        self.stamp, self.message = None, ""
        if self.read():
            self.stamp = self.saved()
        self.choose(self.group)

    def fill_tabs(self):
        """One button for each tab, in the look of the game's stash tabs, and "+" for a new one."""
        names = [stash_jobs.ALL] + list(stash_jobs.tabs(self.base))
        if names != list(self.tab_buttons):
            for child in self.tab_row.winfo_children():
                child.destroy()
            self.tab_buttons = {}
            for name in names:
                label = name[len("public "):] + "  (public)" if name.startswith("public ") else name
                self.tab_buttons[name] = self.tab_button(label, lambda name=name: self.open_tab(name))
            self.new = self.tab_button("+", self.new_tab)
        for name, button in self.tab_buttons.items():
            here = name == self.tab
            button.configure(background=TAB_ON if here else TAB, foreground=TAB_INK_ON if here else TAB_INK)

    def tab_button(self, text, command):
        made = flat_button(self.tab_row, text, command, TAB, TAB_INK)
        made.configure(font=("Palatino Linotype", 10, "bold"), padx=16, pady=3)
        made.pack(side="left", padx=(0, 2), anchor="s")
        made.bind("<MouseWheel>", self.slide_tabs)
        return made

    def slide_tabs(self, event):
        if self.tab_row.winfo_reqwidth() > self.strip.winfo_width():
            self.strip.xview_scroll(-1 if event.delta > 0 else 1, "units")

    def new_tab(self):
        from tkinter import simpledialog
        if self.busy():
            return self.say("wait until what is running has ended")
        name = simpledialog.askstring("New tab", "A name for the tab:", parent=self.root)
        if name is None:
            return
        try:
            self.open_tab(stash_jobs.new_tab(self.base, name))
        except (ValueError, OSError) as error:
            self.say(str(error))

    def wealth(self):
        rows = stash_jobs.sales.Ledger(stash_jobs.LocalMarket(self.rates)).rows
        listed, sold = stash_jobs.wealth(self.wealth_file, rows)
        self.chart = stash_dialogs.wealth_window(self.root, listed, sold, self.rates.get("divine"), (BACK, TEXT, GOLD, COLOURS["SELL"]))

    # -- the list
    def as_list(self):
        return self.listing or self.tab == stash_jobs.ALL  # there is no picture of all tabs together

    def toggle_list(self):
        self.listing = not self.listing
        self.lay()
        self.redraw()

    def lay(self):
        """Shows the list or the picture."""
        everything = self.tab == stash_jobs.ALL
        shown, hidden = (self.list, self.canvas) if self.as_list() else (self.canvas, self.list)
        hidden.pack_forget()
        shown.pack(side="left", fill="both", expand=True)
        self.rows.configure(displaycolumns=("item", "tab", "class", "verdict") if everything else ("item", "class", "verdict"))
        self.shape.configure(text="Show the picture" if self.as_list() else "Show as list", state="disabled" if everything else "normal")

    def show_in_tab(self, item=None):
        """Opens the tab an item of the list is in, with the item kept."""
        item = item or self.pinned
        if not item or self.tab != stash_jobs.ALL:
            return
        self.open_tab(item["home"][0])
        if self.tab != stash_jobs.ALL:  # not while something runs
            self.keep(next((i for i in self.items if (i["cell"], i["text"]) == (item["cell"], item["text"])), None))

    # -- keys
    def to_search(self, _=None):
        self.field.focus_set()
        self.field.select_range(0, "end")
        return "break"

    def let_go(self, _=None):
        if self.find.get():
            self.find.set("")
        else:
            self.checked = None
            self.keep(None)
        self.root.focus_set()

    def next_tab(self, by):
        names = list(self.tab_buttons)
        self.open_tab(names[(names.index(self.tab) + by) % len(names)])
        return "break"

    def step(self, event, step):
        """An arrow key: the nearest item in that direction. The search field and the list have their own use for the arrows."""
        if self.as_list() or event.widget in (self.field, self.rows):
            return
        middle = lambda item: (item["cell"][0] + item["cell"][2] / 2, item["cell"][1] + item["cell"][3] / 2)
        found = [i for i in self.items if self.shown(i)]
        if self.pinned:
            row, column = middle(self.pinned)
            away = {id(i): (middle(i)[0] - row, middle(i)[1] - column) for i in found}
            along = lambda i: away[id(i)][0] * step[0] + away[id(i)][1] * step[1]
            aside = lambda i: abs(away[id(i)][0] * step[1]) + abs(away[id(i)][1] * step[0])
            found = sorted((i for i in found if along(i) > 0.25), key=lambda i: along(i) + 2 * aside(i))
        if found:
            self.checked = None
            self.keep(found[0])

    def keep(self, item):
        self.pinned = item
        self.redraw()
        self.tell()

    # -- what to do
    def to_do(self):
        if self.todo and self.todo.winfo_exists():
            self.todo.fill()
            return self.todo.lift()
        self.todo = stash_dialogs.to_do_window(self.root, lambda: stash.to_do(self.base, self.files[1]), stash.to_do_words, stash.TO_DO, self.settle, (BACK, PANEL, TEXT, MUTED, GOLD))

    def settle(self, row, what):
        if what == "show":
            self.open_tab(row["tab"])
            if self.tab == row["tab"]:
                self.keep(next((i for i in self.items if (i["cell"], i["text"]) == (row["item"]["cell"], row["item"]["text"])), None))
        elif what == "note":
            self.copy_text(stash_jobs.price_note(row["price"], row["rates"]))
        elif what == "done":
            self.marked(row["item"], "listed", "%.2f exalted" % row["price"], row["rates"])
        elif what == "not":
            stash.settle(self.base, row["left"], False)
        else:
            def sold(price):
                try:
                    stash.settle(self.base, row["left"], True, price, row["rates"])
                except ValueError as error:
                    return self.say(str(error))
                self.todo.fill()
            self.asking_price = stash_dialogs.price_window(self.todo, "Sold for", row["title"], row["price"], row["rates"], sold)

    def more(self):
        """What is needed now and then."""
        import tkinter as tk
        self.menu = menu = tk.Menu(self.root, tearoff=False)
        free = "disabled" if self.job or self.hand or self.outside else "normal"
        menu.add_command(label="Import character", command=self.refresh, state=free)
        menu.add_command(label="Sales and rules", command=self.history)
        menu.add_command(label="Wealth", command=self.wealth)
        menu.add_command(label="Settings", command=lambda: stash_dialogs.settings_window(self.root, lambda: self.say("settings saved")))
        button = self.actions["More"]
        menu.post(button.winfo_rootx(), button.winfo_rooty() + button.winfo_height())

    def sort_by(self, key):
        self.sorted_by = key, not self.sorted_by[1] if self.sorted_by[0] == key else key == "price"
        self.redraw()

    def fill_list(self):
        key, down = self.sorted_by
        order = {"tab": lambda i: i["home"][0], "item": lambda i: i["title"].lower(), "class": lambda i: i["class"], "price": lambda i: i["worth"] or -1,
                 "verdict": lambda i: SAYS[i["verdict"]]}[key]
        found = sorted((n for n, item in enumerate(self.items) if self.shown(item)), key=lambda n: order(self.items[n]), reverse=down)
        self.rows.delete(*self.rows.get_children())
        from PIL import ImageTk
        icons = self.panel_icons()
        if len(self.pictures) > 1000:
            self.pictures = {}
        letters = font(14)
        for n in found:
            item = self.items[n]
            price = money(item["worth"], self.rates, True) + ("?" if unsure(item) else "") if item["worth"] is not None else "no price"
            listed = "   listed " + money(listed_price(item), self.rates, True) if listed_price(item) else ""
            shown = {"text": price + listed}
            if icons:  # number and icon, as on the picture
                parts = [(price, RARITY.get(item["rarity"], TEXT)), (listed, COLOURS["EQUIP"])]
                drawn = tuple(parts), len(icons)
                if drawn not in self.pictures:  # many items have the same price, and a search writes the list at every key
                    self.pictures[drawn] = ImageTk.PhotoImage(words_picture(parts, self.orbs(), letters), master=self.root)
                shown = {"image": self.pictures[drawn]}
            self.rows.insert("", "end", iid=str(n), tags=(item["rarity"],),
                             values=(item["title"], item["class"], SAYS[item["verdict"]].capitalize(), item["home"][0]), **shown)
        for rarity, colour in RARITY.items():
            self.rows.tag_configure(rarity, foreground=colour)
        kept = next((n for n in found if self.items[n] is self.pinned), None)
        if kept is not None:
            self.rows.selection_set(str(kept))

    def picked(self, _=None):
        chosen = self.rows.selection()
        item = self.items[int(chosen[0])] if chosen else None
        if item and item is not self.pinned:
            self.pinned, self.checked = item, None
            self.tell()

    def context_row(self, event):
        row = self.rows.identify_row(event.y)
        if row:
            self.rows.selection_set(row)
            self.picked()
        menu = self.menu_for(self.items[int(row)] if row else None)
        if menu.index("end") is not None:
            menu.tk_popup(event.x_root, event.y_root)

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
        return in_group(item, self.group) and matches(item, self.find.get())

    def redraw(self):
        if self.due is None:
            self.due = self.root.after_idle(self.show)

    def show(self):
        from PIL import ImageTk
        self.due = None
        if self.as_list():
            return self.fill_list()
        size = self.canvas.winfo_width(), self.canvas.winfo_height()
        if getattr(self, "picture", None) is None or min(size) < 100:  # not laid out yet; <Configure> comes with the real size
            return
        view, self.scale, self.at = paint(self.picture, self.grid, self.items, self.rates, size, self.shown, self.pinned, [entry[2] for entry in self.left], self.orbs())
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
        self.checked = None
        self.pinned = None if item is self.pinned else item
        self.redraw()
        self.tell()

    def tell(self):
        """Writes the panel: the kept item, else the price checked one, else the one under the mouse."""
        item = self.current() or self.over
        parts = details(item, self.rates) if item else [("title", "Point at an item"), ("quiet", "Click keeps it here. Mouse wheel: scroll this text.")] + [
            ("quiet", "\nPrices are what sellers ask, not sales.")] + LEGEND
        if item and item["text"] in self.plans:
            parts[3:3] = [("head", "CRAFTING PLAN, ASKED NOW"), ("plain", self.plans[item["text"]])]
        if parts != self.written:  # writing the same again would scroll back to the top
            self.written = parts
            self.words.configure(state="normal")
            self.words.delete("1.0", "end")
            icons = self.panel_icons()
            for style, text in parts:
                done = 0
                for found in PRICE.finditer(text) if icons else ():
                    if found.group(2) in icons:  # the icon instead of the name of the orb
                        self.words.insert("end", text[done:found.end(1)], style)
                        self.words.image_create("end", image=icons[found.group(2)], padx=2)
                        done = found.end()
                self.words.insert("end", text[done:] + "\n", style)
            self.words.configure(state="disabled")
        if item:
            self.words.tag_configure("title", foreground=RARITY.get(item["rarity"], TEXT))
            self.words.tag_configure("big", foreground=COLOURS.get(item["verdict"], TEXT))
        self.planning()

    def planning(self):
        item = self.current()
        can = bool(item) and not self.job and not self.outside and not item["corrupted"] and not item["unidentified"] and item["rarity"] in ("Normal", "Magic", "Rare")
        self.plan.configure(state="normal" if can else "disabled", background=GOLD if can else FIELD,
                            text="Planning..." if self.job and self.job.kind == "plan" else "Plan crafting for this item" if item else "Click an item to plan crafting")
        for state, button in self.marks.items():
            possible = bool(item) and (state != "undo" or bool(item.get("mark")))
            button.configure(state="normal" if possible else "disabled")
        searchable = bool(item) and not item["unidentified"]
        priced = bool(item) and (item.get("worth") is not None or bool((item.get("learned") or {}).get("price")))
        # a tab that is being priced is written by that job
        busy = self.single is not None or bool(self.pricing() and item is self.pinned)
        for key, possible in (("page", searchable), ("mods", searchable and not busy), ("again", searchable and not busy), ("note", priced)):
            self.tools[key].configure(state="normal" if possible else "disabled")

    def restore(self):
        """The place, tab and view the window was closed with."""
        kept = stash_jobs.options()
        if kept.get("tab") in list(self.tab_buttons):
            self.open_tab(kept["tab"])
        if kept.get("list"):
            self.toggle_list()
        place = re.fullmatch(r"(\d+)x(\d+)\+(-?\d+)\+(-?\d+)", str(kept.get("place", "")))
        if place and on_screen(*map(int, place.groups())):
            self.root.geometry(kept["place"])
        if kept.get("whole") and os.name == "nt":
            self.root.state("zoomed")

    def left_as(self):
        whole = self.root.state() == "zoomed"
        if whole:
            self.root.state("normal")
            self.root.update_idletasks()
        try:
            stash_jobs.remember(place=self.root.geometry(), whole=whole, tab=self.tab, list=self.listing)
        except OSError:
            pass  # it opens in the usual place

    def close(self):
        self.left_as()
        if self.single:
            self.single.stop()
        if self.job:
            self.job.stop()
            self.board.end(True, "the window was closed; what was priced is kept")
        self.root.destroy()


def on_screen(width, height, x, y):
    """Whether the title bar of a window at this place could be reached: a screen may be gone since."""
    if os.name != "nt":
        return True
    import ctypes
    left, top, across, down = (ctypes.windll.user32.GetSystemMetrics(n) for n in (76, 77, 78, 79))  # all screens together
    return left <= x + width / 2 <= left + across and top - 10 <= y <= top + down - 60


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
    window = Window(root, path, args.image)
    if path == OPEN and not args.image:
        window.restore()
    stash_icons.fetch_later(window.icon_folder)
    root.mainloop()


if __name__ == "__main__":
    main()
