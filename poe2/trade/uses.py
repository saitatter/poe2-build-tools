"""What a unique is good for besides being sold as it is, so that a cheap one is not thrown away.

- Loreweave: a recipe takes 60 unique rings (NeverSink's filter shows every unique ring for it; guides, 2026-12-29).
- Verisium Anvil: PoB's data says which bases can be runeforged or runemastered; poe.ninja lists what the result sells for.
- Twice corrupted, over 20% quality or with more sockets than usual: the cheapest price of the name says too little.
- Unidentified: the tier that the NeverSink filter installed in the game gives its base.
Not covered: Vaal Cultivation Orbs, and recipes that none of these sources has.
"""
import glob, os, re

from poe2.core.pob_engine import INSTALL
from poe2.trade.market import MarketError

RECIPES = os.path.join(INSTALL, "Data", "VerisiumCrafts.lua")
FILTERS = os.path.join(os.path.expanduser("~"), "Documents", "My Games", "Path of Exile 2")
RINGS = 60  # unique rings in one Loreweave
WIDE = {"Body Armours", "Bows", "Crossbows", "Quarterstaves", "Staves", "Talismans", "Traps", "Two Hand Maces", "Two Hand Swords"}
NARROW = {"Boots", "Bucklers", "Crest Shields", "Daggers", "Foci", "Gloves", "Helmets", "One Hand Maces", "One Hand Swords", "Sceptres",
          "Spears", "Targes", "Tower Shields", "Wands"}
TIERS = {"t1": "tier 1, the best paid", "t2": "tier 2", "multispecialhigh": "a base with a very expensive unique", "multispecial": "a base with several uniques, one of them good",
         "t3boss": "tier 3, a boss drop"}


def read_recipes(text):
    """{base: [the bases the anvil can make of it]} from PoB's VerisiumCrafts.lua."""
    found = {}
    for base, block in re.findall(r'^\t\["(.+?)"\] = \{(.*?)^\t\},', text, re.M | re.S):
        found[base] = sorted(set(re.findall(r'\["name"\] = "(Rune[^"]+)"', block)))
    return found


def read_tiers(text):
    """{base: tier} of the unique sections of a NeverSink filter; only the tiers worth a word."""
    found = {}
    for block in re.split(r"^(?=Show|Hide|#Show)", text, flags=re.M):
        tier = re.match(r"Show[^\n]*\$type->uniques \$tier->(\w+)", block)
        if tier and tier.group(1) in TIERS:
            for line in re.findall(r"^\s*BaseType == (.+)$", block, re.M):
                for base in re.findall(r'"([^"]+)"', line):
                    found.setdefault(base, tier.group(1))
    return found


def _read(path):
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            return f.read()
    except OSError:
        return ""


class Uses:
    def __init__(self, market, recipes=None, tiers=None, costs=None):
        self.market, self._recipes, self._tiers, self._costs = market, recipes, tiers, costs

    def recipes(self):
        if self._recipes is None:
            self._recipes = read_recipes(_read(RECIPES))
        return self._recipes

    def tiers(self):
        """From the newest NeverSink filter the game has; {} when there is none."""
        if self._tiers is None:
            self._tiers = {}
            files = glob.glob(os.path.join(FILTERS, "*.filter")) + glob.glob(os.path.join(FILTERS, "OnlineFilters", "*"))
            for path in sorted(filter(os.path.isfile, files), key=os.path.getmtime, reverse=True):
                self._tiers = read_tiers(_read(path))
                if self._tiers:
                    break
        return self._tiers

    def cost(self, base):
        if self._costs is None:
            from poe2.character import polish
            self._costs = polish.verisium(self.market)
        return self._costs.get(base)

    def of(self, item, worth=None, search=True):
        """[{"tag": the words on the picture, "says", "value": exalted or None, "warning": the shown price is too low}]
        item: from items.parse; worth: what it sells for as it is; search: the trade site may be asked."""
        if item["rarity"] != "Unique":
            return []
        if item["unidentified"]:
            tier = self.tiers().get(item["base"])
            return [{"tag": "good base", "says": "Unidentified on a base the NeverSink filter ranks as %s: identify it before judging." % TIERS[tier],
                     "value": None, "warning": True}] if tier else []
        found = []
        if item["class"] == "Rings":
            found.append(self._loreweave(item))
        found += self._forged(item, worth, search)
        special = []
        if item.get("twice"):
            special.append("twice corrupted")
        if item["quality"] > 20:
            special.append("%d%% quality" % item["quality"])
        if item["sockets"] >= (3 if item["class"] in WIDE else 2 if item["class"] in NARROW else 99):
            special.append("%d sockets" % item["sockets"])
        if special:
            found.append({"tag": "check price", "says": "It has %s: the price shown is for ordinary copies and is probably far too low. Price it by hand."
                          % " and ".join(special), "value": None, "warning": True})
        return found

    def _loreweave(self, item):
        try:
            price = self.market.unique({"name": "Loreweave", "base": "Ornate Ringmail"})
        except MarketError:
            price = None
        each = price["typical"] / RINGS if price else None
        says = "A Loreweave takes %d unique rings (a quest of the Expedition opens the recipe)" % RINGS
        if each:
            says += ": as one of them it is worth at most ~%.1f ex" % each
        if item["corrupted"]:
            says += ". Whether it takes a corrupted ring is not known"
        return {"tag": "Loreweave", "says": says + ".", "value": each, "warning": False}

    def _forged(self, item, worth, search):
        found = []
        for base in self.recipes().get(item["base"], ()):
            variant = dict(item, base=base, text="%s %s" % (item["name"], base))
            try:
                price = self.market.unique(variant) or (self.market.gear(variant) if search else None)
            except MarketError:
                price = None
            value = (price or {}).get("typical")
            cost = self.cost(base)
            says = "Verisium Anvil: it can become %s (%s)" % (base, "%d Verisium" % cost if cost else "costs Verisium, see the anvil")
            if value is not None:
                says += ", listed for ~%.0f ex (%s listings)" % (value, price["matches"])
            elif not price:
                says += ", its price was not checked"
            better = value is not None and value >= 2 * (worth or 0) + 2
            found.append({"tag": "forge %.0f" % value if better else "can forge", "says": says + ".", "value": value if better else None, "warning": False})
        return found
