"""The window of the project: a menu of pages on the left, the page beside it, and what a button does in the line below.

Usage: python -m poe2.app [stash | todo | expedition | wealth | sales | waystones | settings] [FILE]        (or poe2-tools.bat)
FILE: for stash a scan file instead of data/stash_open.txt, for expedition a screenshot. No AI agent is needed. The program
reads what you copied and where your mouse is; all it sends to the game is one Ctrl+C when you press Alt+E for a price. A second start brings the open window to the front.
"""
import argparse, contextlib, getpass, glob, json, os, sys, threading, time, traceback, zlib

from PyQt6.QtCore import QCoreApplication, QRect, QSize, Qt, QUrl, pyqtSignal
from PyQt6.QtGui import QColor, QDesktopServices, QGuiApplication, QIcon, QPalette
from PyQt6.QtNetwork import QLocalServer, QLocalSocket
from PyQt6.QtWidgets import QApplication, QHBoxLayout, QLabel, QMainWindow, QStackedWidget, QVBoxLayout, QWidget

from poe2.app import look, TITLE
from poe2.app.look import FIELD, MUTED, PANEL, TEXT, Bar, button, icon, label
from poe2.app.pages import Sales, Settings, ToDo, Wealth
from poe2.app.stash import StashPage
from poe2.app.waystones import Waystones
from poe2.app.shortcut import ICON
from poe2.core import config, pob_engine, version
from poe2.items import stash_icons, stash_jobs
from poe2.items.triage import DETAILS, OPEN

LOG = os.path.join(config.ROOT, "data", "app.log")
PAGES = (("stash", "Stash", "Prices on the items of your stash tabs, and what to do with each."),
         ("todo", "To do", "What to list, what is priced too high or too low, and what was probably sold."),
         ("expedition", "Expedition", "Plans where the explosives go, from a screenshot of the map."),
         ("wealth", "Wealth", "What your tabs ask over time, and what you have sold."),
         ("sales", "Sales", "Your listings and sales, and what they say about your prices."),
         ("waystones", "Waystones", "Makes the words to paste in the stash search, to find the waystones you want."),
         ("settings", "Settings", "League, account, build and how items are priced."))
WIDE, NARROW = 186, 54
STARTED = time.time()


def updated():
    """Whether the files of the program are newer than what runs: a page read only now would not fit the rest."""
    return any(os.path.getmtime(path) > STARTED for path in glob.glob(os.path.join(config.ROOT, "poe2", "**", "*.py"), recursive=True))


