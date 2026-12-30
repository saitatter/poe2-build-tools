"""Requests to the trade site and poe.ninja: how many may be sent, and what is kept of the answers.

Anonymous requests, unless "login" is set (see trade_login.py): then PoB's own code sends searches with its login.
The trade site limits requests per IP (shared with your browser), so requests are paced at half of the limits
it announces (remembered between runs as rate_state, see core/store.py), and after a refusal nothing is sent until the
wait it asked for is over. On top of that all kinds of requests together are kept to 15 in 5 minutes: on
2026-12-26 the site refused us nine times for 10 minutes, well inside the limits it announces, seven of them at
24-34 requests of all kinds in 5 minutes and two at 12, soon after an earlier refusal. This is a guess from those
times, not a published rule.
All 20 refusals up to 2026-12-29 came with 14 or more requests in the last 5 minutes, so the first few of a quiet time, as for one price
check, follow each other quickly; only then do they keep their distance.
Refusals are kept in rate_log, and what changes slowly in site_cache.
"""
import http.client, json, os, time, urllib.error, urllib.request

from poe2.core import config, store

TRADE = "https://www.pathofexile.com/api/trade2"
RATE = os.path.join(config.ROOT, "data", "rate_state")
LOG = os.path.join(config.ROOT, "data", "rate_log")
SITE = os.path.join(config.ROOT, "data", "site_cache")
GAP = {"search": 12, "exchange": 12, "fetch": 2.5}  # least seconds between two requests of a kind
QUICK, QUICK_UNDER = {"search": 2, "exchange": 2, "fetch": 0.5}, 8  # the same while fewer requests than this were sent in 5 minutes
TOTAL, TOTAL_WINDOW = 15, 300   # requests of all kinds together
CAREFUL, CAREFUL_FOR = 8, 1800  # the same, for this many seconds after a refusal has ended


class MarketError(Exception):
    pass


class RateLimited(MarketError):
    """Nothing may be sent for "wait" more seconds."""
    def __init__(self, text, wait):
        super().__init__(text)
        self.wait = float(wait)


