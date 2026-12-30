"""What each modifier, and each pair of modifiers, adds to the price of an item: learned from the prices seen so far.

Usage: python -m poe2.trade.worth [CLASS]        for example Rings; without it a line for each kind of item
It learns from three sources, none of which costs a request: the prices of searched items (history.py), every listing that any
search downloaded, and the prices of combinations (combos.py). A price is the product of what its modifiers add: the logarithm is
a sum of weights, one per modifier and kind of item, one per modifier for all kinds, and one per pair. A weight is never negative
and is held near zero until there is enough evidence.
The model tests itself on items it did not learn from. It is only used where it does better there than the usual price of the kind,
only to say what to search first and to stop a cheap prediction, never as a price to sell at. Pairs are used if they help in that test.
"""
import argparse, bisect, collections, contextlib, json, math, os, time

from poe2.core import cli, config, store
from poe2.trade import history, rules

LISTINGS = os.path.join(config.ROOT, "data", "learned_listings")
MODEL = os.path.join(config.ROOT, "data", "worth_model")
KEPT, MOST = 20000, 4000     # listings on disk; the newest of them that are learned from
NEAR, MOST_WHOLE = 2.0, 5000  # a listing this many times above or below the price is not kept whole; how many are
SEEN_FOR = 30 * 86400        # older prices are of another economy
FOLDS, LEAST = 5, 60         # parts of the test, and searched items without which there is no model
ROUNDS = 40
AGAIN, GROWN = 86400, 1.1    # learned again after a day, if there is this much more to learn from
TRUST = {"searched": 1.0, "listing": 0.5, "combination": 0.5}
FLOOR = 0.5                  # exalted: cheaper is all the same
RESISTANCE = "resistance"    # all elemental ones of an item together, as in combos.py: which element it is hardly matters
UNSEEN = ("dps", "pdps")     # needs of combinations that are no modifiers: such a price teaches nothing here
SURE = 0.3                   # agreement of the order (-1 to 1) from which the model is used


def rolls_of(shape):
    """{modifier: roll} of a shape from history.py, the same modifier added up, the elemental resistances as one."""
    found = {}
    for text, value in shape:
        if "resistance" in text and text.startswith("+#% to "):
            several = 3 if "all elemental" in text else sum(element in text for element in ("fire", "cold", "lightning"))
            if several and "maximum" not in text:
                found[RESISTANCE] = found.get(RESISTANCE, 0) + several * value
            if "chaos" not in text and several:
                continue
            text = "+#% to chaos resistance" if several else text
        found[text] = found.get(text, 0) + value
    return found


def note(market, item_class, entries, of=None, when=None):
    """Keeps the modifiers and prices of downloaded listings. of: the identity of the item whose search brought them."""
    from poe2.trade.listings import modifiers
    rows = {}
    for entry in entries:
        price, item = ((entry or {}).get("listing") or {}).get("price"), (entry or {}).get("item") or {}
        rate = price and market.rate(price.get("currency", ""))
        if rate and entry.get("id") and item.get("rarity") in ("Rare", "Magic") and not item.get("corrupted") and modifiers(item):
            rows["%s|%s" % (market.league, entry["id"])] = {"class": item_class, "shape": history.shape(modifiers(item)), "price": price["amount"] * rate,
                                                           "time": when or time.time(), "of": of}
    if rows:
        with contextlib.suppress(OSError):  # a price is worth more than what is learned from it
            store.put(LISTINGS, rows, keep=KEPT)


def whole_file():
    return os.path.join(os.path.dirname(LISTINGS), "market_items")


def keep_whole(market, item_class, listings, typical):
    """The listings that a price rests on, whole, to learn rules and weights from later. listings: [(entry, its value in exalted)].
    Those far from the price say little about what such an item brings."""
    rows = {"%s|%s" % (market.league, entry["id"]): {"class": item_class, "item": entry["item"], "listing": entry.get("listing"), "worth": value,
                                                      "typical": typical, "time": time.time()}
            for entry, value in listings if entry.get("id") and entry.get("item") and typical and typical / NEAR <= value <= typical * NEAR}
    if rows:
        with contextlib.suppress(OSError):
            store.put(whole_file(), rows, keep=MOST_WHOLE)


