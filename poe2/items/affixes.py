"""Name, tier and range of the modifiers of an item, as the game shows them.

The trade site sends them with each listing, and the game writes them with Ctrl+Alt+C: those are exact. For any other item the
tier is worked out from the value, with Path of Building's data; that is marked, because two modifiers may share one line.
"""
import functools, os, re

from poe2.core import store
from poe2.core.pob_engine import INSTALL
from poe2.items.items import bare, parse
from poe2.trade.listings import clean
from poe2.trade.rolls import TAGS, rolls_on, template

FILES = {"Jewels": "ModJewel.lua", "Life Flasks": "ModFlask.lua", "Mana Flasks": "ModFlask.lua", "Charms": "ModCharm.lua"}
JEWELS = {"Ruby": "strjewel", "Emerald": "dexjewel", "Sapphire": "intjewel"}
MOD = re.compile(r'type = "(Prefix|Suffix)", affix = "([^"]*)", (.*?), statOrder = .*?level = (\d+), group = "([^"]*)", weightKey = \{(.*?)\}, weightVal = \{(.*?)\}')
NUMBER = re.compile(r"\d+(?:\.\d+)?")
RANGE = re.compile(r"\((-?\d+(?:\.\d+)?)-(-?\d+(?:\.\d+)?)\)|(\d+(?:\.\d+)?)")
HEADER = re.compile(r'\{ (.*?)Modifier(?: "([^"]*)")?(?: \(Tier: (\d+)\))?')
TAG = re.compile(r" \((implicit|rune|enchant|fractured|crafted|desecrated)\)$")
LINK, UNLINK = "\ue000", "\ue001"  # around the words that the site links and the game underlines
RUNIC = re.compile(r"(?:Runeforged|Runemastered|Runefather's) ")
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


def marked(text):
    """Text of the site, "[Attack|Attacks]", with LINK and UNLINK around the words."""
    return re.sub(r"\[(?:[^\]|]*\|)?([^\]]*)\]", LINK + r"\1" + UNLINK, text)


def bare_words(text):
    return text.replace(LINK, "").replace(UNLINK, "")


def of_listing(item):
    """{line as public_tabs.text_of writes it: {"shown": the line with ranges, "parts": [{"side", "name", "tier", "level"}]}},
    and under "" what else is on it: {"properties" and "skills": [[name, [[value, its colour]]]], "requires": [[text, colour]], "flavour": [lines],
    "frame": the kind of its frame, "sign": what stands at the ends of the frame}"""
    found = {"": {"properties": [_filled(p) for p in item.get("properties") or [] if p.get("values")], "requires": _needs(item),
                  "skills": [_filled(p) for p in item.get("grantedSkills") or [] if p.get("values")],
                  "flavour": [line.strip() for line in item.get("flavourText") or [] if isinstance(line, str)], "frame": item.get("frameTypeId") or "",
                  "sign": "desecrated" if item.get("desecrated") else "mutated" if item.get("mutated") else ""}}
    for field, tag in FIELDS:
        for mod in item.get(field) or []:
            if not isinstance(mod, dict) or not mod.get("mods"):
                continue
            text, linked, parts, ranges = clean(mod.get("description", "")), marked(mod.get("description", "")), [], []
            style = next((kind for kind in ("fractured", "desecrated", "crafted") if (mod.get("flags") or {}).get(kind)), None)
            mark = tag or (" (%s)" % style if style else "")
            for part in mod["mods"]:
                ends = [sorted((abs(float(m["min"])), abs(float(m["max"])))) for m in part.get("magnitudes") or []]
                ranges = [(a + c, b + d) for (a, b), (c, d) in zip(ranges, ends)] if ranges else [tuple(e) for e in ends]
                tier = re.match(r"([PS])(\d+)$", part.get("tier") or "")
                if tier:
                    parts.append({"side": "Prefix" if tier.group(1) == "P" else "Suffix", "name": part.get("name", ""), "tier": int(tier.group(2)),
                                  "level": part.get("level")})
            lines = (text + mark).split("\n")
            shown = ranged(linked, ranges).split("\n")
            for number, line in enumerate(lines):
                found[line] = {"shown": shown[number], "parts": [] if number else parts}
    return found


