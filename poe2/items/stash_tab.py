"""A stash tab as data: the items of a scan file with their prices, what left the tab, and what is said about an item.

No window and no pictures: the app shows it, stash.py answers an agent with it. It needs no third-party packages.
"""
import os, re, time

from poe2.core import store
from poe2.items.items import bare, is_item, parse
from poe2.items.triage import DETAILS

GROUPS = (("All", None), ("Craft first", ("CRAFT",)), ("Sell", ("SELL",)), ("Not known yet", ("CHECK", "BASE", None)),
          ("For you", ("EQUIP",)), ("Salvage", ("SALVAGE",)), ("Disenchant", ("DISENCHANT",)), ("Little value", ("KEEP",)), ("Not done", ()))
SAYS = {"CRAFT": "CRAFT FIRST, THEN SELL", "SELL": "SELL AS IT IS", "EQUIP": "BETTER THAN WHAT YOU WEAR", "CHECK": "CHECK BY HAND",
        "BASE": "CRAFTING BASE", "KEEP": "LITTLE VALUE", "SALVAGE": "SALVAGE", "DISENCHANT": "DISENCHANT", None: "NOT PRICED YET"}


def read_scan(path):
    """[(row, column, height, width, text)] of a scan file."""
    with open(path, encoding="utf-8-sig") as f:
        parts = re.split(r"^===== (?!gone)\S+ (\d+),(\d+)(?: (\d+)x(\d+))? =====$", f.read().replace("\r\n", "\n"), flags=re.M)
    rows = zip(parts[1::5], parts[2::5], parts[3::5], parts[4::5], parts[5::5])
    return [(int(r), int(c), int(h or 1), int(w or 1), text.split("\n=====")[0].strip()) for r, c, h, w, text in rows if is_item(text.strip())]


def noted(note, rates):
    """What a price note ("~price 2 chaos") asks, in exalted; None without one or without the rate of its orb."""
    found = re.match(r"~\S+ ([\d.]+) (\S+)", note)
    rate = found and dict(rates, exalted=1.0).get(found.group(2))
    return float(found.group(1)) * rate if rate else None


def load(path, details=DETAILS):
    """(items, {"divine", "chaos"}, notes). An item is what triage saved for the same text, with its "cell" and "state"."""
    saved = store.load(details)
    known = {bare(item["text"]): item for item in saved.get("items", [])}
    found = []
    for row, column, height, width, text in read_scan(path) if os.path.exists(path) else []:
        item = known.get(bare(text))
        if item is None:
            plain = parse(text)
            item = dict({k: plain[k] for k in ("text", "title", "class", "rarity", "ilvl", "corrupted", "unidentified")},
                        verdict=None, why="", worth=None, price=None, craft=None, listed=None, closest=[])
        if item["text"].strip() != text or item["listed"] is None and "\nNote: " in text:  # listed, or its price changed, since it was priced
            item = dict(item, text=text, listed=noted(parse(text)["note"], saved.get("rates", {})))
        found.append(dict(item, cell=(row, column, height, width), state=item.get("state") or ("done" if item["verdict"] else "waiting")))
    notes = []
    if saved.get("problem"):
        notes.append("prices stopped: " + saved["problem"])
    if saved.get("left"):
        notes.append("%d items not priced yet" % saved["left"])
    if saved.get("aged"):
        notes.append(saved["aged"])
    return found, saved.get("rates", {}), notes


def money(value, rates, short=False):
    divine, chaos = rates.get("divine"), rates.get("chaos")
    if value is None:
        return "?"
    if divine and value >= 0.95 * divine:
        return "%.1f div" % (value / divine)
    number = lambda some: ("%.1f" % some).replace(".0", "") if some < 10 else "%.0f" % some
    if chaos and value >= 0.95 * chaos:  # asked in the orb a buyer would be asked for
        return "%s chaos" % number(value / chaos) + ("" if short else " (%.0f ex)" % value)
    return number(value) + " ex"