def look_back(market):
    """The listings that find_upgrades still has from before this module existed."""
    from poe2.trade.find_upgrades import saved_file
    from poe2.trade.kinds import KINDS
    for name, kind in KINDS.items():
        saved = store.load(saved_file(name))
        if saved.get("listings") and saved.get("league") == market.league:
            note(market, kind.item_class, saved["listings"].values(), when=saved.get("began") or saved.get("time") or time.time())


def examples(league, now=None):
    """[(class, source, {modifier: roll}, log2 of the price, identity of the item it belongs to or None)]"""
    from poe2.trade import combos
    since, found = (now or time.time()) - SEEN_FOR, []

    def add(item_class, source, shape, price, of=None):
        found.append((item_class, source, rolls_of(shape), math.log2(max(FLOOR, price)), of))
    for row in store.entries(history.FILE, league + "|").values():
        if row["time"] > since and history.sound(row):
            add(row["class"], "searched", row["shape"], row["price"]["typical"], row["id"])
    recent = sorted((r for r in store.entries(LISTINGS, league + "|").values() if r["time"] > since), key=lambda r: r["time"])
    for row in recent[-MOST:]:
        add(row["class"], "listing", row["shape"], row["price"], row["of"])
    for key, row in store.entries(combos.PRICES, league + "|prices|").items():
        if row.get("price") and row["time"] > since:
            _, _, item_class, mods = key.split("|", 3)
            needs = [(rules.template(text), float(least or 0)) for text, least in json.loads(mods)]
            if not any(text in UNSEEN for text, _ in needs):
                add(item_class, "combination", needs, row["price"])
    return found


def key_of(*parts):
    return "\t".join(parts)


