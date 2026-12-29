"""Parse the text PoE2 puts on the clipboard for an item (Ctrl+C or Ctrl+Alt+C)."""
import os, re

SEPARATOR = "====="


def is_item(text):
    return text.startswith(("Item Class:", "Rarity:"))


def read_items(path):
    """Item texts from a collector or scanner file.

    The scanner marks each block "===== tab row,column =====": a big item appears once per cell, so equal
    texts in touching cells are one item, unless the marker ends with the size of the item ("2x3"). Each cell of a stackable is its own stack. The same text in the same
    cell is a tab that was scanned twice.
    """
    if not os.path.exists(path):
        return []
    with open(path, encoding="utf-8-sig") as f:
        text = f.read().replace("\ufeff", "").replace("\r\n", "\n")
    parts = re.split(r"^(=====.*)$", text, flags=re.M)
    found, cells = [], {}
    for marker, block in zip([""] + parts[1::2], parts[0::2]):
        block = block.strip()
        if not is_item(block):
            continue
        cell = re.match(r"===== (\S+) (\d+),(\d+)( \d+x\d+)? =====", marker)
        if cell and cell.group(1).startswith("gone"):  # marked in the stash window as no longer in the tab
            continue
        if cell:
            tab, row, column = cell.group(1), int(cell.group(2)), int(cell.group(3))
            seen = cells.setdefault((tab, block), set())
            reach = 0 if "Stack Size:" in block or cell.group(4) else 1
            touching = any(abs(row - r) + abs(column - c) <= reach for r, c in seen)
            seen.add((row, column))
            if touching:
                continue
        found.append(block)
    return found


def bare(text):
    """The text without the price note: the same item before and after it was listed or its price changed."""
    return re.sub(r"\n-{6,}\nNote: [^\n]*", "", text.replace("\r\n", "\n")).strip()


def parse(text):
    sections = [[l.strip() for l in s.strip().split("\n") if l.strip()]
                for s in re.split(r"^-{6,}$", text.replace("\r\n", "\n"), flags=re.M)]
    head, names = {}, []
    for line in sections[0]:
        key, colon, value = line.partition(": ")
        if colon and key in ("Item Class", "Rarity"):
            head[key] = value
        else:
            names.append(line)
    body = [l for s in sections[1:] for l in s]

    def number(label):
        for line in body:
            match = re.match(label + r": \+?(\d[\d,.]*)", line)
            if match:
                return int(re.sub(r"\D", "", match.group(1)))
        return 0

    item = {
        "text": text, "class": head.get("Item Class", ""), "rarity": head.get("Rarity", ""),
        "name": names[0] if names else "?", "base": names[-1] if names else "?",
        "ilvl": number("Item Level"), "quality": number("Quality"), "stack": number("Stack Size") or 1,
        "level": number("Level"), "sockets": sum(len(l.split(":")[1].split()) for l in body if l.startswith("Sockets:")),
        "corrupted": "Corrupted" in body or "Twice Corrupted" in body, "twice": "Twice Corrupted" in body,
        "evasion": any(l.startswith("Evasion Rating:") for l in body) and not any(l.startswith("Armour:") for l in body), "unidentified": any(re.match(r"Unidentified( \(Tier \d+\))?$", l) for l in body), "mods": [],
        "fractured": [],  # the modifiers that cannot be changed any more, also in "mods"
        "note": next((l[6:] for l in body if l.startswith("Note: ")), ""),  # the price it is listed for: "~price 2 chaos"
    }
    if item["rarity"] == "Normal":  # the game puts it before the base when quality or sockets are above the usual
        item["base"] = re.sub("^Exceptional ", "", item["base"])
    item["title"] = ", ".join(names) or "?"

    # explicit modifiers: everything after "Item Level", without implicits, runes and enchants
    started, header = False, ""
    for section in sections[1:]:
        if any(l.startswith("Item Level:") for l in section):
            started = True
            continue
        if not started:
            continue
        for line in section:
            if line.startswith("{"):
                header = line
                continue
            # advanced copy marks every modifier with a header; anything else there is help or flavour text
            if "{ " in text and "Modifier" not in header:
                continue
            if "Implicit" in header or re.search(r"\((rune|implicit|enchant)\)$", line):
                continue
            if line in ("Corrupted", "Twice Corrupted", "Mirrored") or line.startswith(("Note:", '"', "Unidentified")):
                continue
            fixed = "Fractured" in header or "(fractured)" in line
            line = re.sub(r"\((?:crafted|desecrated|fractured|augmented)\)", "", line).split(" \u2014 ")[0]
            line = re.sub(r"(\d)\(-?[\d.]+--?[\d.]+\)", r"\1", line)  # advanced copy: "38(36-40)"
            item["mods"].append(line.strip())
            if fixed:
                item["fractured"].append(line.strip())
        header = ""
    return item
