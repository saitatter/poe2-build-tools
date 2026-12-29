"""Name, tier and range of the modifiers of an item, as the game shows them.

The trade site sends them with each listing, and the game writes them with Ctrl+Alt+C: those are exact. For any other item the
tier is worked out from the value, with Path of Building's data; that is marked, because two modifiers may share one line.
"""
import functools, os, re

from poe2.core.pob_engine import INSTALL
from poe2.items.items import bare, parse
from poe2.trade.listings import clean
from poe2.trade.market import Market
from poe2.trade.rolls import TAGS, rolls_on, template

FILES = {"Jewels": "ModJewel.lua", "Life Flasks": "ModFlask.lua", "Mana Flasks": "ModFlask.lua", "Charms": "ModCharm.lua"}
JEWELS = {"Ruby": "strjewel", "Emerald": "dexjewel", "Sapphire": "intjewel"}
MOD = re.compile(r'type = "(Prefix|Suffix)", affix = "([^"]*)", (.*?), statOrder = .*?level = (\d+), group = "([^"]*)", weightKey = \{(.*?)\}, weightVal = \{(.*?)\}')
NUMBER = re.compile(r"\d+(?:\.\d+)?")
RANGE = re.compile(r"\((-?\d+(?:\.\d+)?)-(-?\d+(?:\.\d+)?)\)|(\d+(?:\.\d+)?)")
HEADER = re.compile(r'\{ (.*?)Modifier(?: "([^"]*)")?(?: \(Tier: (\d+)\))?')
TAG = re.compile(r" \((implicit|rune|enchant|fractured|crafted|desecrated)\)$")
FIELDS = (("enchantMods", " (enchant)"), ("runeMods", " (rune)"), ("implicitMods", " (implicit)"), ("fracturedMods", " (fractured)"),
          ("explicitMods", ""), ("craftedMods", ""), ("desecratedMods", " (desecrated)"))  # the marks that public_tabs.text_of writes


def ranged(text, ranges):
    """"Adds 5 to 9 Damage" with [(4, 6), (8, 11)] is "Adds 5(4-6) to 9(8-11) Damage". Unchanged when the numbers do not belong together."""
    numbers = list(NUMBER.finditer(text))
    if len(numbers) != len(ranges):  # a number that never changes is in the text too
        fits = [[n for n in numbers if low <= float(n.group()) <= high] for low, high in ranges]
        if any(len(some) != 1 for some in fits):
            return text
        numbers = [some[0] for some in fits]
    for number, (low, high) in sorted(zip(numbers, ranges), key=lambda pair: -pair[0].start()):
        if low != high:
            text = "%s(%g-%g)%s" % (text[:number.end()], low, high, text[number.end():])
    return text


def of_listing(item):
    """{line as public_tabs.text_of writes it: {"shown": the line with ranges, "parts": [{"side", "name", "tier", "level"}]}}"""
    found = {}
    for field, tag in FIELDS:
        for mod in item.get(field) or []:
            if not isinstance(mod, dict) or not mod.get("mods"):
                continue
            text, parts, ranges = clean(mod.get("description", "")), [], []
            for part in mod["mods"]:
                ends = [sorted((abs(float(m["min"])), abs(float(m["max"])))) for m in part.get("magnitudes") or []]
                ranges = [(a + c, b + d) for (a, b), (c, d) in zip(ranges, ends)] if ranges else [tuple(e) for e in ends]
                tier = re.match(r"([PS])(\d+)$", part.get("tier") or "")
                if tier:
                    parts.append({"side": "Prefix" if tier.group(1) == "P" else "Suffix", "name": part.get("name", ""), "tier": int(tier.group(2)),
                                  "level": part.get("level")})
            lines = (text + tag).split("\n")
            shown = (ranged(text, ranges) + tag).split("\n")
            for number, line in enumerate(lines):
                found[line] = {"shown": shown[number], "parts": [] if number else parts}
    return found