class Window(QMainWindow):
    released = pyqtSignal(object)  # a newer version, found beside the window
    pictured = pyqtSignal()  # the pictures of the menu were downloaded beside it

    def __init__(self, path=OPEN, image=None, details_file=DETAILS, expedition=None):
        """expedition: a made ExpeditionPage; else it is made when it is first opened, because it needs numpy and scipy."""
        super().__init__()
        self.setWindowTitle(TITLE)
        self.setMinimumSize(1180, 680)
        self.expedition, self.narrow = None, False
        middle = QWidget()
        self.setCentralWidget(middle)
        across = QHBoxLayout(middle)
        across.setContentsMargins(0, 0, 0, 0)
        across.setSpacing(0)
        self.side = QWidget()
        self.side.setObjectName("side")
        self.side.setAttribute(Qt.WidgetAttribute.WA_StyledBackground)
        menu = QVBoxLayout(self.side)
        menu.setContentsMargins(0, 8, 0, 10)
        menu.setSpacing(2)
        fold = button("", "menu", "Folds the menu to its icons, and back.", lambda: self.fold(not self.narrow))
        fold.setStyleSheet("background: transparent; border: none; padding: 6px 8px")
        self.brand = label(TITLE, "brand")
        head = QHBoxLayout()
        head.setContentsMargins(11, 0, 8, 8)
        head.addWidget(fold)
        head.addWidget(self.brand, 1)
        menu.addLayout(head)
        self.menu = {}
        for n, (name, text, help) in enumerate(PAGES):
            if name == "settings":
                menu.addStretch(1)
                self.working = Bar()  # what runs, seen from every page
                self.working.setMinimumWidth(20)
                self.working.setFixedHeight(52)
                holder = QHBoxLayout()
                holder.setContentsMargins(8, 0, 8, 6)
                holder.addWidget(self.working)
                menu.addLayout(holder)
            made = button(text, name, help, lambda name=name: self.go(name), keys="Ctrl+%d" % (n + 1))
            made.setProperty("nav", "true")
            made.setCheckable(True)
            made.setIcon(icon(name, "#b8bcc6"))
            made.setIconSize(QSize(22, 22))
            made.setShortcut("Ctrl+%d" % (n + 1))
            menu.addWidget(made)
            self.menu[name] = made
        across.addWidget(self.side)
        self.stack = QStackedWidget()
        right = QVBoxLayout()
        right.setSpacing(0)
        self.without = self.without_pob()
        right.addWidget(self.without)
        self.news = QVBoxLayout()  # the line about a new version
        right.addLayout(self.news)
        self.released.connect(self.tell_version)
        right.addWidget(self.stack, 1)
        across.addLayout(right, 1)
        self.stash = StashPage(path, image, details_file, self.told)
        self.pages = {"stash": self.stash, "todo": ToDo(self.stash, self.go), "wealth": Wealth(self.stash), "sales": Sales(self.stash), "waystones": Waystones(), "settings": Settings(self.stash)}
        for page in self.pages.values():
            self.stack.addWidget(getattr(page, "widget", page))
        self.page = None
        self.hint = QLabel("Point at a button to read what it does.")
        self.statusBar().addWidget(self.hint)
        self.statusBar().setContentsMargins(10, 0, 0, 0)
        self.statusBar().setSizeGripEnabled(False)
        if expedition:
            self.add_expedition(expedition)
        self.stash.changed = lambda: self.page not in ("stash", "expedition", "waystones", "settings") and self.pages[self.page].fill()
        self.pictured.connect(self.show_pictures)
        self.show_pictures()
        self.fold(False)
        self.go("stash")

    def show_pictures(self):
        """The game's own pictures in the menu, where they are there; the other pages keep their drawn icons."""
        for name, made in self.menu.items():
            path = os.path.join(self.stash.icon_folder, "page_%s.png" % name)
            if os.path.exists(path):
                made.setIcon(QIcon(path))

    def without_pob(self):
        """The line above every page while Path of Building is not installed."""
        line = QWidget()
        line.setObjectName("side")
        line.setAttribute(Qt.WidgetAttribute.WA_StyledBackground)
        across = QHBoxLayout(line)
        across.setContentsMargins(16, 8, 12, 8)
        across.addWidget(label("Path of Building (PoE2) was not found. Prices, sales and the Expedition planner work without it; upgrades, crafting plans, "
                               "tiers and the pictures on item cards need it.", "quiet", wrap=True), 1)
        across.addWidget(button("Get Path of Building", "import", "Opens the page of its newest version in your browser. Install it, and this line goes away.",
                                lambda: QDesktopServices.openUrl(QUrl(pob_engine.DOWNLOAD)), main=True))
        across.addWidget(button("It is in another folder", "settings", "Opens the Settings, where its folder can be named.", lambda: self.go("settings")))
        line.setVisible(not pob_engine.installed())
        return line

    def look_for_version(self, newer=version.newer):
        """Asks beside the window, and only when the settings allow it."""
        def ask():
            found = newer()
            if found:
                with contextlib.suppress(RuntimeError):  # the window was closed meanwhile
                    self.released.emit(found)
        if stash_jobs.options()["check_version"]:
            threading.Thread(target=ask, daemon=True).start()

    def tell_version(self, found):
        line = QWidget()
        line.setObjectName("side")
        line.setAttribute(Qt.WidgetAttribute.WA_StyledBackground)
        across = QHBoxLayout(line)
        across.setContentsMargins(16, 8, 12, 8)
        across.addWidget(label("Version %s is out; this is %s." % (found["version"], version.current()), "quiet"), 1)
        across.addWidget(button("See what is new", "web", "Opens the page of the new version in your browser, with what changed and the files to install.",
                                lambda: QDesktopServices.openUrl(QUrl(found["page"])), main=True))
        across.addWidget(button("Not now", "withdrawn", "Hides this line until the app is started again.", line.hide))
        self.news.addWidget(line)

    def fold(self, narrow):
        self.narrow = narrow
        self.side.setFixedWidth(NARROW if narrow else WIDE)
        self.brand.setVisible(not narrow)
        self.working.setVisible(not narrow and bool(self.working.words))
        for name, text, _ in PAGES:
            self.menu[name].setText("" if narrow else "  " + text)

    def told(self, words, done, total, runs):
        """What the stash page runs. The share is what matters here; the words are beside the buttons."""
        if hasattr(self, "working"):
            self.working.show_progress(("%d of %d" % (done, total) if total else words) if runs else "", done, total)
            self.working.setToolTip(words)
            self.working.setVisible(runs and not self.narrow)

    def add_expedition(self, page):
        self.expedition = self.pages["expedition"] = page
        self.stack.addWidget(page)

    def go(self, name):
        if name == "expedition" and not self.expedition:
            if updated():
                self.menu["expedition"].setChecked(False)
                self.menu[self.page].setChecked(True)
                return self.statusBar().showMessage("PoE2 Tools was updated while it was open: close it and open it again, then the Expedition page works.", 15000)
            try:
                from poe2.app.expedition import ExpeditionPage
            except ImportError as error:
                self.menu["expedition"].setChecked(False)
                self.menu[self.page].setChecked(True)
                return self.statusBar().showMessage("The Expedition planner needs more packages: python -m pip install numpy scipy pillow   (%s)" % error, 15000)
            self.add_expedition(ExpeditionPage())
        self.page = name
        self.without.setVisible(not pob_engine.installed())
        for other, made in self.menu.items():
            made.setChecked(other == name)
        page = self.pages[name]
        if hasattr(page, "fill"):
            page.fill()
        self.stack.setCurrentWidget(getattr(page, "widget", page))

    def ask(self, name, file=None):
        """What a start with these words shows: the Expedition page takes the file, else the picture you copied."""
        if name not in self.menu:
            name = self.page
        self.go(name)
        if name == "expedition" and self.expedition:
            self.expedition.open(file) if file else self.expedition.paste()

    def failed(self, kind, error, trace):
        """Without a console an error would not be seen anywhere."""
        text = "".join(traceback.format_exception(kind, error, trace))
        with contextlib.suppress(OSError):
            os.makedirs(os.path.dirname(LOG), exist_ok=True)
            with open(LOG, "a", encoding="utf-8") as f:
                f.write(time.strftime("%Y-%m-%d %H:%M:%S\n") + text + "\n")
        self.statusBar().showMessage("Something went wrong: %s: %s   (details in data/app.log)" % (kind.__name__, error), 20000)

    # -- opening and closing
    def restore(self):
        kept = stash_jobs.options()
        self.stash.restore(kept)
        self.fold(bool(kept.get("narrow")))
        place = kept.get("window")
        if isinstance(place, list) and len(place) == 4 and on_screen(*place):
            self.setGeometry(*place)
        else:
            room = QGuiApplication.primaryScreen().availableGeometry()
            self.resize(min(1560, room.width() - 60), min(1040, room.height() - 80))
        if kept.get("whole"):
            self.setWindowState(Qt.WindowState.WindowMaximized)

    def closeEvent(self, event):
        place = self.normalGeometry() if self.isMaximized() else self.geometry()
        with contextlib.suppress(OSError):  # else it opens in the usual place
            stash_jobs.remember(window=[place.x(), place.y(), place.width(), place.height()], whole=self.isMaximized(), narrow=self.narrow,
                                tab=self.stash.tab, list=self.stash.listing)
        self.hide()  # what still has to end may take a moment
        self.stash.close_jobs()
        self.pages["sales"].session.close()
        if self.expedition:
            self.expedition.close_jobs()
        event.accept()


