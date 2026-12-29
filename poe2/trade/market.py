"""Approximate PoE2 prices from the official trade site: item search for gear, currency exchange for stackables.

Cheap currency is the exception: the site's exchange listings cannot express fractions well and are full of junk
offers (a Regal Orb shows ~10 exalted instead of ~1), because that trading happens in the in-game Currency
Exchange. For those, poe.ninja's digest of the in-game exchange is used, and the price says which source it is.

Anonymous requests, unless "login" is set (see trade_login.py): then PoB's own code sends searches with its login. Searching never buys or messages anyone.
The trade site limits requests per IP (shared with your browser), so requests are paced at half of the limits
it announces (remembered between runs in data/rate_state.json), and after a refusal nothing is sent until the
wait it asked for is over. On top of that all kinds of requests together are kept to 15 in 5 minutes: on
2026-12-26 the site refused us nine times for 10 minutes, well inside the limits it announces, seven of them at
24-34 requests of all kinds in 5 minutes and two at 12, soon after an earlier refusal. This is a guess from those
times, not a published rule.
Refusals are written to data/rate_log.jsonl. What changes slowly is kept in data/site_cache.json, and uniques are
priced from poe.ninja, so that fewer requests are needed.
"""
import contextlib, hashlib, json, os, re, time, urllib.error, urllib.parse, urllib.request

from poe2.core import config
from poe2.items.items import bare

ROOT = config.ROOT
CACHE = os.path.join(ROOT, "data", "price_cache.json")
TRADE = "https://www.pathofexile.com/api/trade2"
NINJA = "https://poe.ninja/poe2/api/economy/exchange/current/overview"
NINJA_TYPES = ["Currency", "Fragments", "Runes", "Essences", "UncutGems", "Ritual", "Delirium", "Breach", "Abyss",
               "SoulCores", "Idols", "LineageSupportGems", "Expedition"]
RATE = os.path.join(ROOT, "data", "rate_state.json")
LOG = os.path.join(ROOT, "data", "rate_log.jsonl")
SITE = os.path.join(ROOT, "data", "site_cache.json")
GAP = {"search": 12, "exchange": 12, "fetch": 2.5}  # least seconds between two requests of a kind
NINJA_UNIQUES = "https://poe.ninja/poe2/api/economy/stash/current/item/overview"
UNIQUE_TYPES = ["UniqueWeapons", "UniqueArmours", "UniqueAccessories", "UniqueJewels", "UniqueFlasks", "UniqueCharms"]
TOTAL, TOTAL_WINDOW = 15, 300   # requests of all kinds together
CAREFUL, CAREFUL_FOR = 8, 1800  # the same, for this many seconds after a refusal has ended
CACHE_HOURS = 6
REFUSED_HOURS, LOGIN_HOURS = 1, 24  # an exchange price that the site would not give, or only with a login, is not asked for again before this
NINJA_FLOOR = 10  # exalted; below this poe.ninja's price of a unique can be many times under what the site asks
CHEAP_HOURS = 48  # an item worth under 2 exalted rarely becomes worth selling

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


class MarketError(Exception):
    pass


def _failed(answer):
    return isinstance(answer, dict) and "failed" in answer


def _again(answer):
    return LOGIN_HOURS if re.match("HTTP 40[13] ", answer["failed"]) else REFUSED_HOURS


class RateLimited(MarketError):
    """Nothing may be sent for "wait" more seconds."""
    def __init__(self, text, wait):
        super().__init__(text)
        self.wait = float(wait)