@functools.lru_cache(maxsize=None)
def pool(kind, base="", folder=INSTALL):
    """{modifier with # for numbers: [(side, name, level, ranges, tier, how many tiers)]} on this class of item."""
    tags = {JEWELS.get(base, ""), "jewel"} if kind == "Jewels" else {"flask", kind.split()[0].lower() + "_flask"} if "Flasks" in kind else (
        {"utility_flask", "charm"} if kind == "Charms" else TAGS.get(kind))
    try:
        with open(os.path.join(folder, "Data", FILES.get(kind, "ModItem.lua")), encoding="utf-8") as f:
            text = f.read() if tags else ""
    except OSError:
        return {}
    groups = {}
    for side, name, lines, level, group, keys, weights in MOD.findall(text):
        lines = re.findall(r'"([^"]*)"', lines)
        if len(lines) == 1 and rolls_on(tags, re.findall(r'"([^"]*)"', keys), [float(w) for w in re.findall(r"\d+", weights)]):
            ranges = [tuple(sorted((abs(float(a or c)), abs(float(b or c))))) for a, b, c in RANGE.findall(lines[0])]
            groups.setdefault((template(lines[0]), side, group), []).append((int(level), name, ranges))
    found = {}
    for (line, side, _), tiers in groups.items():
        tiers.sort(key=lambda t: -t[0])
        found.setdefault(line, []).extend((side, name, level, ranges, n, len(tiers)) for n, (level, name, ranges) in enumerate(tiers, 1))
    return found


def estimate(item, line, folder=INSTALL):
    """Like an entry of of_listing(), worked out from the value; None when it fits no modifier, or several."""
    numbers = [float(n) for n in NUMBER.findall(line)]
    fits = [m for m in pool(item["class"], item["base"], folder).get(template(line), [])
            if len(m[3]) == len(numbers) and all(low <= n <= high for n, (low, high) in zip(numbers, m[3]))]
    if len(fits) != 1:
        return None
    side, name, level, ranges, tier, of = fits[0]
    return {"shown": ranged(line, ranges), "parts": [{"side": side, "name": name, "tier": tier, "of": of, "level": level, "guess": True}]}


def count(item, part, folder=INSTALL):
    """How many tiers there are, when Path of Building numbers this one as the site does; else None."""
    return next((m[5] for tiers in pool(item["class"], item["base"], folder).values() for m in tiers
                 if (m[0], m[1], m[4]) == (part["side"], part["name"], part["tier"])), None)


def rows(text, known=None, folder=INSTALL):
    """The item as the game shows it: [(style, text or part)]. Styles: line, property, implicit, rune, enchant, mod, fractured, crafted,
    desecrated, bad, plain, and affix with a part. known: what of_listing() gave for this item."""
    item, known, out, header = parse(text), known or {}, [], None
    for section in re.split(r"^-{6,}$", bare(text), flags=re.M)[1:]:
        lines, started = [line.strip() for line in section.split("\n") if line.strip()], len(out)
        for line in lines:
            found = HEADER.match(line)
            if found:
                header = found.group(1).strip().split() or [""]
                side = next((s for s in ("Prefix", "Suffix") if s in header), None)
                header = next((s.lower() for s in header if s in ("Implicit", "Fractured", "Crafted", "Desecrated")), "mod")
                if side and found.group(3):
                    part = {"side": side, "name": found.group(2) or "", "tier": int(found.group(3)), "level": None}
                    out.append(("affix", dict(part, of=count(item, part, folder))))
                continue
            tag = TAG.search(line)
            words = line[:tag.start()] if tag else line
            plain = re.sub(r"(\d)\(-?[\d.]+--?[\d.]+\)", r"\1", words)
            style = tag.group(1) if tag else header if header else "mod" if plain in item["mods"] else None
            if style:
                info = known.get(line)
                if not info and not header and style in ("mod", "fractured"):
                    info = estimate(item, words, folder)
                for part in (info or {}).get("parts", []):
                    out.append(("affix", part if part.get("of") else dict(part, of=count(item, part, folder))))
                out.append((style, TAG.sub("", info["shown"]) if info else words))
            elif re.match(r"[A-Z][\w ]+: ", line):
                out.append(("property", line))
            else:
                out.append(("bad" if line in ("Corrupted", "Twice Corrupted", "Unidentified") else "plain", line))
        header = None
        if len(out) > started:
            out.insert(started, ("line", ""))
    return out


def file_of(open_path):
    return os.path.join(os.path.dirname(open_path), "item_affixes.json")


def keep(open_path, found, partial=False):
    """found: {text of the item: of_listing()}. partial: beside what is there already."""
    new = {bare(text): mods for text, mods in found.items()}
    Market._save(file_of(open_path), dict(Market._load(file_of(open_path)), **new) if partial else new)
