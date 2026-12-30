"""What the price panel asks of Windows while it is open: which window is in front, and whether a mouse button is down.

Only asked: nothing is sent to the game, and a click goes where it always goes.
"""
import os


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
