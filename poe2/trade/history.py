"""Prices already learned, so that the trade site is asked less.

Every price a search gave is kept with the shape of the item (kind and modifiers). An item then needs no search when
  - you sold one like it lately: what it really brought;
  - one like it was searched lately: that answer again;
  - every modifier it has was seen on several items of its kind that nearly all turned out cheap, with rolls at least as high.
The last one is a prediction. It never becomes advice to destroy an item, and every fifth such item is searched anyway: an
expensive one among them ends the predictions for its modifiers. An item near a well paid combination is always searched.
"""
import os, re, statistics, time

from poe2.core import config, store
from poe2.trade import rules, sales

FILE = os.path.join(config.ROOT, "data", "price_history")
KEPT = 3000
SAME_FOR, SOLD_FOR, SEEN_FOR = 3 * 86400, 14 * 86400, 7 * 86400
CLOSE = 0.25      # rolls this far apart are "like it"
CHEAP = 2.0       # exalted
SUPPORT, SHARE = 5, 0.9  # cheap items a modifier must have been seen on, and the part of all of them that must be cheap
CONTROL = 5       # one in this many predicted items is searched anyway


def shape(mods):
    """[(modifier without numbers, its first numbers as one value)], sorted."""
    found = []
    for mod in mods:
        numbers = [float(n) for n in re.findall(r"\d+(?:\.\d+)?", re.sub(r"\(-?[\d.]+--?[\d.]+\)", "", mod))][:2]
        found.append([rules.template(mod), sum(numbers) / len(numbers) if numbers else 0.0])
    return sorted(found)


def sound(row):
    """Whether the price can be used. Until 2026-12-29 the price of few listings was the middle of those read, far too much."""
    return "by" in row or row["price"].get("matches") is None or row["price"]["matches"] >= 20


def alike(one, other):
    return [t for t, _ in one] == [t for t, _ in other] and all(abs(a - b) <= CLOSE * max(abs(a), abs(b), 1) for (_, a), (_, b) in zip(one, other))


class History:
    def __init__(self, market, now=None):
        self.market, self.now = market, now or time.time()
        self.rows = sorted(filter(sound, store.entries(FILE, market.league + "|").values()), key=lambda r: r["time"])
        self.sold = [r for r in sales.rows_of(market.league).values() if r["state"] == "sold" and self.now - r["ended"] < SOLD_FOR]
        self.added = []

    def record(self, item, price):
        """price: what a search or poe.ninja answered for this item; predictions are not learned from."""
        if item["rarity"] not in ("Rare", "Magic") or not price or price.get("history") or price.get("typical") is None:
            return
        row = {"id": sales.identity(item), "class": item["class"], "shape": shape(item["mods"]), "time": price.get("at") or self.now, "by": "cheap quarter",
               "price": {k: price.get(k) for k in ("typical", "low", "matches", "how")}}
        self.added.append(row)

    def save(self):
        if not self.added:
            return
        fresh = {r["id"] for r in self.added}
        self.rows = ([r for r in self.rows if r["id"] not in fresh] + self.added)[-KEPT:]
        store.put(FILE, {"%s|%s" % (self.market.league, r["id"]): r for r in self.added}, keep=KEPT)
        self.added = []

    def like(self, item):
        """What the items of this kind that share at least half of its modifiers were listed for (the median), or None. For the order only."""
        mine = {text for text, _ in shape(item["mods"])}
        near = [r["price"]["typical"] for r in self.rows if mine and r["class"] == item["class"] and 2 * len(mine & {t for t, _ in r["shape"]}) >= len(mine)]
        return statistics.median(near) if near else None

    def estimate(self, item):
        """A price without a search, marked with "history", or None when the trade site has to be asked."""
        if item["rarity"] not in ("Rare", "Magic") or item["corrupted"] or not item["mods"]:
            return None
        mine = shape(item["mods"])
        for row in reversed(self.sold):
            if row["class"] == item["class"] and alike(mine, shape(row.get("mods", []))):
                return {"history": "sold", "typical": row["got"], "low": row["got"], "matches": None, "how": "you sold one like it"}
        known = [r for r in self.rows if r["class"] == item["class"] and self.now - r["time"] < SEEN_FOR]
        for row in reversed(known):
            if self.now - row["time"] < SAME_FOR and alike(mine, row["shape"]):
                return dict(row["price"], history="same", how="one like it was searched: " + str(row["price"]["how"]))
        return self._cheap(item, mine, known)

    def _cheap(self, item, mine, known):
        like = []
        for text, value in mine:
            rows = [r for r in known if any(t == text for t, _ in r["shape"])]
            cheap = [r for r in rows if r["price"]["typical"] < CHEAP]
            if len(cheap) < SUPPORT or len(cheap) < SHARE * len(rows) or value > max(v for r in cheap for t, v in r["shape"] if t == text):
                return None
            like += cheap
        if int(sales.identity(item), 16) % CONTROL == 0:
            return None  # the control: searched to see that the prediction still holds
        value = statistics.median(r["price"]["typical"] for r in like)
        return {"history": "cheap", "typical": value, "low": value, "matches": None,
                "how": "items with these modifiers were cheap (%d seen)" % len({r["id"] for r in like})}