class Model:
    """weights: {key_of(class or "*", modifier) or key_of("pair", modifier, modifier): log2}, tops: the highest roll seen."""

    def __init__(self, weights=None, tops=None, pairs=False, test=None, marks=None):
        self.weights, self.tops, self.pairs, self.test = weights or {}, tops or {}, pairs, test or {}
        self.marks = marks or []  # what it says about the searched items, sorted: the scale of score()

    def features(self, item_class, mods, source="searched"):
        rolls = {}
        for text, value in mods.items():
            top = self.tops.get(key_of(item_class, text))
            rolls[text] = min(1.0, value / top) ** 2 if top and value > 0 else 1.0  # high rolls are worth far more than middle ones
        found = {"all": 1.0, "from " + source: 1.0}
        for text, roll in rolls.items():
            found[key_of(item_class, text)] = found[key_of("*", text)] = roll
        if self.pairs:
            names = sorted(rolls)
            for n, one in enumerate(names):
                for other in names[n + 1:]:
                    found[key_of("pair", one, other)] = rolls[one] * rolls[other]
        return found

    def learn(self, rows, strict=1.0):
        import numpy as np
        for item_class, _, mods, *_ in rows:
            for text, value in mods.items():
                key = key_of(item_class, text)
                self.tops[key] = max(self.tops.get(key, 0), value)
        made = [self.features(c, mods, source) for c, source, mods, *_ in rows]
        seen = collections.Counter(key for features in made for key in features)
        keys = [key for key, count in seen.items() if count >= (3 if key.startswith("pair\t") else 2)]
        place = {key: n for n, key in enumerate(keys)}
        table = np.zeros((len(rows), len(keys)))
        for n, features in enumerate(made):
            for key, value in features.items():
                if key in place:
                    table[n, place[key]] = value
        trust, prices = np.array([TRUST[row[1]] for row in rows]), np.array([row[3] for row in rows])
        free = [("\t" not in key) for key in keys]
        square = (table * trust[:, None]).T @ table + np.diag([0.1 if f else strict * (1.5 if k.startswith("pair\t") else 1) for k, f in zip(keys, free)])
        goal, found = (table * trust[:, None]).T @ prices, np.zeros(len(keys))
        for _ in range(ROUNDS):  # one weight after another, none below zero
            for n in range(len(keys)):
                best = found[n] + (goal[n] - square[n] @ found) / square[n, n]
                found[n] = best if free[n] else max(0.0, best)
        self.weights = {key: round(float(w), 4) for key, w in zip(keys, found) if abs(w) >= 0.01}
        said = sorted(self.guess(c, mods) for c, source, mods, *_ in rows if source == "searched")
        self.marks = [round(said[n * (len(said) - 1) // 100], 3) for n in range(101)] if said else []
        return self

    def score(self, guess):
        """0 to 100: how many of a hundred searched items are worth less, by the same weights."""
        return min(100, bisect.bisect_left(self.marks, round(guess, 3)))

    def guess(self, item_class, mods):
        """log2 of the price"""
        return sum(self.weights.get(key, 0) * value for key, value in self.features(item_class, mods).items())

    def parts(self, item_class, mods):
        """[(modifiers, how many times the price they make)], the largest first."""
        found = collections.Counter()
        for key, value in self.features(item_class, mods).items():
            if "\t" in key and key in self.weights:
                kind, *names = key.split("\t")
                found[tuple(names)] += self.weights[key] * value
        return [(names, 2 ** w) for names, w in found.most_common() if w >= 0.1]

    @property
    def useful(self):
        return self.test.get("order", 0) >= SURE and self.test["order"] > self.test["order of the kind"]


def ranks(values):
    """The place of each value, the middle one for equal values."""
    order, found, n = sorted(range(len(values)), key=lambda k: values[k]), [0.0] * len(values), 0
    while n < len(order):
        end = n
        while end + 1 < len(order) and values[order[end + 1]] == values[order[n]]:
            end += 1
        for k in order[n:end + 1]:
            found[k] = (n + end) / 2
        n = end + 1
    return found


def agreement(one, other):
    """How well two rows of numbers agree in their order, -1 to 1."""
    a, b = ranks(one), ranks(other)
    middle = (len(a) - 1) / 2
    size = math.sqrt(sum((x - middle) ** 2 for x in a) * sum((y - middle) ** 2 for y in b))
    return sum((x - middle) * (y - middle) for x, y in zip(a, b)) / size if size else 0.0


def median(values):
    values = sorted(values)
    return (values[(len(values) - 1) // 2] + values[len(values) // 2]) / 2


def examine(rows, pairs):
    """The model against items it did not see: neither them nor the listings that their own search brought. Only searched items count: they are the ones it is asked about."""
    asked = [n for n, row in enumerate(rows) if row[1] == "searched"]
    guessed, usual, real = [], [], []
    for part in range(FOLDS):
        out = set(asked[part::FOLDS])
        away = {rows[n][4] for n in out}
        known = [row for n, row in enumerate(rows) if n not in out and (row[4] is None or row[4] not in away)]
        model = Model(pairs=pairs).learn(known)
        searched = [row for row in known if row[1] == "searched"]
        for n in sorted(out):
            item_class, _, mods, price, _ = rows[n]
            guessed.append(model.guess(item_class, mods))
            usual.append(median([r[3] for r in searched if r[0] == item_class] or [r[3] for r in searched]))
            real.append(price)
    off = sorted(abs(a - b) for a, b in zip(guessed, real))
    return {"items": len(asked), "order": agreement(guessed, real), "order of the kind": agreement(usual, real), "half within": 2 ** median(off)}


def learn(league, now=None):
    """The better of the models with and without pairs, learned from everything; None while too little was seen."""
    rows = examples(league, now)
    if sum(row[1] == "searched" for row in rows) < LEAST:
        return None
    tests = {pairs: examine(rows, pairs) for pairs in (False, True)}
    pairs = tests[True]["order"] > tests[False]["order"] + 0.01
    return Model(pairs=pairs, test=tests[pairs]).learn(rows)


def model(market, now=None):
    """The model of the league of this market: the kept one, or a new one when there is much more to learn from. None without enough prices or numpy."""
    now, league = now or time.time(), market.league
    kept = store.load(MODEL).get(league) or {}
    if not kept.get("back"):  # once: the listings from before, and nothing that was learned without them
        look_back(market)
        kept = {}
    size = len(store.entries(history.FILE, league + "|")) + len(store.entries(LISTINGS, league + "|"))
    if "weights" in kept and (now - kept["time"] < AGAIN or size < kept["size"] * GROWN and now - kept["time"] < SEEN_FOR):
        return Model(kept["weights"], kept["tops"], kept["pairs"], kept["test"], kept["marks"])
    try:
        made = learn(league, now)
    except ImportError:
        return None
    keep = {"back": True, "time": now, "size": size}
    if made:
        keep.update(weights=made.weights, tops=made.tops, pairs=made.pairs, test=made.test, marks=made.marks)
    if made or not kept:
        with store.transaction(MODEL):
            store.save(MODEL, dict(store.load(MODEL), **{league: keep}))
    return made


def judge(made, item):
    """{"typical", "within", "score", "parts"} for the app and the triage, or None when the model has nothing to say about this item."""
    if not made or not made.useful or item["rarity"] not in ("Rare", "Magic") or not item["mods"]:
        return None
    mods = rolls_of(history.shape(item["mods"]))
    if 2 * sum(key_of(item["class"], text) in made.tops for text in mods) < len(mods):
        return None  # most of its modifiers were never seen on this kind of item
    guess = made.guess(item["class"], mods)
    return {"typical": max(FLOOR, 2 ** guess), "score": made.score(guess), "within": made.test["half within"],
            "parts": [[list(names), round(times, 1)] for names, times in made.parts(item["class"], mods)[:4]]}


def words(found):
    """The learned value in one line."""
    parts = ", ".join("%s x%g" % (" with ".join(names), times) for names, times in found["parts"])
    return "value score %d of 100: about %.3g ex by its modifiers, half of the time within x%.1f%s" % (found["score"], found["typical"], found["within"], ": " + parts if parts else "")


def report(market, item_class=None):
    league, made = market.league, model(market)
    if not made:
        return "Not enough prices yet: at least %d searched items of this league are needed (and numpy). Price a stash tab first." % LEAST
    test = made.test
    lines = ["Learned from the prices seen in %s, tested on %d searched items it did not learn from:" % (league, test["items"]),
             "  order of the items: agreement %.2f (1 is perfect, the usual price of the kind alone gives %.2f); half of the guesses within x%.1f" % (
                 test["order"], test["order of the kind"], test["half within"]),
             "  pairs of modifiers: " + ("used, they made the test better" if made.pairs else "not used, they did not make the test better yet"),
             "  " + ("used to choose what is searched first; never as a price to sell at" if made.useful else "NOT USED for anything yet: it does not do better than the usual price of the kind")]
    classes = sorted({key.split("\t")[0] for key in made.tops})
    if item_class:
        wanted = next((c for c in classes if c.lower().rstrip("s") == item_class.lower().rstrip("s")), None)
        if not wanted:
            return "\n".join(lines + ["Nothing is known about %s. Known: %s" % (item_class, ", ".join(classes))])
        classes = [wanted]
    for name in classes:
        here = [key.split("\t")[1] for key in made.tops if key.split("\t")[0] == name]
        rows = sorted(((sum(made.weights.get(key_of(where, text), 0) for where in (name, "*")), text) for text in here), reverse=True)
        lines.append("%s: a high roll makes the price this many times higher" % name)
        lines += ["  x%-5.1f %s (highest seen %g)" % (2 ** weight, text, made.tops[key_of(name, text)]) for weight, text in rows[:15 if item_class else 4] if weight >= 0.1]
        if made.pairs and item_class:
            pairs = [(weight, key.split("\t")[1:]) for key, weight in made.weights.items() if key.startswith("pair\t") and set(key.split("\t")[1:]) <= set(here)]
            lines += ["  x%-5.1f more for both: %s" % (2 ** weight, " + ".join(names)) for weight, names in sorted(pairs, reverse=True)[:10] if weight >= 0.1]
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("item_class", nargs="?")
    args = parser.parse_args()
    from poe2.trade.market import Market
    cli.run(lambda: report(Market(), args.item_class))


if __name__ == "__main__":
    main()