def on_screen(x, y, width, height):
    """Whether the title bar of a window at this place could be reached: a screen may be gone since."""
    middle = QRect(x + width // 4, y - 20, width // 2, 40)
    return any(screen.availableGeometry().intersects(middle) for screen in QGuiApplication.screens())


# -- one window, however often it is started
def server_name():
    """One window for each folder with settings: an installed app beside the source is another one."""
    return "poe2-tools-%s-%08x" % (getpass.getuser(), zlib.crc32(os.path.normcase(config.ROOT).encode("utf-8")))


def show_open(page, file, name=None):
    """Asks an open window to come to the front with this page. False when there is none."""
    socket = QLocalSocket()
    socket.connectToServer(name or server_name())
    if not socket.waitForConnected(3000):  # without a window this fails at once; a busy computer may need longer than a moment
        return False
    if os.name == "nt":
        import ctypes
        ctypes.windll.user32.AllowSetForegroundWindow(-1)  # the open window may come to the front in our place
    socket.write(json.dumps({"page": page, "file": file and os.path.abspath(file)}).encode("utf-8") + b"\n")
    socket.waitForBytesWritten(1000)
    socket.waitForReadyRead(3000)  # its answer: closed before that, the words could be lost
    socket.disconnectFromServer()
    return True


def listen(window, name=None):
    server = QLocalServer(window)

    def called():
        socket = server.nextPendingConnection()

        def read():
            while socket.canReadLine():
                try:
                    asked = json.loads(bytes(socket.readLine()).decode("utf-8"))
                except ValueError:
                    continue
                socket.write(b"ok\n")
                socket.flush()
                window.setWindowState(window.windowState() & ~Qt.WindowState.WindowMinimized | Qt.WindowState.WindowActive)
                window.raise_()
                window.activateWindow()
                if asked.get("page"):
                    window.ask(asked["page"], asked.get("file"))

        socket.readyRead.connect(read)
        socket.disconnected.connect(socket.deleteLater)
        read()

    server.newConnection.connect(called)
    QLocalServer.removeServer(name or server_name())  # left behind by one that crashed
    server.listen(name or server_name())
    return server


def make_app():
    QCoreApplication.setAttribute(Qt.ApplicationAttribute.AA_ShareOpenGLContexts)  # the login page needs it, before the app is made
    app = QApplication.instance() or QApplication(sys.argv[:1])
    app.setStyle("Fusion")
    colours = QPalette()  # what the style sheet does not name, such as arrows
    for role, colour in ((QPalette.ColorRole.Window, PANEL), (QPalette.ColorRole.Base, FIELD), (QPalette.ColorRole.Button, FIELD), (QPalette.ColorRole.Text, TEXT),
                         (QPalette.ColorRole.ButtonText, TEXT), (QPalette.ColorRole.WindowText, TEXT), (QPalette.ColorRole.PlaceholderText, MUTED)):
        colours.setColor(role, QColor(colour))
    app.setPalette(colours)
    look.game_font()  # the style names it
    app.setStyleSheet(look.style(app.primaryScreen().availableGeometry().height()))
    app.setWindowIcon(QIcon(ICON))
    return app


def run(page=None, file=None, image=None, plan=None):
    """page None: the stash, or the page that is open already. plan: what the Expedition page is made with."""
    app = make_app()
    if show_open(page, file):
        return
    if os.name == "nt":
        import ctypes
        ctypes.windll.shell32.SetCurrentProcessExplicitAppUserModelID("poe2.tools")  # an icon of its own in the task bar
    scan = os.path.abspath(file) if file and page in (None, "stash") else OPEN
    window = Window(scan, image)
    sys.excepthook = window.failed
    window.server = listen(window)
    if plan is not None:
        from poe2.app.expedition import ExpeditionPage
        window.add_expedition(ExpeditionPage(**plan))
    if scan == OPEN:
        window.restore()
    window.stash.work.price_check(quiet=True)
    window.stash.work.warm()  # so that the first list of a remnant is read as fast as the others
    window.show()
    window.pages["sales"].session.begin()
    window.stash.work.upkeep.begin()
    stash_icons.fetch_later(window.stash.icon_folder, window.pictured.emit)
    window.look_for_version()
    if page and page != "stash":
        window.ask(page, file)
    app.exec()


def main():
    options = argparse.ArgumentParser(prog="poe2.app", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("page", nargs="?", choices=[name for name, _, _ in PAGES])
    options.add_argument("file", nargs="?")
    options.add_argument("--image", help="for stash: a screenshot of the whole game window with this tab open, when the scan has no picture")
    args = options.parse_args()
    run(args.page, args.file, args.image)
