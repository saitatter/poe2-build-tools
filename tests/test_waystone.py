"""The words for the stash search: each piece finds its own modifier only, and the numbers exactly those asked for.

Usage: python tests/test_waystone.py
"""
import os, re, sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from poe2.items import waystone  # noqa: E402

failures = []


def check(name, ok):
    print(("PASS " if ok else "FAIL ") + name)
    if not ok:
        failures.append(name)


known = waystone.data()
short = waystone.pieces(known)
alone = {one: piece for one, (piece, _) in short.items()}
found = {mod["id"]: [other["id"] for other in known["mods"] if any(alone[mod["id"]] in line.lower() for line in other["lines"])] for mod in known["mods"]}
check("each piece finds its own modifier and no other", all(ids == [own] for own, ids in found.items()))
check("and no line that waystones have besides", not [p for p in alone.values() for line in known["yields"] + list(waystone.OTHER) if p in line.lower()])


def lit(words, *lines):
    """Whether the game would light up an item with these lines: every term is found, or not found after a !."""
    text = "\n".join(lines)
    terms = [quoted or bare for quoted, bare in re.findall(r'"([^"]*)"|(\S+)', words)]
    return all(bool(re.search(term.lstrip("!"), text, re.I)) != term.startswith("!") for term in terms)


wrong = []
for mod in known["mods"]:
    if not short[mod["id"]][1]:
        continue
    for other in known["mods"]:
        for form in ("%d%%", "%d(1-99)%%"):  # as the game writes a roll, and with its range
            for roll in (9, 14, 15, 16, 40, 100):
                line = other["lines"][0].replace("#%", form % roll, 1)
                if lit(waystone.search({"want": {mod["id"]: 15}}, short), line) != (other is mod and roll >= 15):
                    wrong.append((mod["id"], line))
check("a least roll finds only that modifier from that roll up" + str(wrong[:2] or ""), not wrong)
check("least numbers are exact, as they are searched", all(bool(re.search("size.*%s%%" % waystone.at_least(least), "Pack Size: +%d%%" % value, re.I)) == (value >= least)
                                                        for least in range(1, 1000) for value in (least - 1, least, least + 1, least + 9, least + 100, 9999, 9, 0)))
check("so are ranges", all([v for v in range(100) if re.fullmatch(waystone.among(range(low, high + 1)), str(v))] == list(range(low, high + 1))
                           for low in range(17) for high in range(low, 17)))
ids = [known["mods"][0]["id"], known["mods"][1]["id"]]
check("nothing chosen gives no words", waystone.search({}, short) == "" == waystone.search({"rarity": list(waystone.RARITIES), "tier": (1, 16)}, short))
one, two = (alone[i] for i in ids)
both = dict.fromkeys(ids, 0)
check("any of the wanted ones is one term, all of them are one each", waystone.search({"want": both}, short) == '"%s|%s"' % (one, two)
      and waystone.search({"want": both, "all": True}, short) == '"%s" "%s"' % (one, two) and waystone.search({"avoid": both}, short) == '"!%s|%s"' % (one, two))
check("the rest is said as the search takes it", waystone.search({"rarity": ["magic", "rare"], "revives": (2, 6), "delirious": True, "corrupted": "yes", "also": " x "}, short)
      == '"y: (m|r)" "le: [23456]" corr delir x')
check("round numbers are shorter", waystone.search({"pack_size": 27, "tens": True}, short) == r'"ck size.*([2-9]\d|\d\d\d)%"' and waystone.search({"pack_size": 7, "tens": True}, short) == "")
stone = ["Item Class: Waystones", "Rarity: Rare", "Horror Road", "Waystone (Tier 15)", "Revives Available: 2", "Pack Size: +28%", "Monsters deal 17(15-19)% of Damage as Extra Fire", "Corrupted"]
good = {"tier": (14, 16), "revives": (0, 2), "rarity": ["rare"], "corrupted": "yes", "pack_size": 25, "want": {"MapMonsterDamageAsFire": 16}, "avoid": {"MapPlayerEnfeeble": 0}}
check("a whole waystone is found", lit(waystone.search(good, short), *stone))
check("and not one that misses any of it", not any(lit(waystone.search(dict(good, **{key: value}), short), *stone) for key, value in
      (("tier", (1, 14)), ("revives", (3, 6)), ("rarity", ["normal", "magic"]), ("corrupted", "no"), ("pack_size", 29), ("want", {"MapMonsterDamageAsFire": 18}), ("avoid", {"MapMonsterDamageAsFire": 0}))))
query, missing = waystone.trade(dict(good, delirious=True, item_quantity=5, want={"MapPlayerMaximumResists": 8, "MapPlayerCooldownRecovery": 0}), known)
check("the trade site is asked the same", query["filters"]["map_filters"]["filters"] == {"map_tier": {"min": 14, "max": 16}, "map_revives": {"min": 0, "max": 2}, "map_packsize": {"min": 25}}
      and [group["type"] for group in query["stats"]] == ["count", "not", "and"] and query["stats"][0]["filters"][0]["value"] == {"max": -8}
      and query["filters"]["misc_filters"]["filters"]["corrupted"]["option"] == "true")
check("what it cannot search for is said", len(missing) == 2 and "Item Quantity" in missing)

print("%d failure(s)" % len(failures))
sys.exit(1 if failures else 0)
