"""The smaller pages: what to do, wealth, sales and settings."""
import os, subprocess, time

from PyQt6.QtCore import QPointF, QRectF, Qt
from PyQt6.QtGui import QColor, QGuiApplication, QKeySequence, QPainter, QPen
from PyQt6.QtWidgets import QCheckBox, QComboBox, QHBoxLayout, QKeySequenceEdit, QLineEdit, QPlainTextEdit, QScrollArea, QVBoxLayout, QWidget

from poe2.app import dialogs
from poe2.app.look import BAD, EDGE, GOLD, GOOD, button, card, label, with_orbs
from poe2.app.session import Session
from poe2.core import builds, config, program
from poe2.items import estimates, sold, stash, stash_jobs, stash_tab
from poe2.items.stash_paint import COLOURS, MUTED

MOST_LINES = 60  # in the to do list


def page(title, about):
    """(widget, layout) of a page with a heading."""
    made = QWidget()
    made.setObjectName("page")
    inside = QVBoxLayout(made)
    inside.setContentsMargins(24, 20, 24, 16)
    inside.setSpacing(8)
    inside.addWidget(label(title, "title"))
    inside.addWidget(label(about, "quiet", wrap=True))
    return made, inside


def scrolled(inside):
    """The layout of a part that scrolls."""
    around, holder = QScrollArea(), QWidget()
    around.setWidgetResizable(True)
    around.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
    holder.setObjectName("page")
    rows = QVBoxLayout(holder)
    rows.setContentsMargins(0, 6, 10, 6)
    around.setWidget(holder)
    inside.addWidget(around, 1)
    return rows


class ToDo:
    """What to do with the items, a card each. Every button does it at once and the list is written again."""

    def __init__(self, tabs, go):
        """tabs: the stash page; go(name): opens a page"""
        self.tabs, self.go, self.lines, self.dialog = tabs, go, [], None
        self.widget, inside = page("To do", "What to list, what is priced far from its estimate, and what left your public tabs since the last import.")
        self.rows = scrolled(inside)

    def fill(self):
        while self.rows.count():
            old = self.rows.takeAt(0).widget()
            if old:
                old.deleteLater()
        self.lines, last = [], None
        found = stash.to_do(self.tabs.base, self.tabs.files[1])
        for row in found[:MOST_LINES]:
            gone, back = row["do"] == "sold?", row["do"] == "withdrawn"
            head = "NOT IN YOUR PUBLIC TABS ANY MORE" if gone else "TAKEN BACK: NOT AMONG YOUR SALES ON THE TRADE SITE" if back else "PRICES, THE MOST MONEY FIRST"
            if head != last:
                self.rows.addWidget(label(head, "head"))
            last = head
            line = card()
            across = QHBoxLayout(line)
            text = QVBoxLayout()
            text.setSpacing(1)
            text.addWidget(label(row["title"], "strong"))
            says = label("<span style='color:%s'>%s</span>: %s &nbsp;|&nbsp; %s" % (
                {"list": COLOURS["SELL"], "sold?": COLOURS["EQUIP"]}.get(row["do"], COLOURS["CHECK"]), stash.TO_DO[row["do"]],
                with_orbs(stash.to_do_words(row), self.tabs.icon_folder, self.tabs.orbs()), row["tab"]), "quiet")
            text.addWidget(says)
            across.addLayout(text, 1)
            choices = (("Sold for...", "sold", "sold", "Records the sale."), ("Not sold", "not", "withdrawn", "You moved it or took it back: it leaves this list.")) if gone else (
                ("It was sold for...", "sold", "sold", "Records the sale instead: a trade with a player directly is not in the history of the site."),
                ("Right", "not", "check", "Takes it off this list now. On its own it goes after a week.")) if back else (
                ("Show", "show", "show", "Opens the item in its tab."), ("Copy price", "note", "copy", "Copies the price note, to paste in the game."),
                ("Done, it is listed", "done", "check", "Records that you listed it at this price: it leaves this list."))
            line.buttons = {what: button(words, glyph, help, lambda row=row, what=what: self.settle(row, what)) for words, what, glyph, help in choices}
            for made in line.buttons.values():
                across.addWidget(made)
            self.rows.addWidget(line)
            self.lines.append(line)
        if not found:
            self.rows.addWidget(label("Nothing to do: what is worth selling is listed near its estimate, or not priced yet.", "quiet"))
        elif len(found) > MOST_LINES:
            self.rows.addWidget(label("%d more, after these" % (len(found) - MOST_LINES), "quiet"))
        self.rows.addStretch(1)

    def settle(self, row, what):
        if what == "show":
            self.go("stash")
            return self.tabs.open_item(row["tab"], row["item"])
        if what == "note":
            return self.tabs.copy_text(stash_jobs.price_note(row["price"], row["rates"]))
        if what == "done":
            self.tabs.marked(row["item"], "listed", "%.2f exalted" % row["price"], row["rates"])
        elif what == "not":
            stash.settle(self.tabs.base, row["left"], False)
        else:
            def sold(price):
                try:
                    stash.settle(self.tabs.base, row["left"], True, price, row["rates"])
                except ValueError as error:
                    self.tabs.say(str(error))
                self.fill()
            self.dialog = dialogs.price_dialog(self.widget.window(), "Sold for", row["title"], row["price"], row["rates"], sold)
            return
        self.fill()