class Market:
    def __init__(self, league=config.LEAGUE):
        self.league = league
        state = self._load(RATE)
        self.history = state.get("history", {})  # policy -> request times
        self.rules = state.get("rules", {})      # policy -> [(max hits, seconds)]
        self.blocked = state.get("blocked", 0)   # no trade requests before this time
        self.others = state.get("others", {})    # policy -> {window: [time, hits that were not ours]}
        self.patience = 0   # seconds listings.search may spend waiting for a rate limit to end
        self.login = None   # trade_login.Login: sends searches and downloads with the PoB login
        self.on_wait = None  # called with the seconds before a request waits for its turn
        self._locks = 0
        self._uniques = None
        self._ninja = self._stats = self._ids = self._sources = None
        self._official = {}
        self.cache = self._load(CACHE)

    @staticmethod
    def _load(path):
        for _ in range(40):
            try:
                with open(path, encoding="utf-8") as f:
                    return json.load(f)
            except PermissionError:  # another process is replacing it right now
                time.sleep(0.05)
            except (OSError, ValueError):
                break
        return {}

    @staticmethod
    def _save(path, data):
        os.makedirs(os.path.dirname(path), exist_ok=True)
        temp = "%s.%d.tmp" % (path, os.getpid())  # a half-written file would lose a rate limit refusal
        with open(temp, "w", encoding="utf-8") as f:
            json.dump(data, f)
        for attempt in range(40):
            try:
                return os.replace(temp, path)
            except PermissionError:  # Windows refuses while another process reads the file
                if attempt == 39:
                    os.remove(temp)
                    raise MarketError("cannot save %s: another program keeps it open" % path)
                time.sleep(0.05)

    @contextlib.contextmanager
    def _lock(self):
        """Only one program at a time may read, decide and write the rate state."""
        path = RATE + ".lock"
        while not self._locks:
            try:
                os.close(os.open(path, os.O_CREAT | os.O_EXCL))
                break
            except (FileExistsError, PermissionError):
                try:
                    if time.time() - os.path.getmtime(path) > 30:  # left behind by a program that was stopped
                        os.remove(path)
                        continue
                except OSError:
                    pass
                time.sleep(0.05)
        self._locks += 1
        try:
            yield
        finally:
            self._locks -= 1
            if not self._locks:
                for _ in range(40):
                    try:
                        os.remove(path)
                        break
                    except FileNotFoundError:
                        break
                    except PermissionError:
                        time.sleep(0.05)

    def _cached(self, key, hours, load, hours_of=None):
        """A value kept on disk between runs; load() is called when it is missing or too old. hours_of(value): hours for this value."""
        kept = self._load(SITE).get(key)
        if kept and time.time() - kept["time"] < (hours_of(kept["value"]) if hours_of else hours) * 3600:
            return kept["value"]
        value = load()
        with self._lock():
            everything = self._load(SITE)
            everything[key] = {"time": time.time(), "value": value}
            self._save(SITE, everything)
        return value

    def _save_rate(self):
        self._save(RATE, {"history": self.history, "rules": self.rules, "blocked": self.blocked, "others": self.others})

    def _note(self, headers, policy):
        """Learn the limits and how much of them the browser or other programs on this IP have used."""
        # with a login the account has limits of its own next to those of the IP; all of them count
        kinds = [k.strip() for k in (headers.get("X-Rate-Limit-Rules") or "Ip").split(",")]
        kinds = [k for k in kinds if headers.get("X-Rate-Limit-" + k)]
        if not policy or not kinds:
            return
        self.rules[policy] = [tuple(map(int, r.split(":")[:2])) for k in kinds
                              for r in headers.get("X-Rate-Limit-" + k).split(",")]
        now, active, seen = time.time(), 0, {}
        for state in ",".join(headers.get("X-Rate-Limit-%s-State" % k) or "" for k in kinds).split(","):
            parts = state.split(":")
            if len(parts) == 3 and all(p.isdigit() for p in parts):
                hits, window, penalty = map(int, parts)
                ours = sum(1 for t in self.history.get(policy, []) if t > now - window)
                seen[str(window)] = [now, max(0, hits - ours, seen.get(str(window), [0, 0])[1])]
                active = max(active, penalty)
        self.others.setdefault(policy, {}).update(seen)
        if active:
            self._block(active, policy)
        with self._lock():
            self._reload_rate()
            self._save_rate()

    def _reload_rate(self):
        """Take over what another process (MCP server, a script) sent or was refused since we started."""
        state = self._load(RATE)
        self.blocked = max(self.blocked, state.get("blocked", 0))
        for policy, times in state.get("history", {}).items():
            self.history[policy] = sorted(set(times) | set(self.history.get(policy, [])))
        for policy, windows in state.get("others", {}).items():
            known = self.others.setdefault(policy, {})
            for window, seen in windows.items():
                known[window] = max(seen, known.get(window, [0, 0]))
        for policy, rules in state.get("rules", {}).items():
            self.rules.setdefault(policy, rules)

    # -- http
    def _block(self, seconds, policy):
        with self._lock():
            self._reload_rate()
            now = time.time()
            self.blocked = max(self.blocked, now + float(seconds))
            self._save_rate()
            with open(LOG, "a", encoding="utf-8") as f:
                f.write(json.dumps({"time": time.strftime("%Y-%m-%d %H:%M:%S"), "policy": policy, "wait": float(seconds),
                                    "ours": {p: {w: sum(1 for t in times if t > now - w) for w in (10, 60, 300)}
                                             for p, times in self.history.items()},
                                    "others": self.others.get(policy)}) + "\n")
        raise RateLimited("trade site rate limit (%s): wait %d min" % (policy, float(seconds) / 60 + 1), seconds)

    def _get(self, url, body=None, policy=None):
        if policy:
            self._pace(policy)
        if self.login and policy in ("search", "fetch"):
            status, headers, data = self.login.send(url, json.dumps(body) if body else None)
            if status == 429:
                self._block(headers.get("Retry-After") or 60, policy)
            self._note(headers, policy)
            if status != 200:
                raise MarketError("HTTP %d from %s: %s" % (status, url.split("?")[0], data[:200]))
            return json.loads(data)
        request = urllib.request.Request(url, data=json.dumps(body).encode() if body else None, headers={
            "User-Agent": "poe2-price-helper", "Accept": "application/json", "Content-Type": "application/json"})
        try:
            with urllib.request.urlopen(request, timeout=30) as response:
                headers, data = response.headers, response.read()
        except urllib.error.HTTPError as error:
            if error.code == 429:
                self._block(error.headers.get("Retry-After", 60), policy)
            self._note(error.headers, policy)  # refused queries count too
            raise MarketError("HTTP %d from %s: %s" % (error.code, url.split("?")[0], error.read()[:200]))
        except OSError as error:
            raise MarketError("cannot reach %s: %s" % (url.split("/")[2], error))
        self._note(headers, policy)
        return json.loads(data)

    def _pace(self, policy):
        """Wait until a request of this kind is safe, then book it."""
        while True:
            with self._lock():
                self._reload_rate()
                if time.time() < self.blocked:
                    left = self.blocked - time.time()
                    raise RateLimited("trade site rate limit still active: wait %d min" % (left / 60 + 1), left)
                wait = self._wait(policy)
                if wait < 0.001:
                    # two requests in one clock tick would merge into one in _reload_rate
                    last = max(self.history[policy], default=0)
                    self.history[policy].append(max(time.time(), last + 1e-6))
                    self._save_rate()
                    return
            if wait > 330:
                raise RateLimited("too many trade searches lately; try again in %d min" % (wait / 60 + 1), wait)
            if self.on_wait:
                self.on_wait(wait)
            time.sleep(min(wait, 15) + 0.1)

    def _wait(self, policy):
        times = self.history.setdefault(policy, [])
        times[:] = [t for t in times if t > time.time() - 21600]
        now, wait = time.time(), 0
        if times:
            wait = max(0, times[-1] + GAP.get(policy, 0) - now)
        total = CAREFUL if now - self.blocked < CAREFUL_FOR else TOTAL
        everything = sorted(t for kind in self.history.values() for t in kind if t > now - TOTAL_WINDOW)
        if len(everything) >= total:
            wait = max(wait, everything[-total] + TOTAL_WINDOW - now)
        for hits, window in self.rules.get(policy, [(3, 10)]):
            recent = [t for t in times if t > now - window]
            allowed = max(1, hits // 2)
            if len(recent) >= allowed:
                wait = max(wait, recent[-allowed] + window - now)
            seen, others = self.others.get(policy, {}).get(str(window), [0, 0])
            if others and seen > now - window and len(recent) + others >= max(1, hits - 2):
                wait = max(wait, seen + window - now)  # by then what the others sent has expired
        return wait

    # -- currency
    def ninja(self):
        """name (lower) / id -> value in exalted orbs."""
        if self._ninja is None:
            self._ninja = self._cached("ninja " + self.league, 1, self._load_ninja)
        return self._ninja

    def _load_ninja(self):
        values, rates = {}, None
        for kind in NINJA_TYPES:
            data = self._get(NINJA + "?" + urllib.parse.urlencode({"league": self.league, "type": kind}))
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

    def unique(self, item):
        """Price of a unique from poe.ninja, or None."""
        if self._uniques is None:
            self._uniques = self._cached("uniques " + self.league, 3, self._load_uniques)
        found = self._uniques.get((item["name"] + "|" + item["base"]).lower())
        return found and {"matches": found[1], "how": "poe.ninja, any rolls", "low": found[0], "typical": found[0]}

    def _load_uniques(self):
        values = {}
        for kind in UNIQUE_TYPES:
            try:
                data = self._get(NINJA_UNIQUES + "?" + urllib.parse.urlencode({"league": self.league, "type": kind}))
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
        if self._ids is None:
            self._ids = self._cached("currency ids", 168, lambda: {
                e["text"].lower(): e["id"] for g in self._get(TRADE + "/data/static", policy="data")["result"]
                for e in g["entries"] if e.get("text")})
        answer = self._cached("official %s %s" % (self.league, key), 3, lambda: self._ask_official(key), lambda a: _again(a) if _failed(a) else 3)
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
            return {"failed": str(error)}

    def _load_official(self, key):
        value = None
        if key in self._ids:
            url = "%s/exchange/poe2/%s" % (TRADE, urllib.parse.quote(self.league))
            data = self._get(url, {"query": {"status": {"option": "online"}, "have": ["exalted"],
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
        if digest is None or digest >= 5:
            try:
                official = self.official(name)
            except MarketError:
                if digest is None:
                    raise
                official = None  # the trade site is refusing requests; the digest still answers
            if official:
                return official, "trade site"
        return (digest, "poe.ninja") if digest is not None else (None, None)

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

    # -- gear
    def _stat_ids(self):
        if self._stats is None:
            self._stats = self._cached("stat ids, first of a name", 168, lambda: by_text(
                e for g in self._get(TRADE + "/data/stats", policy="data")["result"] if g["id"] == "explicit" for e in g["entries"]))
        return self._stats

    def has_stat(self, stat):
        """Whether the site has this modifier id; asking for an unknown one makes it refuse the search."""
        if self._sources is None:
            self._sources = set(self._cached("all stat ids", 168, lambda: [
                e["id"] for g in self._get(TRADE + "/data/stats", policy="data")["result"] for e in g["entries"]]))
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

    def _search(self, query):
        url = "%s/search/poe2/%s" % (TRADE, urllib.parse.quote(self.league))
        return self._get(url, {"query": query, "sort": {"price": "asc"}}, policy="search")

    def _prices(self, result):
        ids = result["result"][:10]
        if not ids:
            return []
        data = self._get("%s/fetch/%s?query=%s" % (TRADE, ",".join(ids), result["id"]), policy="fetch")
        values = []
        for entry in data["result"]:
            price = (entry or {}).get("listing", {}).get("price")
            rate = price and self._rate(price.get("currency", ""))
            if rate:
                values.append(price["amount"] * rate)
        return sorted(values)

    def _rate(self, currency):
        if currency == "exalted":
            return 1.0
        if currency == "divine":
            return self.divine()
        return self.ninja().get(currency.lower())  # listings in other currencies are rare

    @staticmethod
    def _fresh(entry):
        typical = (entry["price"] or {}).get("typical")
        hours = CHEAP_HOURS if typical is not None and typical < 2 else CACHE_HOURS
        return time.time() - entry["time"] < hours * 3600

    @staticmethod
    def gear_key(item):
        # change it with the way of searching, or old prices stay for days
        return ("by key modifiers, cheap uniques on the site " if item["rarity"] == "Unique" else "by key modifiers ") + bare(item["text"])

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
        if self.remembers(name):
            return self.cache[key]["price"]
        price = load()
        if price:
            price = dict(price, at=time.time())  # when it was asked: the app says how old a price is
        self.cache = {k: v for k, v in self._load(CACHE).items() if self._fresh(v)}
        self.cache[key] = {"time": time.time(), "price": price}
        self._save(CACHE, self.cache)
        return price

    def _estimate(self, item):
        query = {"status": {"option": "securable"}, "stats": [{"type": "and", "filters": []}]}
        if item["rarity"] == "Unique":
            query.update(name=item["name"], type=item["base"])
            attempts = [(query, "same unique, any rolls")]
        else:
            if item["class"] not in CATEGORIES:
                return None
            query["filters"] = {"type_filters": {"filters": {
                "category": {"option": CATEGORIES[item["class"]]}, "rarity": {"option": "nonunique"}}}}
            from poe2.trade import rolls
            steps, unknown = rolls.similar(self, item)
            if not steps[0][1][0]["filters"]:
                return None
            # with many mods an exact match is rare, so start with the next step: fewer searches against the limit
            if len(steps[0][1][0]["filters"]) >= 5 and len(steps) > 1:
                steps = steps[1:]
            attempts = [(dict(query, stats=stats), how) for how, stats in steps]
            if unknown:
                attempts = [(q, "%s; %d not searchable" % (how, len(unknown))) for q, how in attempts]
        for query, how in attempts:
            result = self._search(query)
            if result.get("total", 0) >= 4 or (query, how) == attempts[-1]:
                break
        values = self._prices(result)
        if not values:
            return {"matches": 0, "how": how}
        return {"matches": result.get("total", len(values)), "how": how,
                "low": values[min(1, len(values) - 1)], "typical": values[len(values) // 2]}
