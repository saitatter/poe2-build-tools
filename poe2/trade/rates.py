"""What currency, other stackable things and uniques cost: poe.ninja, and the trade site's currency exchange.

poe.ninja's digest of the in-game Currency Exchange comes first: one download has every price. The exchange of the trade site is asked
only for what is missing there. It wants a login now (HTTP 401), and before that its listings were mostly junk: of 52 questions up to
2026-12-30 not one gave a usable price, and each took a request from the few that the site allows.
"""
import re, time, urllib.parse

from poe2.core import config, store
from poe2.trade import site
from poe2.trade.site import TRADE, MarketError, RateLimited, Site

NINJA = "https://poe.ninja/poe2/api/economy/exchange/current/overview"
NINJA_TYPES = ["Currency", "Fragments", "Runes", "Essences", "UncutGems", "Ritual", "Delirium", "Breach", "Abyss",
               "SoulCores", "Idols", "LineageSupportGems", "Expedition",
               "Verisium"]  # the alloys
NINJA_UNIQUES = "https://poe.ninja/poe2/api/economy/stash/current/item/overview"
UNIQUE_TYPES = ["UniqueWeapons", "UniqueArmours", "UniqueAccessories", "UniqueJewels", "UniqueFlasks", "UniqueCharms"]
REFUSED_HOURS, LOGIN_HOURS = 1, 24  # an exchange price that the site would not give, or only with a login, is not asked for again before this
LOGIN, CLOSED = re.compile("HTTP 40[13] "), "the exchange wants a login"
STALE_HOURS = 72  # rates this old still serve while poe.ninja does not answer


def _failed(answer):
    return isinstance(answer, dict) and "failed" in answer


def _again(answer):
    return LOGIN_HOURS if LOGIN.match(answer["failed"]) else REFUSED_HOURS