class Chart(QWidget):
    """Two lines over time: what the priced tabs ask together, and everything sold so far."""

    def __init__(self):
        super().__init__()
        self.listed, self.sold, self.divine = [], [], None
        self.setMinimumHeight(320)

    def paintEvent(self, _):
        pen = QPainter(self)
        pen.setRenderHint(QPainter.RenderHint.Antialiasing)
        points = self.listed + self.sold
        if not points:
            pen.setPen(QColor(MUTED))
            pen.drawText(self.rect(), int(Qt.AlignmentFlag.AlignCenter), "Nothing yet: price a tab, and record what you sell.")
            return
        top = max(v for _, v in points)
        unit, per = ("div", self.divine) if self.divine and top >= self.divine else ("ex", 1.0)
        start, end, high = min(t for t, _ in points), max(t for t, _ in points), top / per or 1
        left, right, up, down = 80, self.width() - 30, 50, self.height() - 40
        at = lambda t, v: QPointF(left + (right - left) * ((t - start) / (end - start) if end > start else 0.5), down - (down - up) * v / per / high)
        for share in (0, 0.25, 0.5, 0.75, 1):
            y = down - (down - up) * share
            pen.setPen(QColor(EDGE))
            pen.drawLine(QPointF(left, y), QPointF(right, y))
            pen.setPen(QColor(MUTED))
            pen.drawText(QRectF(0, y - 10, left - 10, 20), int(Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter), "%.3g %s" % (high * share, unit))
        for moment, side in ((start, Qt.AlignmentFlag.AlignLeft), (end, Qt.AlignmentFlag.AlignRight)):
            pen.drawText(QRectF(left, down + 8, right - left, 20), int(side), time.strftime("%d %b %H:%M", time.localtime(moment)))
        for n, (name, series, colour) in enumerate((("Asked for the tabs, as last priced", self.listed, GOLD), ("Sold so far", self.sold, COLOURS["SELL"]))):
            pen.setPen(QPen(QColor(colour), 2))
            spots = [at(t, v) for t, v in series]
            for one, other in zip(spots, spots[1:]):
                pen.drawLine(one, other)
            pen.setBrush(QColor(colour))
            for spot in spots:
                pen.drawEllipse(spot, 3, 3)
            pen.drawText(QPointF(left + n * 330, 24), "%s: %.3g %s" % (name, series[-1][1] / per if series else 0, unit))


class Wealth:
    def __init__(self, tabs):
        self.tabs, self.chart = tabs, Chart()
        self.widget, inside = page("Wealth", "What your priced tabs ask together over time, and what you have sold. Asking prices, not money you have.")
        inside.addWidget(self.chart, 1)

    def fill(self):
        rows = stash_jobs.sales.Ledger(stash_jobs.LocalMarket(self.tabs.rates)).rows
        self.chart.listed, self.chart.sold = stash_jobs.wealth(self.tabs.wealth_file, rows)
        self.chart.divine = self.tabs.rates.get("divine")
        self.chart.update()


