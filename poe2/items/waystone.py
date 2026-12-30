"""The words to paste in the search box of the stash so that the game lights up the wanted waystones. Nothing is sent to the game.

The search takes terms in quotes that all have to be found; a term is a regular expression, | is "or" and a leading ! is "not".
"""
import json, os, re

DATA = os.path.join(os.path.dirname(os.path.abspath(__file__)), "waystone_mods.json")
LIMIT = 250  # characters the search box takes
SHORTEST = 5  # a shorter piece of a line could also be in the made up name of a rare waystone
# (key, name, a piece of its line at the top of the item)
TOTALS = (("item_rarity", "Item Rarity", "m rar"), ("pack_size", "Pack Size", "ck size"), ("monster_rarity", "Monster Rarity", "r rar"),
          ("monster_effectiveness", "Monster Effectiveness", "r eff"), ("magic_monsters", "Magic Monsters", "c mon"), ("rare_monsters", "Rare Monsters", "e mon"),
          ("drop_chance", "Waystone Drop Chance", "p cha"), ("item_quantity", "Item Quantity", "m qua"))
# the filter of the trade site for each; two are named there after what they once were
ON_SITE = {"item_rarity": "map_iir", "pack_size": "map_packsize", "monster_rarity": "map_rare_monsters", "monster_effectiveness": "map_magic_monsters", "drop_chance": "map_bonus"}
DELIRIOUS = "enchant.stat_1715784068"
TIERS, REVIVES = (1, 16), (0, 6)
RARITIES = ("normal", "magic", "rare")
# what else is written on a waystone: no piece that stands for a modifier may be in it
OTHER = ("Item Class: Waystones", "Rarity: Normal", "Rarity: Magic", "Rarity: Rare", "Waystone (Tier #)", "Waystone Tier: #", "Revives Available: #", "Item Level: #",
         "Corrupted", "Players in Area are #% Delirious", "Can be used in a Map Device to enter a Map", "Waystones can only be used once")


def data():
    with open(DATA, encoding="utf-8") as f:
        return json.load(f)


def pieces(known=None):
    """{id of a modifier: (the shortest piece of its lines that is in the line of no other, what follows its number and is behind the number
    of no other, or None)}"""
    known = known or data()
    shared = [line.lower() for line in known["yields"] + list(OTHER) + [name for _, name, _ in TOTALS]]
    shared += ["a %s b" % m["name"].lower() for m in known["mods"]]  # in the name of a magic one, with words around it
    made = {}
    for mod in known["mods"]:
        others = "\n".join(shared + [line.lower() for other in known["mods"] if other is not mod for line in other["lines"]])

        def shortest(lines, others=others):
            parts = [part for line in lines for part in re.split(r"[^a-z ,']+", line.lower())]  # numbers and signs differ or mean something else
            fits = (part[at:at + size] for size in range(SHORTEST, 60) for part in parts for at in range(len(part) - size + 1))
            return next((piece for piece in fits if piece == piece.strip() and piece not in others), None)

        def behind(line, others=others):
            piece = shortest([line.split("#", 1)[1]])
            if piece:
                return ".*" + piece
            after = line.lower().split("#%", 1)[1]  # no piece is its own, but what comes right behind the number is
            return "[^ ]*" + next(after[:size] for size in range(3, 60) if "#%" + after[:size] not in others)
        made[mod["id"]] = shortest(mod["lines"]), behind(mod["lines"][0]) if "#" in mod["lines"][0] else None
    return made


def at_least(number):
    """A regular expression for the whole numbers from this one up."""
    text, tail = str(number), ""
    while len(text) > 1 and text.endswith("0"):  # any last digit will do
        text, tail = text[:-1], tail + r"\d"
    found = []
    for at, digit in enumerate(text):
        low = int(digit) + (at < len(text) - 1)  # the last digit may be equal
        if low <= 9:
            found.append(text[:at] + ("9" if low == 9 else r"\d" if low == 0 else "[%d-9]" % low) + r"\d" * (len(text) - at - 1) + tail)
    found.append(r"\d" * (len(text) + 1) + tail)  # anything with more digits
    return "(%s)" % "|".join(found)


