"""The price of a copied item over the game, and the key that turns price checking on and off.

The window takes no focus and lets every click through, so the game is played on under it. It shows over a game in
"Windowed Fullscreen" or in a window, not in exclusive fullscreen. Nothing is sent to the game: the key is one that Windows
hands to this program, and the mouse is only asked where it is.
"""
import html, os

from PyQt6.QtCore import QAbstractNativeEventFilter, QPoint, Qt, QTimer
from PyQt6.QtGui import QCursor, QGuiApplication
from PyQt6.QtWidgets import QLabel

from poe2.app.look import EDGE, GOLD, PANEL, TEXT

KEYS = "Ctrl+Shift+D"  # turns price checking on and off, also while the game has the keyboard
MODIFIERS, KEY = 0x0002 | 0x0004 | 0x4000, ord("D")  # Ctrl, Shift, once for each press
WM_HOTKEY = 0x0312
WIDE, ASIDE = 320, 24
AWAY, LONGEST = 150, 20.0  # an answer goes when the mouse has moved this far, or after this many seconds


def name_of(text):
    """The name of a copied item: the lines between its rarity and the first rule."""
    lines = text.split("\n")
    start = next((n + 1 for n, line in enumerate(lines) if line.startswith("Rarity:")), 0)
    end = next((n for n in range(start, len(lines)) if lines[n].startswith("---")), len(lines))
    return ", ".join(lines[start:end]) or "the copied item"


class Overlay(QLabel):
    def __init__(self):
        super().__init__()  # no parent: it stays when the window of the app is minimized
        self.setWindowFlags(Qt.WindowType.Tool | Qt.WindowType.FramelessWindowHint | Qt.WindowType.WindowStaysOnTopHint |
                            Qt.WindowType.WindowDoesNotAcceptFocus | Qt.WindowType.WindowTransparentForInput)
        self.setAttribute(Qt.WidgetAttribute.WA_ShowWithoutActivating)
        self.setTextFormat(Qt.TextFormat.RichText)
        self.setWordWrap(True)
        self.setFixedWidth(WIDE)
        self.setStyleSheet("background: %s; color: %s; border: 1px solid %s; padding: 8px 10px" % (PANEL, TEXT, EDGE))
        self.anchor, self.answered, self.left = QPoint(), False, 0.0
        self.clock = QTimer(self)
        self.clock.timeout.connect(self.watch)

    def show_words(self, title, body, at=None, answered=True):
        """body: rich text. at: where the mouse was, None to stay where it is. answered: it may go by itself now."""
        if at is not None or not self.isVisible():
            self.anchor = at if at is not None else QCursor.pos()
        self.setText("<p style='color:%s; font-weight:600; margin:0'>%s</p>%s" % (GOLD, html.escape(title), body))
        self.adjustSize()
        screen = QGuiApplication.screenAt(self.anchor) or QGuiApplication.primaryScreen()
        room = screen.availableGeometry()
        x, y = self.anchor.x() + ASIDE, self.anchor.y() + ASIDE
        if x + self.width() > room.right():
            x = self.anchor.x() - ASIDE - self.width()
        if y + self.height() > room.bottom():
            y = self.anchor.y() - ASIDE - self.height()
        self.move(max(room.left(), x), max(room.top(), y))
        self.answered, self.left = answered, LONGEST
        self.show()
        self.raise_()
        self.clock.start(100)

    def watch(self):
        if not self.answered:
            return
        self.left -= 0.1
        if self.left <= 0 or (QCursor.pos() - self.anchor).manhattanLength() > AWAY:
            self.dismiss()

    def dismiss(self):
        self.clock.stop()
        self.hide()


class Hotkey(QAbstractNativeEventFilter):
    """KEYS, wherever the keyboard is. Windows gives it to one program; "taken" says another one has it."""

    def __init__(self, app, pressed):
        super().__init__()
        self.pressed, self.taken = pressed, False
        if os.name != "nt":
            return
        import ctypes
        self.taken = not ctypes.windll.user32.RegisterHotKey(None, 1, MODIFIERS, KEY)
        app.installNativeEventFilter(self)

    def nativeEventFilter(self, kind, message):
        if bytes(kind) == b"windows_generic_MSG":
            from ctypes import wintypes
            if wintypes.MSG.from_address(int(message)).message == WM_HOTKEY:
                self.pressed()
                return True, 0
        return False, 0