class Site:
    def __init__(self):
        state = store.load(RATE)
        self.history = state.get("history", {})  # policy -> request times
        self.rules = state.get("rules", {})      # policy -> [(max hits, seconds)]
        self.blocked = state.get("blocked", 0)   # no trade requests before this time
        self.others = state.get("others", {})    # policy -> {window: [time, hits that were not ours]}
        self.until = None   # a time after which no request waits for its turn: who asks wants an answer by then
        self.patience = 0   # seconds listings.search may spend waiting for a rate limit to end
        self.login = None   # trade_login.Login: sends searches and downloads with the PoB login
        self.on_wait = None  # called with the seconds before a request waits for its turn
        self.aged = None    # what to tell when old rates had to be used

    def cached(self, key, hours, load, hours_of=None, stale=0):
        """A value kept between runs; load() is called when it is missing or too old. hours_of(value): hours for this value.
        stale: hours for which the old value is still better than none when load() fails; "aged" then says so."""
        kept = store.entry(SITE, key)
        age = (time.time() - kept["time"]) / 3600 if kept else None
        if kept and age < (hours_of(kept["value"]) if hours_of else hours):
            return kept["value"]
        try:
            value = load()
        except MarketError as error:
            if not kept or age >= stale:
                raise
            self.aged = "the rates are %.0f h old, new ones could not be read: %s" % (age, error)
            return kept["value"]
        store.put(SITE, {key: {"time": time.time(), "value": value}}, days=30)
        return value

    # -- what may be sent
    def _save_rate(self):
        store.save(RATE, {"history": self.history, "rules": self.rules, "blocked": self.blocked, "others": self.others})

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
        with store.transaction(RATE):
            self._reload_rate()
            self._save_rate()

    def _reload_rate(self):
        """Take over what another process (MCP server, a script) sent or was refused since we started."""
        state = store.load(RATE)
        self.blocked = max(self.blocked, state.get("blocked", 0))
        for policy, times in state.get("history", {}).items():
            self.history[policy] = sorted(set(times) | set(self.history.get(policy, [])))
        for policy, windows in state.get("others", {}).items():
            known = self.others.setdefault(policy, {})
            for window, seen in windows.items():
                known[window] = max(seen, known.get(window, [0, 0]))
        for policy, rules in state.get("rules", {}).items():
            self.rules.setdefault(policy, rules)

    def _block(self, seconds, policy):
        with store.transaction(RATE):
            self._reload_rate()
            now = time.time()
            self.blocked = max(self.blocked, now + float(seconds))
            self._save_rate()
            store.put(LOG, {"%.6f" % now: {"time": time.strftime("%Y-%m-%d %H:%M:%S"), "policy": policy, "wait": float(seconds),
                                           "ours": {p: {w: sum(1 for t in times if t > now - w) for w in (10, 60, 300)}
                                                    for p, times in self.history.items()},
                                           "others": self.others.get(policy)}}, keep=500)
        raise RateLimited("trade site rate limit (%s): wait %d min" % (policy, float(seconds) / 60 + 1), seconds)

    def get(self, url, body=None, policy=None):
        if policy:
            self._pace(policy)
        if self.login and policy in ("search", "fetch"):
            status, headers, data = self.login.send(url, json.dumps(body) if body else None)
            if status == 429:
                self._block(headers.get("Retry-After") or 60, policy)
            self._note(headers, policy)
            if status != 200:
                raise MarketError("HTTP %d from %s: %s" % (status, url.split("?")[0], data[:200]))
            return self._json(data, url)
        request = urllib.request.Request(url, data=json.dumps(body).encode() if body else None, headers={
            "User-Agent": "poe2-price-helper", "Accept": "application/json", "Content-Type": "application/json"})
        try:
            with urllib.request.urlopen(request, timeout=30) as response:
                headers, data = response.headers, response.read()
        except urllib.error.HTTPError as error:
            if error.code == 429:
                self._block(error.headers.get("Retry-After", 60), policy)
            self._note(error.headers, policy)  # refused queries count too
            try:
                said = error.read()[:200]
            except (OSError, http.client.HTTPException):
                said = b"no text"
            raise MarketError("HTTP %d from %s: %s" % (error.code, url.split("?")[0], said)) from error
        except (OSError, http.client.HTTPException) as error:  # the second one: an answer that breaks off
            raise MarketError("cannot reach %s: %s" % (url.split("/")[2], error)) from error
        self._note(headers, policy)
        return self._json(data, url)

    @staticmethod
    def _json(data, url):
        try:
            return json.loads(data)
        except ValueError as error:
            raise MarketError("%s did not answer with data (maintenance?): %s" % (url.split("/")[2], data[:80])) from error

    def _pace(self, policy):
        """Wait until a request of this kind is safe, then book it."""
        while True:
            with store.transaction(RATE):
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
            if self.until and time.time() + wait > self.until:
                raise RateLimited("the next request to the trade site may be sent in %d s" % (wait + 1), wait)
            if self.on_wait:
                self.on_wait(wait)
            time.sleep(min(wait, 15) + 0.1)

    def _wait(self, policy):
        times = self.history.setdefault(policy, [])
        times[:] = [t for t in times if t > time.time() - 21600]
        now, wait = time.time(), 0
        total = CAREFUL if now - self.blocked < CAREFUL_FOR else TOTAL
        everything = sorted(t for kind in self.history.values() for t in kind if t > now - TOTAL_WINDOW)
        gap = GAP if len(everything) >= QUICK_UNDER or total == CAREFUL else QUICK
        if times:
            wait = max(0, times[-1] + min(gap.get(policy, 0), GAP.get(policy, 0)) - now)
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
