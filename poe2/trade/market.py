"""Approximate PoE2 prices of gear from the official trade site, by searching for similar items.

Three layers, each usable without the ones after it: Site (site.py) sends requests within the limits, Rates (rates.py) knows what
currency and uniques cost, and Market searches for items. Searching never buys or messages anyone.
"""
import hashlib, os, re, time, urllib.parse

from poe2.core import config, store
from poe2.items.items import bare
from poe2.trade.rates import Rates
from poe2.trade.site import TRADE, MarketError, RateLimited  # noqa: F401  (the errors for those who use a Market)

ROOT = config.ROOT
CACHE = os.path.join(ROOT, "data", "price_cache")
CACHE_HOURS = 24  # the window says how old a price is, and Search asks again
NINJA_FLOOR = 10  # exalted; below this poe.ninja's price of a unique can be many times under what the site asks
CHEAP_HOURS = 168  # an item worth under 2 exalted rarely becomes worth selling

CATEGORIES = {
    "Bows": "weapon.bow", "Crossbows": "weapon.crossbow", "Quarterstaves": "weapon.warstaff",
    "Staves": "weapon.staff", "Wands": "weapon.wand", "Sceptres": "weapon.sceptre", "Spears": "weapon.spear",
    "One Hand Maces": "weapon.onemace", "Two Hand Maces": "weapon.twomace", "Talismans": "weapon.talisman",
    "Quivers": "armour.quiver", "Helmets": "armour.helmet", "Body Armours": "armour.chest",
    "Gloves": "armour.gloves", "Boots": "armour.boots", "Shields": "armour.shield", "Bucklers": "armour.buckler",
    "Foci": "armour.focus", "Rings": "accessory.ring", "Amulets": "accessory.amulet", "Belts": "accessory.belt",
    "Jewels": "jewel", "Daggers": "weapon.dagger", "Claws": "weapon.claw", "Flails": "weapon.flail",
    "One Hand Swords": "weapon.onesword", "Two Hand Swords": "weapon.twosword", "One Hand Axes": "weapon.oneaxe",
    "Two Hand Axes": "weapon.twoaxe", "Traps": "weapon.trap", "Tower Shields": "armour.towershield",
    "Crest Shields": "armour.crestshield", "Targes": "armour.targe",
}


def by_text(entries):
    """{modifier text: id}. The site has some texts twice, such as "# to Spirit": the first is the modifier that rolls on items (compared
    with the ids in Path of Building on 2026-12-28). Critical hit chance is the exception: the second one is that of the weapon itself."""
    stats = {}
    for entry in entries:
        stats.setdefault(entry["text"].lower(), entry["id"])
        if entry["id"] == "explicit.stat_2375316951":
            stats[entry["text"].lower() + " (local)"] = entry["id"]
    return stats