class Sales:
    def __init__(self, tabs):
        self.tabs, self.words = tabs, QPlainTextEdit()
        self.widget, inside = page("Sales", "Your recorded listings and sales, and what they say about your prices. Record them with a right click on an item, or log in below and "
                                              "the app records what the trade site says you sold.")
        self.session, across = Session(self.widget), QHBoxLayout()
        self.about = label("", "quiet", wrap=True)
        self.login = button("Log in", "character", "Opens the login page of pathofexile.com in a window of the app. Once is enough: the login stays on this computer, "
                            "and the app never sees your password.", self.session.login, main=True)
        self.again = button("Read sales now", "again", "Reads your sales from the trade site. On its own the app does it every half hour while it is open.", self.session.ask)
        self.logout = button("Log out", "withdrawn", "Forgets the login of the app. The recorded sales stay.", self.session.logout)
        across.addWidget(self.about, 1)
        for made in (self.login, self.again, self.logout):
            across.addWidget(made)
        inside.addLayout(across)
        self.session.said.connect(self.controls)
        self.session.read.connect(self.arrived)
        self.controls()
        self.words.setReadOnly(True)
        self.words.setStyleSheet("font-family: Consolas; padding: 10px")
        inside.addWidget(self.words, 1)

    def fill(self):
        self.words.setPlainText(stash_jobs.history(self.tabs.rates))
        self.controls()

    def controls(self, *_):
        session = self.session
        signed, last = session.logged_in(), session.state.get("last")
        self.about.setText(" | ".join(filter(None, [
            "Sales are recorded on their own" if signed else "Sales are not read from the trade site: the app is not logged in",
            "last read " + stash_tab.age(time.time() - last) if last else "", session.words])))
        self.login.setVisible(not signed)
        self.again.setVisible(signed)
        self.again.setEnabled(not session.busy)
        self.logout.setVisible(signed)

    def arrived(self, answer):
        """The history of the trade site: what is new in it is recorded and leaves the tabs."""
        found = sold.record(self.tabs.base, self.tabs.rates, answer)
        new = found["new"]
        back = found["back"]
        words = "%d new sale%s: %s" % (len(new), "" if len(new) == 1 else "s", ", ".join(new[:3]) + (" and more" if len(new) > 3 else "")) if new else "no new sales"
        words += " | %d taken back unsold, see To do: %s" % (len(back), ", ".join(back[:3])) if back else ""
        self.session.tell(words + (" | %d could not be read" % found["unknown"] if found["unknown"] else ""))
        if new or back:
            self.tabs.reread("recorded: " + words)
            self.words.setPlainText(stash_jobs.history(self.tabs.rates))


# (heading, [(key, name, what it does)]); the kind of field follows from the key
SETTINGS = (
    ("ACCOUNT", (("league", "League", "As the trade site writes it. Every price is of this league."),
                 ("account", "Account name", "Name#1234, as the site shows it. Used to read your public tabs."),
                 ("character", "Character", "The one whose gear and tree are compared."))),
    ("BUILD", (("build", "Path of Building file", "The build that upgrades are measured on."),
               ("skills", "Skills", "The skills you deal damage with, separated by commas."),
               ("disabled_skills", "Skills to switch off", "Not counted when measuring."),
               ("planner", "Maxroll planner id", "The guide to compare with: the end of its address."),
               ("guide_build", "Guide build", "The name the guide is saved under."),
               ("pob_dir", "Folder of Path of Building", "Leave it empty for the usual one. It is used from the next start of the app."))),
    ("UPGRADES", (("budgets", "Budgets", "In exalted, separated by commas: the best upgrade is shown for each."),
                  ("ehp_weight", "Weight of survival", "0.5 means that 2% more effective life counts as 1% more damage."))),
    ("PRICE CHECK", (("price_key", "Price check key", "Click the field and press the keys: Ctrl, Alt or Shift with a letter or digit other than C, or F1 to F12. Pick one the game does not use."),)),
    ("PRICING", (("min_sell", "Worth listing from", "In exalted. Cheaper items are called little value."),
                 ("max_cost", "Most to spend on crafting", "In exalted, for one item before selling it."),
                 ("craft", "Check whether crafting first pays", "While pricing, also looks for a cheap improvement that makes an item sell for more. Slower."),
                 ("price_after_collecting", "Price right after collecting", "Starts pricing as soon as you press Done collecting."),
                 ("reuse_history", "Use learned prices", "Items like ones searched or sold before take that price, so the trade site is asked less."))),
    ("TRADE SITE", (("auto_import", "Keep the public tabs up to date", "Every two hours while the app is open, imports them and prices what is new. It waits until nothing was searched for ten minutes."),
                    ("trade_login", "Search with the login of Path of Building", "A refusal of the site may then count against your account."),)),
    ("THE APP", (("check_version", "Say when there is a new version", "Asks GitHub once a day, when the app starts. Nothing about you is sent, and nothing is installed by itself."),)))
NUMBERS = ("max_cost", "min_sell")
SWITCHES = ("auto_import", "craft", "price_after_collecting", "reuse_history", "trade_login", "check_version")


def assistant():
    """The command that adds the MCP server to Claude Code, for whatever folder that is started in."""
    known = {} if program.FROZEN else {"PYTHONPATH": program.FILES}  # else the source is found only from its own folder
    if os.environ.get("POE2_TOOLS_HOME"):
        known["POE2_TOOLS_HOME"] = config.ROOT
    return subprocess.list2cmdline(["claude", "mcp", "add", "--scope", "user", "pob"] + [part for pair in known.items() for part in ("--env", "%s=%s" % pair)]
                                   + ["--"] + program.command("poe2.server.pob_mcp"))


