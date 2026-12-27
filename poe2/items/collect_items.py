"""Collect items you copy in PoE2: hover an item and press Ctrl+C; each new one is appended to data/stash_items.txt.

It only reads the clipboard (no input is sent to the game) and keeps only text that is an item
("Item Class:" or "Rarity:"), so anything else you copy is ignored. Close the window to stop.
Usage: python -m poe2.items.collect_items [--out FILE] [--new] [--minutes N]
"""
import argparse, ctypes, os, time
from ctypes import wintypes

from poe2.items.items import SEPARATOR, is_item, parse, read_items

DEFAULT = os.path.join(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))), "data", "stash_items.txt")
user32, kernel32 = ctypes.windll.user32, ctypes.windll.kernel32
user32.GetClipboardData.restype = wintypes.HANDLE
kernel32.GlobalLock.restype = ctypes.c_void_p
kernel32.GlobalLock.argtypes = kernel32.GlobalUnlock.argtypes = [wintypes.HANDLE]


def clipboard_text():
    if not user32.OpenClipboard(None):
        return None
    try:
        handle = user32.GetClipboardData(13)  # CF_UNICODETEXT
        if not handle:
            return ""
        pointer = kernel32.GlobalLock(handle)
        try:
            return ctypes.wstring_at(pointer) if pointer else ""
        finally:
            kernel32.GlobalUnlock(handle)
    finally:
        user32.CloseClipboard()


def main():
    options = argparse.ArgumentParser()
    options.add_argument("--out", default=DEFAULT)
    options.add_argument("--new", action="store_true", help="start an empty list (the old one is kept as .old)")
    options.add_argument("--minutes", type=float, default=60)
    args = options.parse_args()
    if args.new and os.path.exists(args.out):
        os.replace(args.out, args.out + ".old")
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    seen = set(read_items(args.out))
    print("In game: hover an item and press Ctrl+C. Close this window when you are done.")
    print("List: %s (%d items already)" % (args.out, len(seen)), flush=True)
    last = user32.GetClipboardSequenceNumber()
    end = time.time() + args.minutes * 60
    while time.time() < end:
        time.sleep(0.05)
        number = user32.GetClipboardSequenceNumber()
        if number == last:
            continue
        text = clipboard_text()
        if text is None:
            continue  # another program holds the clipboard; retry
        last = number
        text = text.replace("\r\n", "\n").strip()
        if not is_item(text) or text in seen:
            continue
        seen.add(text)
        with open(args.out, "a", encoding="utf-8") as f:
            f.write(text + "\n" + SEPARATOR + "\n")
        print("%3d. %s" % (len(seen), parse(text)["title"]), flush=True)


if __name__ == "__main__":
    main()
