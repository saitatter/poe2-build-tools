"""Opens the window. It is started without a console, so what is missing is said in a message of Windows."""
import ctypes, os, sys

from poe2.app import TITLE, missing_packages


def main():
    missing = missing_packages()
    if missing:
        if os.name != "nt":
            sys.exit(missing)
        ctypes.windll.user32.MessageBoxW(None, missing, TITLE, 0x40)
        sys.exit(1)
    from poe2.app.window import main as window
    window()


if __name__ == "__main__":
    main()
