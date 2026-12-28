"""Jewel sockets one to a few points away (or allocated and empty) and the plain jewel worth putting in them.

Used by what_next. The jewel is made of modifiers any Emerald, Ruby or Sapphire can roll, at middle rolls, so it is not a
listing: search_item finds one.
"""
from poe2.core import config
from poe2.core.measure import UPTIME, after_hit, average, change, combined, gains, lasting, problems, tables, text_file

NEAR = 3  # most points for a socket
MODIFIERS = 3  # a jewel with four wanted ones is rare and dear
BASES = ("Emerald", "Ruby", "Sapphire")


def _rows(engine, xml, conditions, sometimes, uptime, **args):
    """{line key: measured change against the build as it is}"""
    found = tables(engine, xml, "sockets.lua", conditions, sometimes, near=NEAR, **args)
    hit = after_hit(engine, xml, "sockets.lua", conditions, near=NEAR, **args)
    size = {"base": 1, "socket": 3, "jewel": 3, "mod": 5}
    keyed = [[{tuple(line[:size[line[0]]]): line[size[line[0]]:] for line in lines} for lines in state] for state in found]
    after = {tuple(line[:size[line[0]]]): combined([line[size[line[0]]:]], 0) for line in hit}
    base = ("base",)
    old = combined([lines[base] for lines in keyed[0]], 0)
    rows = {}
    for key in keyed[0][0]:
        new = combined([lines[key] for lines in keyed[0]], 0)
        damage = change([[float(lines[key][0]) for lines in state] for state in keyed], [[float(lines[base][0]) for lines in state] for state in keyed])
        row = {"damage": average(damage, uptime), "broken": problems(new, old),
               **lasting(gains(new, old)[1], gains(after[key], after[base])[1])}
        rows[key] = dict(row, score=row["damage"] + config.EHP_WEIGHT * row["ehp"])
    return rows


def jewels(rows, empty):
    """[(base, modifier texts)]: for every base the modifiers that gain most over the empty socket, at most two prefixes, two
    suffixes and one of a group."""
    found = []
    for base in BASES:
        mods = sorted(((row["score"] - empty, key) for key, row in rows.items() if key[0] == "mod" and key[1] == base and not row["broken"]),
                      key=lambda m: (-m[0], m[1]))
        chosen = []
        for gain, (_, _, kind, group, text) in mods:
            if gain > 0.2 and len(chosen) < MODIFIERS and group not in [c[1] for c in chosen] and [c[0] for c in chosen].count(kind) < 2:
                chosen.append((kind, group, text))
        if chosen:
            found.append((base, [text for _, _, text in chosen]))
    return found


def rank(engine, xml, conditions="", sometimes="", uptime=UPTIME):
    """The best jewel for every socket near the build, best first: {"socket", "points", "base", "mods", "score", "damage", ...}"""
    rows = _rows(engine, xml, conditions, sometimes, uptime)
    near = [(int(key[2]), key[1]) for key in rows if key[0] == "socket"]
    if not near:
        return []
    nearest = next(rows[key] for key in rows if key[0] == "socket")
    options = jewels(rows, nearest["score"])
    if not options:
        return []
    texts = ["Rarity: RARE\nNew\n%s\nItem Level: 80\nImplicits: 0\n%s" % (base, "\n".join(mods).replace(" / ", "\n")) for base, mods in options]
    with text_file(texts) as path:
        whole = _rows(engine, xml, conditions, sometimes, uptime, items=path)
    found = []
    for points, socket in near:
        fits = [(row["score"], int(key[1])) for key, row in whole.items() if key[0] == "jewel" and key[2] == socket and not row["broken"]]
        if fits:
            best = max(fits, key=lambda f: (f[0], -f[1]))[1]
            base, mods = options[best - 1]
            found.append(dict(whole["jewel", str(best), socket], socket=socket, points=points, base=base, mods=mods))
    return sorted(found, key=lambda r: (-r["score"], r["points"]))


def offer(row):
    """The row as what_next lists it."""
    points = "%d new passive point%s" % (row["points"], "" if row["points"] == 1 else "s") if row["points"] else "no new point"
    return {"kind": "socket", "name": "%s in %s jewel socket #%s" % (row["base"], "a new" if row["points"] else "the empty", row["socket"]),
            "score": row["score"], "damage": row["damage"], "ehp": row["ehp"], "calm": row["calm"], "price": 0, "cost": points + " and a jewel",
            "step": None, "how": "middle rolls of: %s; find one with search_item" % "; ".join(row["mods"])}
