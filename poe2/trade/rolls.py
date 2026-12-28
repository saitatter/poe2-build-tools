"""Which modifiers of an item make its price: how good each roll is, and what a similar item has to have.

The best roll of a modifier on a kind of item is read from Path of Building's data file, without starting its engine.
"""
import functools, os, re

from poe2.core.pob_engine import INSTALL

WEAK = 0.4  # a roll under this share of the best one adds next to nothing to the price
# buyers search for these first; an item without them is another item
KEY = re.compile(r"to level of all|movement speed|to spirit$|additional arrow", re.I)
WHOLE = re.compile(r"to level of all|additional arrow", re.I)  # one less is a different price
ONE_HAND, TWO_HANDS = {"one_hand_weapon", "weapon"}, {"two_hand_weapon", "weapon"}
TAGS = {
    "Gloves": {"gloves", "armour"}, "Boots": {"boots", "armour"}, "Helmets": {"helmet", "armour"}, "Body Armours": {"body_armour", "armour"},
    "Rings": {"ring"}, "Amulets": {"amulet"}, "Belts": {"belt"}, "Quivers": {"quiver"},
    "Bows": {"bow", "ranged"} | TWO_HANDS, "Crossbows": {"crossbow", "ranged"} | TWO_HANDS, "Quarterstaves": {"warstaff"} | TWO_HANDS,
    "Two Hand Maces": {"mace"} | TWO_HANDS, "Staves": {"staff"}, "Wands": {"wand"}, "Sceptres": {"sceptre"},
    "Spears": {"spear"} | ONE_HAND, "One Hand Maces": {"mace"} | ONE_HAND,
}
LINE = re.compile(r'type = "(?:Prefix|Suffix)", affix = "[^"]*", (.*?), statOrder = .*?weightKey = \{(.*?)\}, weightVal = \{(.*?)\}')


def template(text):
    text = re.sub(r"\(\d+(?:\.\d+)?-\d+(?:\.\d+)?\)|\d+(?:\.\d+)?", "#", text)
    return text.replace("+#", "#").strip().lower()


def highest(text):
    """The best roll of "Adds (5-8) to (10-15) ...", as one number like the trade site's."""
    found = [float(b or c) for b, c in re.findall(r"\(\d+(?:\.\d+)?-(\d+(?:\.\d+)?)\)|(\d+(?:\.\d+)?)", text)][:2]
    return sum(found) / len(found) if found else None


def rolls_on(tags, keys, weights):
    for key, weight in zip(keys, weights):
        if key in tags or key == "default":
            return weight > 0
        if weight > 0 and "armour" in tags and key.endswith("_armour") and key != "body_armour":
            return True  # which defence the base has is not known here
    return False


@functools.lru_cache(maxsize=None)
def best_rolls(kind, folder=INSTALL):
    """{modifier with # for numbers: best roll} on this class of item; {} without Path of Building or for an unknown class."""
    tags, best = TAGS.get(kind), {}
    try:
        with open(os.path.join(folder, "Data", "ModItem.lua"), encoding="utf-8") as f:
            text = f.read() if tags else ""
    except OSError:
        return {}
    for lines, keys, weights in LINE.findall(text):
        lines = re.findall(r'"([^"]*)"', lines)
        if len(lines) == 1 and rolls_on(tags, re.findall(r'"([^"]*)"', keys), [float(w) for w in re.findall(r"\d+", weights)]):
            value = highest(lines[0])
            if value:
                best[template(lines[0])] = max(value, best.get(template(lines[0]), 0))
    return best


def weak(item, best=None):
    """The modifiers of the item that rolled too low to matter. One that is not in the data counts as good."""
    best = best_rolls(item["class"]) if best is None else best
    return [mod for mod in item["mods"] if (highest(mod) or 0) < WEAK * best.get(template(mod), 0)]


def similar(market, item, share=0.8, best=None):
    """[(label, stat groups for the trade site)], closest first. Every step leaves out more of what matters less: first the weak
    rolls, then one good modifier, then two. The key modifiers are always asked for."""
    found, unknown = market.filters(item)
    low = weak(item, best)
    keys = [mod for mod in item["mods"] if KEY.search(mod) and mod not in low]
    ids = lambda some: {i for i, _ in market.filters(dict(item, mods=some))[0]} if some else set()
    key, whole, little = ids(keys), ids([mod for mod in keys if WHOLE.search(mod)]), ids(low)

    def least(stats, part):
        out = []
        for i, value in stats:
            at = value if value is None or i in whole else round(value * part, 2)
            out.append({"id": i, "value": {} if at is None else {"min": at} if at > 0 else {"max": at}})
        return out
    needed = [(i, v) for i, v in found if v is None or i in key]
    good = [(i, v) for i, v in found if (i, v) not in needed and i not in little]
    steps = [("all modifiers, rolls at 85% or more", [{"type": "and", "filters": least(found, 0.85)}])]
    if little and (good or needed):
        steps.append(("the %d modifiers that matter, rolls at %d%% or more" % (len(good) + len(needed), share * 100),
                      [{"type": "and", "filters": least(needed + good, share)}]))
    for missing in (1, 2):
        if len(good) - missing >= (1 if needed else 2):
            steps.append(("all but %s of the modifiers that matter%s, rolls at %d%% or more" % (
                "one" if missing == 1 else "two", " (always with: %s)" % "; ".join(keys) if keys else "", share * 100),
                [{"type": "and", "filters": least(needed, share)},
                 {"type": "count", "value": {"min": len(good) - missing}, "filters": least(good, share)}]))
    return steps, unknown
