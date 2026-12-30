"""What the price check asks of Windows: which window is in front, whether a mouse button is down, whether Ctrl+C was pressed, and how the
game looks at that moment.

Only asked: nothing is sent to the game, and clicks and keys go where they always go.
"""
import os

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


def copy_pressed():
    """Whether Ctrl+C is down, or was since this was last asked."""
    if os.name != "nt":
        return False
    import ctypes
    return all([ctypes.windll.user32.GetAsyncKeyState(key) & 0x8001 for key in (0x11, 0x43)])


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
