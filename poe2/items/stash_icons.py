"""The game's own pictures of the orbs that prices are given in.

They belong to Grinding Gear Games, so they are not part of this project: the first time the window is opened they are fetched from
the address the trade site itself gives, and kept in data/icons.
"""
import hashlib, os, threading, urllib.request

from poe2.core import config
from poe2.trade.market import TRADE, Market, MarketError

FOLDER = os.path.join(config.ROOT, "data", "icons")
ORBS = {"ex": "exalted", "chaos": "chaos", "div": "divine"}  # as written in a price: the id of the orb on the site
IMAGES = "https://web.poecdn.com"
MOST = 200000  # bytes; the pictures are about 10 kB each
MOST_ITEM = 2000000  # and of an item, which is larger


def download(address):
    """The bytes of one picture of GGG's image server, or None when the address is not one or it is not a PNG."""
    if not address.startswith(IMAGES + "/"):
        return None
    with urllib.request.urlopen(urllib.request.Request(address, headers={"User-Agent": "stash-window"}), timeout=30) as answer:
        data = answer.read(MOST_ITEM)
    return data if data.startswith(b"\x89PNG") and len(data) < MOST_ITEM else None


def item_picture(address, folder, get=download):
    """The file that keeps the picture of an item, fetched when it is not there yet; None when there is none to have."""
    path = os.path.join(folder, hashlib.sha1(address.encode("utf-8")).hexdigest()[:20] + ".png")
    if not os.path.exists(path):
        try:
            data = get(address) if address else None
        except (OSError, ValueError):
            data = None  # the item then shows its name
        if not data:
            return None
        os.makedirs(folder, exist_ok=True)
        with open(path, "wb") as f:
            f.write(data)
    return path


def missing(folder=FOLDER):
    return [word for word in ORBS if not os.path.exists(os.path.join(folder, word + ".png"))]


def fetch(folder=FOLDER, market=None):
    """Downloads the pictures that are not there yet."""
    wanted = {ORBS[word]: word for word in missing(folder)}
    if not wanted:
        return
    os.makedirs(folder, exist_ok=True)
    for group in (market or Market())._get(TRADE + "/data/static", policy="data")["result"]:
        for entry in group["entries"]:
            if entry.get("id") in wanted and str(entry.get("image", "")).startswith("/"):
                data = download(IMAGES + entry["image"])
                if data:
                    with open(os.path.join(folder, wanted[entry["id"]] + ".png"), "wb") as f:
                        f.write(data)


def fetch_later(folder=FOLDER):
    """fetch() beside the window; without the pictures the prices keep their words."""
    def run():
        try:
            fetch(folder)
        except (MarketError, OSError, ValueError, KeyError):
            pass
    if missing(folder):
        threading.Thread(target=run, daemon=True).start()


def load(folder=FOLDER):
    """{"ex" | "chaos" | "div": picture} of those that are there."""
    from PIL import Image
    found = {}
    for word in ORBS:
        try:
            with Image.open(os.path.join(folder, word + ".png")) as picture:
                found[word] = picture.convert("RGBA")
        except OSError:
            pass
    return found