def among(numbers):
    """A regular expression for exactly these numbers, 0 to 99."""
    tens = {}
    for number in sorted(numbers):
        tens.setdefault(number // 10, []).append(number % 10)
    made = [("%d" % ten if ten else "") + ("%d" % ones[0] if len(ones) == 1 else "[%s]" % "".join(map(str, ones))) for ten, ones in tens.items()]
    return made[0] if len(made) == 1 else "(%s)" % "|".join(made)


def least(value, tens):
    """The number that is asked for; tens: rounded down to 10, 20, 30..., which takes fewer characters."""
    return int(value or 0) // (10 if tens else 1) * (10 if tens else 1)


def search(choice, short=None):
    """choice: {"tier": [from, to], "revives": [from, to], "rarity": [names], "corrupted": "yes" | "no" | "", "delirious": bool,
    a key of TOTALS: the least of it, "want" and "avoid": {id: least roll, or 0 for any}, "all": whether every wanted one is needed,
    "tens": round the numbers down to tens, "also": words of your own}. Everything may be left out."""
    short, tens = short or pieces(), choice.get("tens")
    terms = []

    def found(wish):
        for one, roll in (choice.get(wish) or {}).items():
            if one in short:
                alone, behind = short[one]
                roll = least(roll, tens)
                # the game also searches the range behind a roll, "17(15-19)%": the number has to be the roll itself
                yield "%s[(%%]%s" % (at_least(roll), behind) if roll and behind else alone
    rarity = [name[0] for name in RARITIES if name in choice.get("rarity", ())]
    if 0 < len(rarity) < len(RARITIES):
        terms.append('"y: %s"' % (rarity[0] if len(rarity) == 1 else "(%s)" % "|".join(rarity)))
    low, high = choice.get("tier") or TIERS
    if low <= high and (low, high) != TIERS:
        terms.append(r'"er %s\)"' % among(range(low, high + 1)))
    low, high = choice.get("revives") or REVIVES
    if low <= high and (low, high) != REVIVES:
        terms.append('"le: %s"' % among(range(low, high + 1)))
    for key, _, words in TOTALS:
        if least(choice.get(key), tens):
            terms.append('"%s.*%s%%"' % (words, at_least(least(choice[key], tens))))
    want, avoid = list(found("want")), list(found("avoid"))
    if want:
        terms += ['"%s"' % piece for piece in want] if choice.get("all") else ['"%s"' % "|".join(want)]
    if avoid:
        terms.append('"!%s"' % "|".join(avoid))
    terms += {"yes": ["corr"], "no": ["!corr"]}.get(choice.get("corrupted"), [])
    terms += ["delir"] if choice.get("delirious") else []
    also = str(choice.get("also") or "").strip()
    return " ".join(terms + ([also] if also else []))


def trade(choice, known=None):
    """(the same as a search of the trade site, [what it cannot search for])."""
    mods = {mod["id"]: mod for mod in (known or data())["mods"]}
    stats, missing = [], []

    def filters(wish):
        made = []
        for one, roll in (choice.get(wish) or {}).items():
            if one not in mods:
                continue
            if not mods[one].get("stat"):
                missing.append(mods[one]["lines"][0])
                continue
            down = mods[one]["lines"][0].startswith("-")  # -10% is more of it than -5%
            made.append({"id": mods[one]["stat"], "value": {} if not roll else {"max": -int(roll)} if down else {"min": int(roll)}})
        return made
    want, avoid = filters("want"), filters("avoid")
    if want:
        stats.append({"type": "and", "filters": want} if choice.get("all") else {"type": "count", "filters": want, "value": {"min": 1}})
    if avoid:
        stats.append({"type": "not", "filters": avoid})
    if choice.get("delirious"):
        stats.append({"type": "and", "filters": [{"id": DELIRIOUS, "value": {"min": 1}}]})
    totals = {}
    for key, full, name in (("tier", TIERS, "map_tier"), ("revives", REVIVES, "map_revives")):
        low, high = choice.get(key) or full
        if low <= high and (low, high) != full:
            totals[name] = {"min": low, "max": high}
    for key, name, _ in TOTALS:
        if choice.get(key) and key in ON_SITE:
            totals[ON_SITE[key]] = {"min": int(choice[key])}
        elif choice.get(key):
            missing.append(name)
    kind = {"category": {"option": "map.waystone"}}
    rarity = list(choice.get("rarity", ()))
    if len(rarity) == 1:
        kind["rarity"] = {"option": rarity[0]}
    elif len(rarity) == 2:
        missing.append("two rarities at once")
    if str(choice.get("also") or "").strip():
        missing.append("your own words")
    query = {"status": {"option": "securable"}, "stats": stats or [{"type": "and", "filters": []}], "filters": {"type_filters": {"filters": kind}}}
    if totals:
        query["filters"]["map_filters"] = {"filters": totals}
    if choice.get("corrupted"):
        query["filters"]["misc_filters"] = {"filters": {"corrupted": {"option": "true" if choice["corrupted"] == "yes" else "false"}}}
    return query, missing
