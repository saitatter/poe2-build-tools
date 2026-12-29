"""The game's own pictures of the orbs that prices are given in.

They belong to Grinding Gear Games, so they are not part of this project: the first time the window is opened they are fetched from
the address the trade site itself gives, and kept in data/icons.
"""
import os, threading, urllib.request

from poe2.core import config
from poe2.trade.market import TRADE, Market, MarketError

FOLDER = os.path.join(config.ROOT, "data", "icons")
ORBS = {"ex": "exalted", "chaos": "chaos", "div": "divine"}  # as written in a price: the id of the orb on the site
IMAGES = "https://web.poecdn.com"
MOST = 200000  # bytes; the pictures are about 10 kB each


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
                with urllib.request.urlopen(urllib.request.Request(IMAGES + entry["image"], headers={"User-Agent": "stash-window"}),
                                            timeout=30) as answer:
                    data = answer.read(MOST)
                if data.startswith(b"\x89PNG"):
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