class Rates(Site):
    def __init__(self, league=config.LEAGUE):
        super().__init__()
        self.league = league
        self._uniques = self._ninja = self._ids = None
        self._official = {}

    def ninja(self):
        """name (lower) / id -> value in exalted orbs."""
        if self._ninja is None:
            self._ninja = self.cached("ninja " + self.league, 1, self._load_ninja, stale=STALE_HOURS)
        return self._ninja

    def kept(self):
        """(the prices of poe.ninja as they were last read, {} when never; whether ninja() answers from them without a download)"""
        found = store.entry(site.SITE, "ninja " + self.league)
        return (found["value"], time.time() - found["time"] < 3600) if found else ({}, False)

    def renew(self, hours=0.75):
        """Reads the prices of poe.ninja again before they are too old, so that no price check has to wait for that."""
        self.cached("ninja " + self.league, hours, self._load_ninja)
        self.cached("uniques " + self.league, 3 * hours, self._load_uniques)

    def _load_ninja(self):
        values, rates = {}, None
        for kind in NINJA_TYPES:
            data = self.get(NINJA + "?" + urllib.parse.urlencode({"league": self.league, "type": kind}))
            rate = data["core"]["rates"].get("exalted") or 1
            rates = rates or rate
            names = {i["id"]: i for i in data.get("items", [])}
            for line in data.get("lines", []):
                if line.get("primaryValue") is None:
                    continue
                info = names.get(line["id"], {})
                for key in (line["id"], info.get("name"), info.get("detailsId")):
                    if key:
                        values[key.lower()] = line["primaryValue"] * rate
        values["exalted"] = values["exalted orb"] = 1.0
        values["divine"] = values["divine orb"] = rates
        return values

    def uniques(self):
        """{"name|base", in small letters: [price of the cheapest variant, listings]} from poe.ninja."""
        if self._uniques is None:
            self._uniques = self.cached("uniques " + self.league, 3, self._load_uniques, stale=STALE_HOURS)
        return self._uniques

    def uniques_named(self, name):
        """[("name|base", price, listings)] of the uniques with this in their name, one called exactly so first."""
        rows = [(key, *found) for key, found in self.uniques().items() if name.lower() in key.split("|")[0]]
        return sorted(rows, key=lambda row: (row[0].split("|")[0] != name.lower(), row[0]))

    def unique(self, item):
        """Price of a unique from poe.ninja, or None."""
        found = self.uniques().get((item["name"] + "|" + item["base"]).lower())
        return found and {"matches": found[1], "how": "poe.ninja, any rolls", "low": found[0], "typical": found[0]}

    def _load_uniques(self):
        values = {}
        for kind in UNIQUE_TYPES:
            try:
                data = self.get(NINJA_UNIQUES + "?" + urllib.parse.urlencode({"league": self.league, "type": kind}))
            except MarketError:
                continue  # no such list in this league; the trade search still answers
            rate = data["core"]["rates"].get("exalted") or 1
            for line in data.get("lines", []):
                if line.get("primaryValue") is None:
                    continue
                key = (line["name"] + "|" + (line.get("baseType") or "")).lower()
                price = [line["primaryValue"] * rate, line.get("listingCount") or 0]
                values[key] = min(price, values.get(key, price))  # several variants: the cheapest
        return values

    def official(self, name):
        """Value in exalted from the trade site's currency exchange, or None if the listings are not usable."""
        key = name.lower()
        if key in self._official:
            return self._official[key]
        closed = store.entry(site.SITE, CLOSED)
        if closed and time.time() - closed["time"] < LOGIN_HOURS * 3600:
            raise MarketError(closed["value"])  # whatever is asked for
        if self._ids is None:
            self._ids = self.cached("currency ids", 168, lambda: {
                e["text"].lower(): e["id"] for g in self.get(TRADE + "/data/static", policy="data")["result"]
                for e in g["entries"] if e.get("text")})
        answer = self.cached("official %s %s" % (self.league, key), 3, lambda: self._ask_official(key), lambda a: _again(a) if _failed(a) else 3)
        if _failed(answer):
            raise MarketError(answer["failed"])
        self._official[key] = answer
        return answer

    def _ask_official(self, key):
        """An error is an answer too: without keeping it, every use of this price would send the request again."""
        try:
            return self._load_official(key)
        except RateLimited:
            raise  # says how long to wait, and nothing more is sent until then
        except MarketError as error:
            if LOGIN.match(str(error)):
                store.put(site.SITE, {CLOSED: {"time": time.time(), "value": str(error)}}, days=30)
            return {"failed": str(error)}

    def _load_official(self, key):
        value = None
        if key in self._ids:
            url = "%s/exchange/poe2/%s" % (TRADE, urllib.parse.quote(self.league))
            data = self.get(url, {"query": {"status": {"option": "online"}, "have": ["exalted"],
                                             "want": [self._ids[key]]}, "sort": {"have": "asc"}, "engine": "new"},
                             policy="exchange")
            offers = sorted(o["exchange"]["amount"] / o["item"]["amount"]
                            for r in (data.get("result") or {}).values() for o in r["listing"]["offers"])[:12]
            if len(offers) >= 5:
                middle = offers[len(offers) // 2]
                # usable only if the cheap end agrees with the middle and is not at the 1:1 floor
                if middle >= 8 and offers[2] >= middle / 2:
                    value = middle
        return value

    def value(self, name):
        """(value in exalted, source) of one stackable, or (None, None)."""
        digest = self.ninja().get(name.lower())
        if digest is not None:
            return digest, "poe.ninja"
        try:
            official = self.official(name)
        except MarketError as error:
            if not LOGIN.match(str(error)):
                raise
            official = None  # nobody without a login gets an answer: no price is known, which is no failure
        return (official, "trade site") if official else (None, None)

    def divine(self):
        """Exalted per Divine Orb."""
        return self.value("Divine Orb")[0]

    def stackable(self, item):
        name = item["base"]
        if name.startswith("Uncut") and item["level"]:
            name = "%s (Level %d)" % (name, item["level"])
        if name == "Exalted Orb":
            return {"each": 1.0, "total": float(item["stack"]), "source": "unit"}
        value, source = self.value(name)
        return None if value is None else {"each": value, "total": value * item["stack"], "source": source}

    def rate(self, currency):
        if currency == "exalted":
            return 1.0
        if currency == "divine":
            return self.divine()
        return self.ninja().get(currency.lower())  # listings in other currencies are rare
