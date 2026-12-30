"""The Waystones page: what you choose becomes the words for the search box of the stash. They are only copied; you paste them."""
import contextlib, os, textwrap, webbrowser

from PyQt6.QtCore import Qt
from PyQt6.QtGui import QFont, QGuiApplication, QIntValidator, QTextOption
from PyQt6.QtWidgets import QCheckBox, QComboBox, QGridLayout, QHBoxLayout, QInputDialog, QLineEdit, QMessageBox, QPlainTextEdit, QPushButton, QSizePolicy, QSpinBox, QVBoxLayout

from poe2.app.look import BAD, GOLD, GOOD, TEXT, button, card, explain, label
from poe2.app.pages import page, scrolled
from poe2.core import store
from poe2.items import stash_jobs, waystone
from poe2.trade.listings import query_link
from poe2.trade.market import Market

FIRST = "Default"  # the profile that is there from the start
WISHES = (("avoid", "I DO NOT WANT ANY OF THESE"), ("want", "I WANT THESE"))


class Number(QSpinBox):
    def wheelEvent(self, event):
        event.ignore()  # the page scrolls, the number stays


class Waystones:
    def __init__(self):
        self.known = waystone.data()
        self.short, self.fields, self.filling, self.copied = waystone.pieces(self.known), {}, False, None
        self.picks = {"want": {}, "avoid": {}}  # {id of a modifier: (its line, the field of its least roll or None)}
        self.profile, self.profiles = FIRST, {FIRST: {}}
        self.widget, inside = page("Waystones", "Choose what you want, press Copy and paste it in the search box of your stash: Ctrl+F, Ctrl+V.")
        inside.addWidget(self.top())
        rows = scrolled(inside)
        across = QHBoxLayout()
        across.setSpacing(10)
        for made in (self.totals(), self.numbers(), self.states()):
            across.addWidget(made, 1)
        rows.addLayout(across)
        across = QHBoxLayout()
        across.setSpacing(10)
        for wish, heading in WISHES:
            across.addWidget(self.modifiers(wish, heading), 1)
        rows.addLayout(across)
        rows.addStretch(1)
        self.usual = self.chosen()

    # -- what is on the page
    def top(self):
        """The words, what to do with them, and the profiles."""
        box = card()
        group = QVBoxLayout(box)
        group.setContentsMargins(16, 12, 16, 12)
        across = QHBoxLayout()
        self.result = QPlainTextEdit()
        self.result.setReadOnly(True)
        self.result.setFixedHeight(66)
        self.result.setWordWrapMode(QTextOption.WrapMode.WrapAnywhere)
        self.result.setPlaceholderText("Nothing is chosen yet")
        letters = QFont("Consolas")
        letters.setPixelSize(16)
        self.result.setFont(letters)
        across.addWidget(self.result, 1)
        across.addWidget(button("Copy", "copy", "Copies the words, to paste in the search box of the stash.", self.copy, main=True), 0, Qt.AlignmentFlag.AlignTop)
        across.addWidget(button("Trade", "web", "Opens the same search on the trade site, in your browser.", self.open_trade), 0, Qt.AlignmentFlag.AlignTop)
        across.addWidget(button("Reset", "clear", "Forgets every choice of this profile.", self.reset), 0, Qt.AlignmentFlag.AlignTop)
        group.addLayout(across)
        across = QHBoxLayout()
        self.length, self.said = label("", "quiet"), label("")
        across.addWidget(self.length)
        across.addWidget(self.said, 1)
        across.addWidget(label("Profile"))
        self.names = QComboBox()
        self.names.setMinimumWidth(150)
        self.names.activated.connect(lambda _: self.open_profile(self.names.currentText()))
        across.addWidget(self.names)
        across.addWidget(button("", "add", "Makes a new profile, which starts with the choices of this one.", self.add_profile))
        across.addWidget(button("Rename", None, "Gives this profile another name.", self.rename_profile))
        self.gone = button("", "off", "Deletes this profile.", self.delete_profile)
        across.addWidget(self.gone)
        group.addLayout(across)
        across = QHBoxLayout()
        across.addWidget(self.switch("auto", "Copy on every change"))
        across.addSpacing(14)
        across.addWidget(self.switch("tens", "Round numbers down to tens (shorter)"))
        across.addSpacing(14)
        also = self.fields["also"] = QLineEdit()
        also.setPlaceholderText("Words of your own, added at the end")
        also.textChanged.connect(self.changed)
        across.addWidget(also, 1)
        group.addLayout(across)
        return box

    def box(self, heading):
        made = card()
        group = QVBoxLayout(made)
        group.setContentsMargins(16, 12, 16, 14)
        group.addWidget(label(heading, "head"))
        return made, group

    def switch(self, key, text):
        field = self.fields[key] = QCheckBox(text)
        field.toggled.connect(self.changed)
        return field

    def least(self, hint, width=64):
        """A field for the least of something; empty: any."""
        field = QLineEdit()
        field.setValidator(QIntValidator(0, 999, field))
        field.setPlaceholderText(hint)
        field.setFixedWidth(width)
        return field

    def totals(self):
        made, group = self.box("AT LEAST, IN PERCENT")
        grid = QGridLayout()
        grid.setColumnStretch(0, 1)
        for n, (key, name, _) in enumerate(waystone.TOTALS):
            field = self.fields[key] = self.least("any")
            field.textChanged.connect(self.changed)
            grid.addWidget(label(name), n, 0)
            grid.addWidget(field, n, 1)
        group.addLayout(grid)
        group.addStretch(1)
        return made

    def numbers(self):
        made, group = self.box("TIER AND REVIVES")
        grid = QGridLayout()
        grid.setColumnStretch(0, 1)
        n = 0
        for key, name, (least, most) in (("tier", "tier", waystone.TIERS), ("revives", "revives", waystone.REVIVES)):
            for end, words, value in (("from", "Lowest ", least), ("to", "Highest ", most)):
                field = self.fields["%s_%s" % (key, end)] = Number()
                field.setRange(least, most)
                field.setValue(value)
                field.setFixedWidth(64)
                field.valueChanged.connect(lambda _, key=key, end=end: self.bounded(key, end))
                grid.addWidget(label(words + name), n, 0)
                grid.addWidget(field, n, 1)
                n += 1
        group.addLayout(grid)
        group.addWidget(label("Lowest and highest revives 0 finds waystones with 6 or more modifiers.", "quiet", wrap=True))
        group.addStretch(1)
        return made

    def states(self):
        made, group = self.box("RARITY AND STATE")
        for name in reversed(waystone.RARITIES):
            group.addWidget(self.switch(name, name.title()))
        group.addSpacing(10)
        for key, words in (("corrupted", "Corrupted"), ("uncorrupted", "Not corrupted"), ("delirious", "Players in Area are #% Delirious")):
            group.addWidget(self.switch(key, words))
        group.addWidget(label("None ticked: all of them.", "quiet"))
        group.addStretch(1)
        return made

    def modifiers(self, wish, heading):
        made, group = self.box(heading)
        group.setSpacing(1)
        if wish == "want":
            needs = self.fields["all"] = QComboBox()
            needs.addItem("Any one of them is enough", False)
            needs.addItem("All of them have to be there", True)
            needs.currentIndexChanged.connect(self.changed)
            group.addWidget(needs)
        else:
            group.addWidget(label("One of them is enough to leave a waystone dark. With a number: only from that roll up.", "quiet", wrap=True))
        group.addSpacing(6)
        for mod in self.known["mods"]:
            across = QHBoxLayout()
            across.setSpacing(6)
            line = QPushButton("\n".join(textwrap.wrap(" + ".join(mod["lines"]), 43)))
            line.setSizePolicy(QSizePolicy.Policy.Ignored, QSizePolicy.Policy.Preferred)  # both lists stay inside the window
            line.setProperty("pick", wish)
            line.setCheckable(True)
            line.setCursor(Qt.CursorShape.PointingHandCursor)
            explain(line, mod["name"], ("Only waystones with this modifier are lit up." if wish == "want" else "Waystones with this modifier stay dark.")
                    + (" The number beside it is the least roll that counts." if self.short[mod["id"]][1] else ""))
            line.toggled.connect(self.changed)
            across.addWidget(line, 1)
            roll = None
            if self.short[mod["id"]][1]:
                roll = self.least("%d-%d" % tuple(mod["range"]), 76)
                roll.textEdited.connect(lambda text, line=line: self.rolled(line, text))
                across.addWidget(roll)
            group.addLayout(across)
            self.picks[wish][mod["id"]] = line, roll
        group.addStretch(1)
        return made

    # -- what is chosen
    def bounded(self, key, end):
        """The lowest never gets above the highest: the other one goes along."""
        low, high = self.fields[key + "_from"], self.fields[key + "_to"]
        if low.value() > high.value():
            (high if end == "from" else low).setValue((low if end == "from" else high).value())
        self.changed()

    def rolled(self, line, text):
        """A number that is typed also chooses its modifier."""
        if text and not line.isChecked():
            line.setChecked(True)
        else:
            self.changed()

    def chosen(self):
        """Everything as it is set, as it is kept."""
        read = lambda field: (field.isChecked() if isinstance(field, QCheckBox) else field.value() if isinstance(field, QSpinBox)
                              else field.currentData() if isinstance(field, QComboBox) else field.text())
        rolls = {wish: {one: int(roll.text() or 0) if roll else 0 for one, (line, roll) in picks.items() if line.isChecked()} for wish, picks in self.picks.items()}
        return dict({key: read(field) for key, field in self.fields.items()}, **rolls)

    def wanted(self):
        """The same as waystone.search takes it."""
        values = self.chosen()
        corrupted = "" if values["corrupted"] == values["uncorrupted"] else "yes" if values["corrupted"] else "no"
        return dict(values, tier=(values["tier_from"], values["tier_to"]), revives=(values["revives_from"], values["revives_to"]),
                    rarity=[name for name in waystone.RARITIES if values[name]], corrupted=corrupted)

    def put(self, values):
        self.filling = True
        for key, field in self.fields.items():
            value = values.get(key, self.usual[key])
            if isinstance(field, QCheckBox):
                field.setChecked(value is True)
            elif isinstance(field, QSpinBox):
                field.setValue(value if isinstance(value, int) else self.usual[key])
            elif isinstance(field, QComboBox):
                field.setCurrentIndex(max(0, field.findData(value)))
            else:
                field.setText(str(value))
        for wish, picks in self.picks.items():
            kept = values.get(wish) or {}
            for one, (line, roll) in picks.items():
                line.setChecked(one in kept)
                if roll:
                    roll.setText(str(kept.get(one) or ""))
        self.filling = False
        self.write()

    def write(self):
        text = waystone.search(self.wanted(), self.short)
        self.result.setPlainText(text)
        long = len(text) > waystone.LIMIT
        self.length.setText("%d of %d characters" % (len(text), waystone.LIMIT) + (": too long, the game does not take it" if long else ""))
        self.length.setStyleSheet("color: %s" % BAD if long else "")
        self.result.setStyleSheet("color: %s" % (BAD if long else GOOD if text and text == self.copied else TEXT))

    def changed(self, *_):
        if self.filling:
            return
        self.said.setText("")
        self.write()
        self.profiles[self.profile] = self.chosen()
        self.save()
        if self.fields["auto"].isChecked() and self.result.toPlainText():
            self.copy()

    def tell(self, text, colour=GOLD):
        self.said.setText(text)
        self.said.setStyleSheet("color: %s" % colour)

    # -- the buttons
    def copy(self):
        text = self.result.toPlainText()
        if not text:
            return self.tell("Nothing to copy yet.")
        QGuiApplication.clipboard().setText(text)
        self.copied = text
        self.write()
        self.tell("Copied.", GOOD)

    def open_trade(self):
        query, missing = waystone.trade(self.wanted(), self.known)
        webbrowser.open(query_link(Market(stash_jobs.settings().get("league") or Market().league), query, {"price": "asc"}))
        self.tell("The trade site cannot search for: " + ", ".join(missing) if missing else "")

    def reset(self):
        self.put({key: value for key, value in self.chosen().items() if key == "auto"})
        self.changed()

    # -- profiles
    def kept(self):
        return os.path.join(os.path.dirname(stash_jobs.OPTIONS), "waystone")

    def save(self):
        with contextlib.suppress(store.StoreError, OSError):
            store.save(self.kept(), {"profile": self.profile, "profiles": self.profiles})

    def fill(self):
        """Called when the page is opened."""
        kept = store.load(self.kept())
        self.profiles = kept.get("profiles") or {FIRST: {}}
        self.said.setText("")
        self.show_profile(kept.get("profile"))

    def show_profile(self, name):
        self.profile = name if name in self.profiles else next(iter(self.profiles))
        self.names.clear()
        self.names.addItems(list(self.profiles))
        self.names.setCurrentText(self.profile)
        self.gone.setEnabled(len(self.profiles) > 1)
        self.put(self.profiles[self.profile])

    def open_profile(self, name):
        self.show_profile(name)
        self.save()

    def named(self, title, before=""):
        """A new name for a profile, or None."""
        name = QInputDialog.getText(self.widget, title, "A name for the profile:", text=before)[0].strip()
        if name in self.profiles and name != before:
            self.tell("There is a profile \"%s\" already." % name, BAD)
        return name if name and name not in self.profiles else None

    def add_profile(self):
        name = self.named("New profile")
        if name:
            self.profiles[name] = self.chosen()
            self.open_profile(name)

    def rename_profile(self):
        name = self.named("Rename profile", self.profile)
        if name:
            self.profiles = {name if old == self.profile else old: values for old, values in self.profiles.items()}
            self.open_profile(name)

    def delete_profile(self):
        if len(self.profiles) > 1 and QMessageBox.question(self.widget, "Delete profile", "Delete the profile \"%s\"?" % self.profile) == QMessageBox.StandardButton.Yes:
            del self.profiles[self.profile]
            self.open_profile(next(iter(self.profiles)))