def asking(values, total):
    """The price to ask, from the cheapest listings (sorted) of "total" matches: the middle of those that were read, but never
    from above the cheapest quarter of all. With 12 matches the 10 that are read are nearly all of them, the dear ones too."""
    return values[min(len(values) // 2, max(1, total // 4), len(values) - 1)]


# priced by their base and modifiers like gear, but nothing to craft on or to wear a set of
MORE = {"Tablet": "map.tablet", "Tablets": "map.tablet", "Waystones": "map.waystone", "Charms": "flask.charm", "Life Flasks": "flask.life", "Mana Flasks": "flask.mana",
        "Relics": "sanctum.relic"}
SEARCHED = dict(CATEGORIES, **MORE)
BASE = re.compile(r"[\w']+ (?:Tablet|Charm|Life Flask|Mana Flask|Relic)\b|Waystone \(Tier \d+\)")  # in the name of a magic one

USES = re.compile(r"^(\d+) uses? remaining", re.M)
FULL = 10  # uses of a new tablet
MANY = 5000  # of 40 rare items with more matches than this, none was listed from more than 2 exalted


def uses_left(item):
    """The part of its uses that a tablet still has, 0 to 1, or None for what has none."""
    left = USES.search(item["text"]) if item["class"].startswith("Tablet") else None
    return min(1.0, int(left.group(1)) / FULL) if left else None


def unused(item):
    """Stat groups that ask for unused tablets. Of 97,000 listed ones 99.5% were unused: used ones have hardly anything to be compared
    with, so their price is the part of an unused one's that is left (see summed)."""
    return [] if uses_left(item) is None else [{"type": "and", "filters": [{"id": "pseudo.pseudo_number_of_uses_remaining", "value": {"min": FULL}}]}]


def base_query(item):
    """The search for items of this kind, without modifiers; None for what the trade site has no kind for."""
    query = {"status": {"option": "securable"}, "stats": [{"type": "and", "filters": []}]}
    if item["rarity"] == "Unique":
        return dict(query, name=item["name"], type=item["base"])
    if item["class"] not in SEARCHED:
        return None
    query["filters"] = {"type_filters": {"filters": {"category": {"option": SEARCHED[item["class"]]}, "rarity": {"option": "nonunique"}}}}
    if item["class"] in MORE:  # a Breach Tablet is not compared with an Abyss Tablet
        base = BASE.search(item["base"])
        query["type"] = base.group(0) if base else item["base"]
    return query


class Market(Rates):
    skim = False  # for whole tabs: the listings of what has MANY matches are not downloaded, which saves every tenth request

    def __init__(self, league=config.LEAGUE):
        super().__init__(league)
        self._stats = self._sources = None
        self.cache = store.entries(CACHE)

    def _stat_ids(self):
        if self._stats is None:
            self._stats = self.cached("stat ids, first of a name", 168, lambda: by_text(
                e for g in self.get(TRADE + "/data/stats", policy="data")["result"] if g["id"] == "explicit" for e in g["entries"]))
        return self._stats

    def has_stat(self, stat):
        """Whether the site has this modifier id; asking for an unknown one makes it refuse the search."""
        if self._sources is None:
            self._sources = set(self.cached("all stat ids", 168, lambda: [
                e["id"] for g in self.get(TRADE + "/data/stats", policy="data")["result"] for e in g["entries"]]))
        return stat in self._sources

    def filters(self, item):
        """(trade stat filters, mods that have no matching trade stat)."""
        stats, found, unknown = self._stat_ids(), [], []
        weapon = CATEGORIES.get(item["class"], "").startswith("weapon")
        for mod in item["mods"]:
            text, sign = mod, 1
            numbers = [float(n) for n in re.findall(r"\d+(?:\.\d+)?", mod)]
            forms = []
            for form in (text, text.replace("reduced", "increased")):
                template = re.sub(r"\d+(?:\.\d+)?", "#", form).lower()
                forms += [(template.replace("+#", "#"), form), (template, form)]
            for template, form in forms:
                local = weapon and re.search("damage|attack speed|critical|accuracy", template)
                local = local or (CATEGORIES.get(item["class"], "").startswith("armour") and re.search("evasion|armour|energy shield", template))
                key = template + " (local)" if local and template + " (local)" in stats else template
                if key in stats:
                    sign = -1 if form != mod else 1
                    value = sum(numbers[:2]) / len(numbers[:2]) * sign if numbers else None
                    found.append((stats[key], value))
                    break
            else:
                unknown.append(mod)
        return found, unknown

    def search(self, query):
        url = "%s/search/poe2/%s" % (TRADE, urllib.parse.quote(self.league))
        return self.get(url, {"query": query, "sort": {"price": "asc"}}, policy="search")

    def prices(self, result, offers=None, item=None, listings=None):
        """What the first listings ask, in exalted. offers: a list that gets one line about each of them, the cheapest first.
        item: what the search was for; the listings are then kept to learn what modifiers are worth.
        listings: a list that gets (entry, its value in exalted) of each."""
        ids = result["result"][:10]
        if not ids:
            return []
        data = self.get("%s/fetch/%s?query=%s" % (TRADE, ",".join(ids), result["id"]), policy="fetch")
        values = []
        for entry in data["result"]:
            price = (entry or {}).get("listing", {}).get("price")
            rate = price and self.rate(price.get("currency", ""))
            if rate:
                values.append(price["amount"] * rate)
                if listings is not None:
                    listings.append((entry, price["amount"] * rate))
                if offers is not None:
                    listing = entry["listing"]
                    offers.append({"worth": price["amount"] * rate, "amount": price["amount"], "currency": price["currency"], "ilvl": (entry.get("item") or {}).get("ilvl"),
                                   "seller": (listing.get("account") or {}).get("name", ""), "listed": listing.get("indexed", "")})
        if item and item["rarity"] != "Unique":
            from poe2.trade import sales, worth
            worth.note(self, item["class"], data["result"], sales.identity(item))
        return sorted(values)

    @staticmethod
    def _fresh(entry):
        typical = (entry["price"] or {}).get("typical")
        hours = CHEAP_HOURS if typical is not None and typical < 2 else CACHE_HOURS
        return time.time() - entry["time"] < hours * 3600

    @staticmethod
    def gear_key(item):
        # change it with the way of searching, or old prices stay for days
        return ("by key modifiers, from the cheap quarter, cheap uniques on the site " if item["rarity"] == "Unique" else "by key modifiers, from the cheap quarter ") + bare(item["text"])

    def gear(self, item):
        """Estimate from the cheapest instant-buyout listings with similar modifiers; a unique from poe.ninja unless it is cheap there."""
        return self.remember(self.gear_key(item), lambda: self._unique_price(item) if item["rarity"] == "Unique" else self._estimate(item))

    def _unique_price(self, item):
        known = self.unique(item)
        if known and known["typical"] >= NINJA_FLOOR:
            return known
        asked = self._estimate(item)
        return asked if asked and asked.get("typical") is not None else known or asked

    def _key(self, name):
        return hashlib.sha1((self.league + name).encode("utf-8")).hexdigest()

    def remembers(self, name):
        cached = self.cache.get(self._key(name))
        return bool(cached and self._fresh(cached))

    def forget(self, name):
        """The next remember() of this name asks again."""
        self.cache.pop(self._key(name), None)

    def remember(self, name, load):
        """The price kept under this name, or the one load() finds, which is kept for some hours."""
        key = self._key(name)
        if self.remembers(name) and (self.skim or not (self.cache[key]["price"] or {}).get("skimmed")):
            return self.cache[key]["price"]
        price = load()
        if price:
            price = dict(price, at=time.time())  # when it was asked: the app says how old a price is
        store.put(CACHE, {key: {"time": time.time(), "price": price}}, days=CHEAP_HOURS / 24)
        self.cache = store.entries(CACHE)  # with what other programs have found since
        return price

    def _estimate(self, item):
        query = base_query(item)
        if query is None:
            return None
        if item["rarity"] == "Unique":
            attempts = [(query, "same unique, any rolls")]
        else:
            from poe2.trade import rolls
            steps, unknown = rolls.similar(self, item)
            if not steps[0][1][0]["filters"]:
                if item["class"] not in MORE:
                    return None
                steps = [("the same base, any modifiers", steps[0][1])]
            # with many mods an exact match is rare, so start with the next step: fewer searches against the limit
            if len(steps[0][1][0]["filters"]) >= 5 and len(steps) > 1:
                steps = steps[1:]
            attempts = [(dict(query, stats=stats + unused(item)), how) for how, stats in steps]
            if unknown:
                attempts = [(q, "%s; %d not searchable" % (how, len(unknown))) for q, how in attempts]
        for query, how in attempts:
            result = self.search(query)
            if result.get("total", 0) >= 4 or (query, how) == attempts[-1]:
                break
        if self.skim and item["rarity"] != "Unique" and result.get("total", 0) > MANY:
            return {"matches": result["total"], "how": how + "; so many that they were not read", "low": 1.0, "typical": 1.0, "skimmed": True}
        return self.summed(result, how, item)

    def summed(self, result, how, item):
        """What the cheapest listings of a search ask: {"matches", "how"} and, if there are any, "offers", "low", "typical", "high"."""
        offers, listings = [], []
        values = self.prices(result, offers, item, listings)
        if not values:
            return {"matches": 0, "how": how}
        total, part = result.get("total", len(values)), uses_left(item)
        if part is not None and part < 1:
            values, how = [value * part for value in values], "%s; unused ones, of which it has %.0f%% of the uses left" % (how, part * 100)
        typical = asking(values, total)
        if item and item["rarity"] != "Unique":
            from poe2.trade import worth
            worth.keep_whole(self, item["class"], listings, typical)
        return {"matches": total, "how": how, "offers": offers, "low": values[min(1, len(values) - 1)], "typical": typical, "high": values[-1]}