def _filled(prop):
    """[name, [[value, number of its colour]]] of a property; "Lasts {0} Seconds" has its values in the name."""
    name, values = marked(prop["name"]), [[marked(str(v[0])), v[1]] for v in prop["values"]]
    if prop.get("displayMode") == 3:
        return [re.sub(r"\{(\d+)\}", lambda n: values[int(n.group(1))][0] if int(n.group(1)) < len(values) else "", name), []]
    return [name, values]


def _needs(item):
    """"Level 78", "114 Dex": the game writes the level behind its name and the others before it."""
    out = []
    for need in item.get("requirements") or []:
        name, (value, colour) = marked(need["name"]), need["values"][0]
        out.append(["%s %s" % (name, value) if need["name"] == "Level" else "%s %s" % (value, name), colour])
    return out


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
    desecrated, bad, plain, affix with a part, and values with (name, [[value, number of its colour]]). known: what of_listing() gave for this item."""
    item, known, out, header = parse(text), known or {}, [], None
    above = known.get("")
    if above:
        out += [("line", "")] + [("values", tuple(p)) for p in above["properties"]]
        if above["requires"]:
            out += [("line", ""), ("values", ("Requires", above["requires"]))]
        if above["skills"]:
            out += [("line", "")] + [("skill", "%s: %s" % (name, LINK + ", ".join(bare_words(v) for v, _ in values) + UNLINK)) for name, values in above["skills"]]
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
                out.append((style, info["shown"] if info else words))
            elif re.match(r"[A-Z][\w ]+: ", line):
                if not above:
                    out.append(("property", line))
            else:
                out.append(("bad" if line in ("Corrupted", "Twice Corrupted", "Unidentified") else "plain", line))
        header = None
        if len(out) > started:
            out.insert(started, ("line", ""))
    if above and above["flavour"]:
        out += [("line", "")] + [("flavour", line) for line in above["flavour"]]
    return out


def structured(text, sent=None, folder=INSTALL):
    """The modifiers one by one, to learn from: [{"kind", "line" with its ranges, "parts": [{"side", "name", "tier", "of", "level"}]}].
    sent: the item as the trade site sent it. A part with "guess" was worked out from the value."""
    found, parts = [], []
    for style, value in rows(text, of_listing(sent) if sent else None, folder):
        if style == "affix":
            parts.append(value)
        elif style in ("implicit", "rune", "enchant", "mod", "fractured", "crafted", "desecrated"):
            found.append({"kind": "explicit" if style == "mod" else style, "line": bare_words(value), "parts": parts})
            parts = []
    return found


def look(item, rows, known=None):
    """(rarity of the frame, whether it is the one of runeforged items, the sign at its ends)"""
    above = (known or {}).get("") or {}
    frame, sign = above.get("frame", ""), above.get("sign", "")
    base = item["title"].split(", ")[-1]
    rarity = "Foil" if re.search("relic|foil", frame, re.I) else "Gem" if frame == "Gem" or "Gems" in item["class"] else item["rarity"]
    return rarity, frame.startswith("Runic") or bool(RUNIC.match(base)), sign or ("desecrated" if any(style == "desecrated" for style, _ in rows) else "")


def file_of(open_path):
    return os.path.join(os.path.dirname(open_path), "public_items")


def keep(open_path, found, partial=False):
    """found: {text of the item: the item as the site sent it}, whole, so that nothing has to be asked for again when more of it is shown.
    partial: beside what is there already."""
    new = {bare(text): item for text, item in found.items()}
    store.put(file_of(open_path), new, replace=not partial)


def sent(open_path, text):
    """The item as the site sent it, or None."""
    return store.entry(file_of(open_path), bare(text))
