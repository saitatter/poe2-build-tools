"""The small windows of the app: a price, the modifiers to search for, a long text. They do not stop what runs behind them."""
from PyQt6.QtCore import Qt
from PyQt6.QtWidgets import QCheckBox, QComboBox, QDialog, QGridLayout, QHBoxLayout, QLineEdit, QPlainTextEdit, QPushButton, QScrollArea, QVBoxLayout, QWidget

from poe2.app.look import BAD, button, label

ORBS = ("ex", "chaos", "div")


def _dialog(parent, title, name=""):
    top = QDialog(parent)
    top.setWindowTitle(title)
    top.setAttribute(Qt.WidgetAttribute.WA_DeleteOnClose)
    inside = QVBoxLayout(top)
    inside.setContentsMargins(18, 16, 18, 16)
    inside.setSpacing(10)
    if name:
        inside.addWidget(label(name, "strong", wrap=True))
    return top, inside


def _buttons(inside, *made):
    row = QHBoxLayout()
    row.addStretch(1)
    for one in made:
        row.addWidget(one)
    inside.addLayout(row)


def price_dialog(parent, title, name, value, rates, chosen):
    """A number and the orb it is in. value: the suggestion in exalted or None; chosen(text such as "2 chaos") when it is confirmed."""
    worth = {"ex": 1.0, "chaos": rates.get("chaos"), "div": rates.get("divine")}
    orb = next((o for o in ("div", "chaos") if value and worth[o] and value >= 0.95 * worth[o]), "ex")
    top, inside = _dialog(parent, title, name)
    top.amount, top.orbs = QLineEdit("%g" % round(value / worth[orb], 1) if value else ""), QComboBox()
    top.amount.setPlaceholderText("price")
    top.orbs.addItems(ORBS)
    top.orbs.setCurrentText(orb)
    row = QHBoxLayout()
    row.addWidget(top.amount, 1)
    row.addWidget(top.orbs)
    inside.addLayout(row)

    def done():
        text, orb = top.amount.text().strip().replace(",", "."), top.orbs.currentText()
        top.close()
        if text:
            chosen("%s %s" % (text, orb))

    top.done_ = done
    save = button("OK", "check", "Keeps this price.", done, main=True)
    save.setDefault(True)
    _buttons(inside, button("Cancel", None, "Changes nothing.", top.close), save)
    top.amount.selectAll()
    top.amount.setFocus()
    top.setMinimumWidth(340)
    top.open()
    return top


def mods_dialog(parent, name, choices, search, page):
    """Which modifiers to compare by. choices: [(modifier, value or None, ticked)]; search(chosen) and page(chosen) get
    [(modifier, lowest value or None)]."""
    top, inside = _dialog(parent, "Compare by these modifiers", name)
    inside.addWidget(label("Tick what a similar item must have. The number is the lowest roll that counts.", "quiet"))
    grid_holder, rows = QWidget(), []
    grid = QGridLayout(grid_holder)
    grid.setContentsMargins(0, 0, 8, 0)
    for number, (mod, value, ticked) in enumerate(choices):
        on, least = QCheckBox(mod), QLineEdit("" if value is None else "%g" % value)
        on.setChecked(ticked)
        least.setFixedWidth(80)
        grid.addWidget(on, number, 0)
        if value is not None:
            grid.addWidget(least, number, 1)
        rows.append((mod, on, least))
    grid.setColumnStretch(0, 1)
    around = QScrollArea()
    around.setWidgetResizable(True)
    around.setWidget(grid_holder)
    around.setMinimumHeight(min(420, 40 * len(choices) + 10))
    inside.addWidget(around, 1)
    problem = label("", wrap=True)
    problem.setStyleSheet("color: %s" % BAD)
    inside.addWidget(problem)

    def chosen():
        return [(mod, float(least.text().strip().replace(",", ".")) if least.text().strip() else None) for mod, on, least in rows if on.isChecked()]

    def run(then, close):
        try:
            picked = chosen()
        except ValueError:
            return problem.setText("A lowest roll has to be a number.")
        if not picked:
            return problem.setText("Tick at least one modifier.")
        if close:
            top.close()
        then(picked)

    top.rows, top.chosen = rows, chosen
    _buttons(inside, button("Close", None, "Changes nothing.", top.close),
             button("Open on trade site", "web", "Shows this search in your browser. The app asks the site nothing.", lambda: run(page, False)),
             button("Search", "again", "Asks the trade site for the price with these modifiers.", lambda: run(search, True), main=True))
    top.resize(560, 0)
    top.open()
    return top


def text_dialog(parent, title, text):
    top, inside = _dialog(parent, title)
    words = QPlainTextEdit(text)
    words.setReadOnly(True)
    words.setStyleSheet("font-family: Consolas")
    inside.addWidget(words)
    close = QPushButton("Close")
    close.clicked.connect(top.close)
    _buttons(inside, close)
    top.resize(900, 600)
    top.open()
    return top
