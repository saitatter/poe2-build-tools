"""What the price check asks of Windows: which window is in front, whether a mouse button is down, whether Alt+E was pressed, and how the
game looks at that moment. And the only thing any tool here sends to the game: one Ctrl+C for one Alt+E of the user (copy).

Everything else is only asked; clicks and keys go where they always go.
"""
import os, time

GAME = "Path of Exile 2"  # the title of its window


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


def key_pressed():
    """Whether Alt+E is down, or was since this was last asked."""
    if os.name != "nt":
        return False
    import ctypes
    return all([ctypes.windll.user32.GetAsyncKeyState(key) & 0x8001 for key in (0x12, 0x45)])


def key_held():
    """Whether Alt or E is still down."""
    if os.name != "nt":
        return False
    import ctypes
    return any([ctypes.windll.user32.GetAsyncKeyState(key) & 0x8000 for key in (0x12, 0x45)])


def copy():
    """Asks the game for the text of the item under the mouse: one Ctrl+C, only while the game is in front. Nothing in the game changes by it.
    The user allowed this one key on 2026-12-30, once for each Alt+E. Call it for nothing else and never repeat it."""
    if os.name != "nt" or not game():
        return False
    import ctypes
    press, scan = ctypes.windll.user32.keybd_event, ctypes.windll.user32.MapVirtualKeyW
    keys, up = (0x11, 0x43), 2
    try:
        for key in keys:
            press(key, scan(key, 0), 0, 0)
            time.sleep(0.015)  # the game looks at its keys once a frame
    finally:
        for key in reversed(keys):
            press(key, scan(key, 0), up, 0)
    return True


def game():
    """(left, top, width, height) of the inside of the game's window in screen pixels when it is in front, else None."""
    if os.name != "nt":
        return None
    import ctypes
    from ctypes import wintypes
    user, title, size, corner = ctypes.windll.user32, ctypes.create_unicode_buffer(64), wintypes.RECT(), wintypes.POINT()
    window = wintypes.HWND(front()[0])
    user.GetWindowTextW(window, title, 64)
    if title.value != GAME or not user.GetClientRect(window, ctypes.byref(size)) or not user.ClientToScreen(window, ctypes.byref(corner)):
        return None
    return (corner.x, corner.y, size.right, size.bottom) if size.right and size.bottom else None


def picture(box):
    """This part of the screen, as it is now, or None."""
    from PIL import ImageGrab
    left, top, wide, high = box
    try:
        return ImageGrab.grab((left, top, left + wide, top + high), all_screens=True)
    except OSError:
        return None
