"""Short words over the game, and the key that turns price checking on and off. The price itself is in price_panel.py.

The window takes no focus and lets every click through, so the game is played on under it. It shows over a game in
"Windowed Fullscreen" or in a window, not in exclusive fullscreen. Nothing is sent to the game: the key is one that Windows
hands to this program, and the mouse is only asked where it is and, while the price panel is open, whether a button is down.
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
AWAY, LONGEST = 150, 6.0  # the words go when the mouse has moved this far, or after this many seconds


def front():
    """(the window in front, whether it belongs to this program)"""
    if os.name != "nt":
        return 0, False
    import ctypes
    from ctypes import wintypes
    user, owner = ctypes.windll.user32, wintypes.DWORD()
    user.GetForegroundWindow.restype = wintypes.HWND
    window = user.GetForegroundWindow()
    user.GetWindowThreadProcessId(wintypes.HWND(window), ctypes.byref(owner))
    return window or 0, owner.value == os.getpid()


def pressed():
    """Whether a mouse button is down, or was since this was last asked. The click itself goes where it always goes."""
    if os.name != "nt":
        return False
    import ctypes
    return any([ctypes.windll.user32.GetAsyncKeyState(key) & 0x8001 for key in (1, 2)])  # a list: both are asked, so none is left over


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
        self.anchor, self.left = QPoint(), 0.0
        self.clock = QTimer(self)
        self.clock.timeout.connect(self.watch)

    def show_words(self, title, body, at):
        """body: rich text. at: where the mouse is."""
        self.anchor = at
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
        self.left = LONGEST
        self.show()
        self.raise_()
        self.clock.start(100)

    def watch(self):
        self.left -= 0.1
        if self.left <= 0 or front()[1] or (QCursor.pos() - self.anchor).manhattanLength() > AWAY:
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
