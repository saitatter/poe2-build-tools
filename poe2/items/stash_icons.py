"""The game's own pictures: of the orbs that prices are given in, and of the pages in the menu.

They belong to Grinding Gear Games, so they are not part of this project: the first time the window is opened they are fetched from
the address the trade site itself gives (the stash chest: from poe2db, as the site has none), and kept in data/icons.
"""
import contextlib, hashlib, io, os, threading, urllib.request

from poe2.core import config
from poe2.trade.market import TRADE, Market, MarketError

FOLDER = os.path.join(config.ROOT, "data", "icons")
ORBS = {"ex": "exalted", "chaos": "chaos", "div": "divine"}  # as written in a price: the id of the orb on the site
PAGES = {"page_waystones": "waystone-15", "page_expedition": "expedition-logbook"}  # file of the picture: the id of the item on the site
STASH = "https://cdn.poe2db.tw/image/Art/2DItems/Hideout/Stash.webp"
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
    return [word for word in [*ORBS, *PAGES, "page_stash"] if not os.path.exists(os.path.join(folder, word + ".png"))]


def fetch(folder=FOLDER, market=None):
    """Downloads the pictures that are not there yet."""
    gone = missing(folder)
    if not gone:
        return
    os.makedirs(folder, exist_ok=True)
    if "page_stash" in gone:
        ask = urllib.request.Request(STASH, headers={"User-Agent": "stash-window"})
        with contextlib.suppress(OSError, ValueError), urllib.request.urlopen(ask, timeout=30) as answer:  # the others do not depend on it
            keep_trimmed(answer.read(MOST_ITEM), os.path.join(folder, "page_stash.png"))
    wanted = {name: word for word, name in {**ORBS, **PAGES}.items() if word in gone}
    if not wanted:
        return
    for group in (market or Market()).get(TRADE + "/data/static", policy="data")["result"]:
        for entry in group["entries"]:
            if entry.get("id") in wanted and str(entry.get("image", "")).startswith("/"):
                data, word = download(IMAGES + entry["image"]), wanted[entry["id"]]
                if data and word in PAGES:
                    keep_trimmed(data, os.path.join(folder, word + ".png"))
                elif data:
                    with open(os.path.join(folder, word + ".png"), "wb") as f:
                        f.write(data)


def keep_trimmed(data, path):
    """Keeps a picture without the empty space around it, so that it fills its place in the menu."""
    from PIL import Image
    with Image.open(io.BytesIO(data)) as picture:
        whole = picture.convert("RGBA")
    whole.crop(whole.getbbox()).save(path)


def fetch_later(folder=FOLDER, done=lambda: None):
    """fetch() beside the window; without the pictures the prices keep their words and the menu its drawn icons. done(): called when it ended."""
    def run():
        with contextlib.suppress(MarketError, OSError, ValueError, KeyError):
            fetch(folder)
        with contextlib.suppress(RuntimeError):  # the window was closed meanwhile
            done()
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