class Settings:
    def __init__(self, tabs):
        self.tabs, self.fields = tabs, {}
        self.widget, inside = page("Settings", "Kept in config.json and the database data/poe2.db on this computer.")
        rows = scrolled(inside)
        for heading, lines in SETTINGS:
            box = card()
            group = QVBoxLayout(box)
            group.setContentsMargins(16, 12, 16, 14)
            group.setSpacing(10)
            group.addWidget(label(heading, "head"))
            for key, name, about in lines:
                across, text = QHBoxLayout(), QVBoxLayout()
                text.setSpacing(0)
                text.addWidget(label(name))
                text.addWidget(label(about, "quiet", wrap=True))
                field = QCheckBox() if key in SWITCHES else QComboBox() if key == "build" else QKeySequenceEdit() if key == "price_key" else QLineEdit()
                if key == "price_key":
                    field.setMaximumSequenceLength(1)
                if key == "build":
                    field.setEditable(True)
                if key not in SWITCHES:
                    field.setFixedWidth(120 if key in NUMBERS + ("ehp_weight",) else 340)
                across.addLayout(text, 1)
                across.addWidget(field)
                group.addLayout(across)
                self.fields[key] = field
            if heading == "BUILD":
                self.refresh = button("Import character now", "character", "Refreshes the build with the gear and tree your character has in the game now.", tabs.work.refresh)
                group.addWidget(self.refresh, 0, Qt.AlignmentFlag.AlignLeft)
            if heading == "PRICING":
                self.estimates = button("Get price models", "import", "Downloads the StashSage price models of your league, or newer ones; they take about 550 MB on the disk. Pricing then "
                                        "searches the items first that look valuable, and marks the others as probably cheap meanwhile.", tabs.work.get_estimates)
                self.models = label("", "quiet", wrap=True)
                group.addWidget(self.models)
                group.addWidget(self.estimates, 0, Qt.AlignmentFlag.AlignLeft)
            rows.addWidget(box)
        box = card()
        group = QVBoxLayout(box)
        group.setContentsMargins(16, 12, 16, 14)
        group.addWidget(label("AI ASSISTANT", "head"))
        group.addWidget(label("The same tools for Claude Code and other MCP clients, so that you can ask what to buy, craft or sell. The app does not need it.", "quiet", wrap=True))
        group.addWidget(button("Copy the command for Claude Code", "copy", "Copies one line. Paste it in a terminal once; it adds the tools under the name pob.",
                               lambda: (QGuiApplication.clipboard().setText(assistant()), self.said.setText("Copied: " + assistant()))), 0, Qt.AlignmentFlag.AlignLeft)
        rows.addWidget(box)
        rows.addStretch(1)
        below = QHBoxLayout()
        self.said = label("")
        below.addWidget(self.said, 1)
        below.addWidget(button("Undo changes", "undo", "Shows the saved settings again.", self.fill))
        below.addWidget(button("Save", "save", "Keeps the settings. What runs now goes on with the old ones.", self.save, main=True))
        inside.addLayout(below)

    def fill(self):
        values, chosen = stash_jobs.settings(), stash_jobs.options()
        try:
            names = sorted(f[:-4] for f in os.listdir(config.BUILDS) if f.endswith(".xml"))
        except OSError:
            names = [builds.WORKING]
        for key, field in self.fields.items():
            value = chosen[key] if key in chosen else values.get(key, "")
            if key in SWITCHES:
                field.setChecked(bool(value))
                continue
            text = ", ".join(map(str, value)) if isinstance(value, list) else "%g" % value if isinstance(value, float) else str(value)
            if key == "price_key":
                field.setKeySequence(QKeySequence(stash_jobs.price_key()[0]))
            elif key == "build":
                field.clear()
                field.addItems(names)
                field.setCurrentText(text)
            else:
                field.setText(text)
        kept = estimates.ready(values.get("league"))
        self.models.setText("Price models: StashSage %s, got %s." % (kept["release"], stash_tab.age(time.time() - kept["time"])) if kept
                            else "Price models: none for this league. Pricing guesses the order from the rarity and from known combinations.")
        self.said.setText("")

    def save(self):
        read = lambda field: field.isChecked() if isinstance(field, QCheckBox) else field.keySequence().toString(QKeySequence.SequenceFormat.PortableText) if isinstance(field, QKeySequenceEdit) else field.currentText() if isinstance(field, QComboBox) else field.text()
        given = {key: read(field) for key, field in self.fields.items()}
        chosen = {key: given.pop(key) for key in stash_jobs.DEFAULTS}
        try:
            stash_jobs.save_settings(given, chosen)
        except (ValueError, OSError) as error:
            self.said.setText(str(error))
            self.said.setStyleSheet("color: %s" % BAD)
            return
        self.tabs.work.set_key()
        self.fill()
        self.said.setText("Saved.")
        self.said.setStyleSheet("color: %s" % GOOD)