def unsure(item):
    """Whether the asking prices say little: few listings, or some that are far cheaper."""
    price = item["price"] or {}
    return bool(item["worth"] and price.get("matches") and (price["matches"] < 20 or price.get("low") and item["worth"] > 4 * price["low"]))


def listed_price(item):
    """What the item is listed for in exalted: as marked here, else as the price note on it said; None when not listed."""
    mark = item.get("mark") or {}
    if mark.get("state") == "listed":
        return mark.get("asked")
    return None if mark else item.get("listed")


def age(seconds):
    for size, word in ((86400, "day"), (3600, "hour"), (60, "minute")):
        if seconds >= size:
            number = int(seconds // size)
            return "%d %s%s ago" % (number, word, "" if number == 1 else "s")
    return "just now"


LEGEND = [("head", "WHAT THE MARKS MEAN"), ("plain", "Green frame: sell. Purple: craft first. Blue: better than what you wear."),
          ("plain", "Orange: check by hand. Brown: salvage or disenchant. Grey: little value."),
          ("plain", "Blue price at the bottom: what you listed it for."),
          ("plain", "A question mark after a price: few listings, or far apart."), ("plain", "no price: nothing was found, not worth nothing.")]


def matches(item, wanted):
    """Whether the words typed in the search field are in the name, class or modifiers of the item."""
    have = " ".join((item["title"], item["class"], item["text"])).lower()
    return all(word in have for word in wanted.lower().split())


def details(item, rates):
    """[(style, text)] about one item. Styles: title, head, big, plain, good, bad, quiet"""
    cost = lambda value: money(value, rates)
    out = [("title", item["title"]), ("quiet", " | ".join(filter(None, [item["rarity"], item["class"], "item level %d" % item["ilvl"] if item["ilvl"] else "",
                                                                       "corrupted" if item["corrupted"] else ""]))),
           ("big", SAYS[item["verdict"]])]
    state, mark, learned = item.get("state", "done"), item.get("mark"), item.get("learned") or {}
    if state != "done":
        out.append(("bad", {"working": "Being priced now.", "failed": "Pricing failed; press Price items to try again."}.get(state, "Waiting to be priced.")))
        if state == "waiting" and item.get("likely") == "cheap":
            out.append(("quiet", "Probably cheap by its modifiers, so it is searched late. That is a guess from asking prices: do not destroy it for that."))
    if mark:
        value = mark.get("got") if mark["state"] == "sold" else mark.get("asked")
        out.append(("good", "Marked %s%s" % (mark["state"], " for " + cost(value) if value and mark["state"] != "withdrawn" else "")))
    price, worth, craft = item["price"] or {}, item["worth"], item["craft"]
    out.append(("head", "PRICE"))
    if worth is not None:
        out.append(("good", "Ask about " + cost(worth)))
        if price.get("at"):
            out.append(("quiet", "Searched " + age(time.time() - price["at"])))
        if price.get("history"):
            out.append(("quiet", "Not searched now: " + price["how"]))
        elif price.get("matches"):
            out.append(("plain", "Cheapest similar: %s | %s listings" % (cost(price.get("low")), price["matches"])))
            out.append(("quiet", "Compared by: " + price["how"]))
            if price["matches"] < 20:
                out.append(("bad", "Few listings: this price is uncertain."))
            if price.get("low") and worth > 4 * price["low"]:
                out.append(("bad", "The asking prices are far apart: lower it step by step if it does not sell."))
        if item["listed"] and item["listed"] > 1.5 * worth:
            out.append(("bad", "You list it for %s: probably too much." % cost(item["listed"])))
        elif item["listed"] and item["listed"] < 0.7 * worth:
            out.append(("bad", "You list it for %s: probably too little." % cost(item["listed"])))
    else:
        out.append(("bad", "Identify it first." if item["unidentified"] else "No price known. Do not destroy it before checking."))

    if item["text"]:
        out.append(("item", ""))  # the window draws it here
    grade = item.get("grade")
    if grade:
        out += [("head", "VALUE SCORE"), ("good" if grade["score"] >= 80 else "plain", "%d of 100 by its modifiers, about %s" % (grade["score"], cost(grade["typical"])))]
        out += [("quiet", "%s: x%g" % (" with ".join(name.replace("#", "").replace("  ", " ").strip() for name in names), times)) for names, times in grade["parts"]]
        out.append(("quiet", "Learned from earlier prices; half of the time within x%.1f. The searched price counts, not this one." % grade["within"]))
    if learned.get("says"):
        out.append(("head", "YOUR SALES SAY"))
        if learned.get("price"):
            out.append(("good", "Ask about %s instead" % cost(learned["price"])))
        out += [("quiet", line) for line in learned["says"]]
    if item.get("uses"):
        out.append(("head", "OTHER USES"))
        out += [("bad" if use["warning"] else "good" if use["value"] else "plain", use["says"]) for use in item["uses"]]
    out.append(("head", "CRAFTING FOR PROFIT"))
    if craft and craft.get("steps"):
        out.append(("good", "About +%s on average, for ~%s of materials" % (cost(craft["net"]), cost(craft["cost"]))))
        out.append(("plain", "Profit in %.0f%% of the tries, worth less than now in %.0f%%." % (craft["better"] * 100, craft["worse"] * 100)))
        for number, step in enumerate(craft["steps"], 1):
            stop = "" if step["stop"] is None else "\n    only while it would list for less than " + cost(step["stop"])
            out.append(("plain", "%d. %s (~%s)%s" % (number, step["name"], cost(step["cost"]), stop)))
        out += [("quiet", "%.0f%%: %s (%s)" % (hit["chance"] * 100, hit["name"], hit["needs"])) for hit in craft["hits"]]
        out.append(("quiet", "An average from community odds, not a promise. Copy the item and plan again after every step."))
    elif craft is None:
        out.append(("bad", "Not tried."))
    elif craft["says"] == "no":
        out.append(("plain", "Not worth it: " + craft["why"] + "."))
    else:
        out.append(("plain" if craft["says"] == "-" else "bad", craft["why"][:1].upper() + craft["why"][1:] + "."))
    if item["closest"]:
        out.append(("quiet", "Better paid combinations it is closest to:"))
        for name, asked, needs in item["closest"]:
            out.append(("plain", "%s: ~%s" % (name, cost(asked))))
            out += [("good" if part >= 1 else "quiet", "    %s %s%s" % ("has" if part >= 1 else "needs", need, " (%.0f%% there)" % (part * 100) if 0 < part < 1 else ""))
                    for need, part in needs]
    notes = [n for n in re.split(r"; (?![^(]*\))", item["why"]) if n and not n.startswith(("~", "on trade only ~", "listed now", "no price:", "unidentified"))]
    if notes:
        out += [("head", "NOTES")] + [("plain", n[:1].upper() + n[1:]) for n in notes]
    return out


def selling(items):
    """What the items to sell ask for together, in exalted."""
    return sum(i["worth"] for i in items if i["verdict"] in ("SELL", "CRAFT") and i["worth"])


def total(items, rates):
    count = sum(bool(i["verdict"] in ("SELL", "CRAFT") and i["worth"]) for i in items)
    gain = sum((i["craft"] or {}).get("net") or 0 for i in items if i["verdict"] == "CRAFT")
    return "%d items | %d to sell, asking up to %s together%s" % (len(items), count, money(selling(items), rates),
                                                           " | crafting first: about +%s" % money(gain, rates) if gain else "")


def in_group(item, group):
    if group == "Not done":
        return item.get("state", "done") != "done"
    kinds = dict(GROUPS)[group]
    return kinds is None or item["verdict"] in kinds


# -- items an import did not find any more
def left_file(base):
    """Beside the scan file of Tab 1: what left the public tabs and is not settled yet."""
    return os.path.join(os.path.dirname(base), "left_public")


def same_item(item):
    """Equal for the same item in two imports. Not by the class: older imports wrote it wrong. item: from items.parse"""
    return item["title"], item["ilvl"], tuple(item["mods"])


# -- items that left the tab: their block stays in the list, marked "gone", so that they can be brought back
MARKER = re.compile(r"^===== (\S+) (\d+),(\d+)( \d+x\d+)? =====$")


def _blocks(path):
    """[[marker line, the lines after it]] of a scan file."""
    blocks = []
    with open(path, encoding="utf-8-sig") as f:
        for line in f.read().replace("\r\n", "\n").split("\n"):
            if MARKER.match(line):
                blocks.append([line, []])
            elif blocks:
                blocks[-1][1].append(line)
    return blocks


def _save(path, blocks):
    with open(path + ".new", "w", encoding="utf-8", newline="\n") as f:
        f.write("".join("%s\n%s\n" % (marker, "\n".join(lines).strip("\n")) for marker, lines in blocks))
    os.replace(path + ".new", path)


def _retag(marker, tag):
    return "===== %s %s" % (tag, marker.split(" ", 2)[2])


def add(path, items, elsewhere=()):
    """Adds items [(row, column, height, width, text)] to a scan file without taking any away. An item that is at its place
    gets the new text. Left out: one that is in the file at another place or left it, one in "elsewhere" (same_item of
    items in other tabs), and one that would lie on another. Returns the places (row, column) written."""
    blocks = _blocks(path) if os.path.exists(path) else []
    there = []  # [(block, gone, (row, column, height, width), same_item)]
    for block in blocks:
        found = MARKER.match(block[0])
        height, width = (int(v) for v in (found.group(4) or " 1x1").split("x"))
        text = "\n".join(block[1]).strip()
        if is_item(text):
            there.append((block, found.group(1).startswith("gone"), (int(found.group(2)), int(found.group(3)), height, width), same_item(parse(text))))
    written = []
    for row, column, height, width, text in items:
        item = same_item(parse(text))
        here = next((b for b, left, cell, other in there if not left and cell[:2] == (row, column) and other == item), None)
        if here:
            here[1] = text.split("\n")
        elif (item in elsewhere or any(other == item for _, _, _, other in there)
              or any(not left and row < r + h and r < row + height and column < c + w and c < column + width for _, left, (r, c, h, w), _ in there)):
            continue
        else:
            block = ["===== public %d,%d %dx%d =====" % (row, column, height, width), text.split("\n")]
            blocks.append(block)
            there.append((block, False, (row, column, height, width), item))
        written.append((row, column))
    _save(path, blocks)
    return written


def take_out(path, cell, how):
    """The item at cell (row, column, ...) left the tab. how: salvaged, disenchanted, sold or removed."""
    blocks = _blocks(path)
    for block in blocks:
        found = MARKER.match(block[0])
        if not found.group(1).startswith("gone") and (int(found.group(2)), int(found.group(3))) == tuple(cell[:2]):
            block[0] = _retag(block[0], "gone-%s@%d" % (how, time.time() * 1000))
            _save(path, blocks)
            return True
    return False


def gone(path):
    """[(when, how, (row, column, height, width))] of the items that left, the last one at the end."""
    found = []
    for marker, _ in _blocks(path) if os.path.exists(path) else []:
        match = MARKER.match(marker)
        tag = re.match(r"gone-(\w+)@(\d+)$", match.group(1))
        if tag:
            height, width = (int(v) for v in (match.group(4) or " 1x1").split("x"))
            found.append((int(tag.group(2)), tag.group(1), (int(match.group(2)), int(match.group(3)), height, width)))
    return sorted(found)


def bring_back(path):
    """Puts the item that left last back. False when none left."""
    left = gone(path)
    if not left:
        return False
    blocks = _blocks(path)
    for block in blocks:
        if re.match(r"===== gone-\w+@%d " % left[-1][0], block[0]):
            block[0] = _retag(block[0], "hand")
    _save(path, blocks)
    return True
