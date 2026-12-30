"""What was listed and what it really sold for, so that the income in sell_plan is not a guess.

Usage: python -m poe2.trade.sales                          open listings, sales and the share of the asking price they brought
       python -m poe2.trade.sales sold "Horror Mark" "1 divine"      without a price: what it was listed for last
       python -m poe2.trade.sales withdrawn "Horror Mark"            taken off the market unsold
       python -m poe2.trade.sales rules                              what the sales say about prices, and the sales themselves
The triage adds every item whose copied text has a price note ("Note: ~price 2 chaos"). Everything stays in the database (core/store.py);
the sales are what the user reports, nothing is read from the account.
A row keeps the whole item: its text, what the trade site sent for it ("item") and every modifier with its side, tier and
range ("affixes"; "guess" marks a tier worked out from the value). public_tabs.py keeps every own item it reads, since only
the listings have the tiers and they are gone once the item is sold.
"""
import argparse, hashlib, json, os, re, statistics, time

from poe2.core import cli, config, store
from poe2.items.items import bare, parse
from poe2.trade import rules
from poe2.trade.market import Market

FILE = os.path.join(config.ROOT, "data", "sales")
USUAL = 0.8      # share of the asking price a seller gets, as long as too few sales are known: a guess
LEAST, LAST = 5, 20  # sales needed to replace it, and how many of the newest ones count
SHORT = {"ex": "exalted", "exalts": "exalted", "div": "divine", "divines": "divine", "chaos orb": "chaos", "exalted orb": "exalted", "divine orb": "divine"}


def in_exalted(market, text):
    """"2 chaos", "1.5 div" or "~price 2 chaos" in exalted, or None when it is not a price."""
    found = re.fullmatch(r"(?:~(?:price|b/o) )?\s*(\d+(?:\.\d+)?)(?:/(\d+))?\s*([a-z][a-z' -]*)", (text or "").strip().lower())
    if not found:
        return None
    amount, parts, currency = found.groups()
    rate = market.rate(SHORT.get(currency.strip(), currency.strip()))
    return float(amount) / float(parts or 1) * rate if rate and float(parts or 1) else None


def identity(item):
    """The same item gives the same id in a scan, a copy and the ledger. item: from items.parse."""
    return hashlib.sha1("|".join([item["class"], item["title"], str(item["ilvl"])] + item["mods"]).encode("utf-8")).hexdigest()


def row_of(item, now):
    """A new ledger row. It keeps what rules.py learns from."""
    return {"id": identity(item), "title": item["title"], "class": item["class"], "rarity": item["rarity"], "ilvl": item["ilvl"],
            "corrupted": item["corrupted"], "mods": item["mods"], "text": bare(item["text"]), "since": now, "state": "listed", "guess": None, "asked": None}


def items_file(beside):
    """Every own item as the trade site sent it, kept in the database of this file."""
    return os.path.join(os.path.dirname(beside), "own_items")


def keep_items(league, beside, found):
    """found: {text of an item: the item as the site sent it}."""
    store.put(items_file(beside), {"%s|%s" % (league, identity(parse(text))): item for text, item in found.items()})


def tiered(item):
    """Whether what the site sent for an item names the tiers: a listing does, the history of the sales does not."""
    return any(isinstance(mod, dict) and mod.get("mods") for field in ("implicitMods", "fracturedMods", "explicitMods", "craftedMods", "desecratedMods")
               for mod in (item or {}).get(field) or [])


def describe(row, items):
    """Gives a row the whole item and its modifiers one by one. items: {identity: the item as the site sent it}, what keep_items() saved."""
    from poe2.items import affixes  # it reads the trade listings, which read this module
    kept = items.get(identity(parse(row["text"])) if row.get("text") else row.get("id"))  # an old row has another id
    if kept and not tiered(row.get("item")):
        row["item"] = kept
    text = row.get("text")
    if not text:  # a row of an older version: what its parts say
        text = "\n--------\n".join(["\n".join(["Item Class: " + row.get("class", ""), "Rarity: " + row.get("rarity", "Rare")] + row.get("title", "?").split(", ")),
                                     "Item Level: %d" % row.get("ilvl", 0), "\n".join(row.get("mods", []))])
    row["affixes"] = affixes.structured(text, row.get("item"))


def rows_of(league):
    """{key: row} of the ledger, the oldest first."""
    return store.entries(FILE, league + "|")


def estimated(league):
    """{identity of an item: (when it was last priced, exalted)} from every price check and tab, for what was sold or listed since."""
    from poe2.trade import history
    return {row["id"]: (row["time"], row["price"]["typical"]) for row in store.entries(history.FILE, league + "|").values() if history.sound(row)}


class Ledger:
    def __init__(self, market):
        self.market = market
        self._read = [(key, row, json.dumps(row)) for key, row in rows_of(market.league).items()]  # as they were, to save only what changed
        self.rows = [row for _, row, _ in self._read]

    def save(self):
        """Writes the rows that are new or changed: another program may have changed others since."""
        there, known = {id(row) for row in self.rows}, {id(row) for _, row, _ in self._read}
        before = {id(row): text for _, row, text in self._read}
        touched = [row for row in self.rows if before.get(id(row)) != json.dumps(row)]
        found = store.entries(items_file(FILE), self.market.league + "|") if touched else {}
        items = {key.split("|", 1)[1]: item for key, item in found.items()}
        for row in touched:
            describe(row, items)
        changed = {key: row for key, row, before in self._read if id(row) in there and json.dumps(row) != before}
        gone = [key for key, row, _ in self._read if id(row) not in there]
        new = {"%s|%d-%d" % (self.market.league, time.time_ns(), n): row for n, row in enumerate(r for r in self.rows if id(r) not in known)}
        if changed or new or gone:
            store.put(FILE, dict(changed, **new), gone)
        self._read = [(key, row, json.dumps(row)) for key, row in [(k, r) for k, r, _ in self._read if id(r) in there] + list(new.items())]

    def open(self):
        return [r for r in self.rows if r["state"] == "listed"]

    def record(self, items, now=None):
        """Items from items.parse; item["worth"] is what similar ones are listed for. Returns how many have a price note."""
        now, seen, before = now or time.time(), 0, estimated(self.market.league)
        for item in items:
            asked = in_exalted(self.market, item["note"])
            if asked is None:
                continue
            seen += 1
            name = identity(item)
            if any(r["id"] == name and r["state"] == "sold" and now - r["ended"] < 86400 for r in self.rows):
                continue  # an older scan of an item that was marked as sold since
            row = next((r for r in self.open() if r["id"] == name), None)
            if row is None:
                row = row_of(item, now)
                self.rows.append(row)
            row.update(asked=asked, seen=now, guess=row["guess"] or item.get("worth") or before.get(name, (0, None))[1])
        if seen:
            self.save()
        return seen

    def close(self, name, state, price=None):
        rows = [r for r in self.open() if name.lower() in r["title"].lower()]
        if len(rows) != 1:
            raise ValueError("%s open listings match \"%s\"%s" % (len(rows) or "no", name, ": " + "; ".join(r["title"] for r in rows) if rows else
                                                               ". Listings are added when an item with a price note is copied and triaged"))
        got = in_exalted(self.market, price) if price else rows[0]["asked"]
        if got is None:
            raise ValueError("not a price: %s (use for example \"2 chaos\")" % price)
        rows[0].update(state=state, ended=time.time(), **({"got": got} if state == "sold" else {}))
        self.save()
        return rows[0]

    def find(self, text):
        """The newest row of this item, or None."""
        name = identity(parse(text))
        return next((r for r in reversed(self.rows) if r["id"] == name), None)

    def mark(self, text, state, price=None, guess=None):
        """What the user says about an item: "listed", "sold", "withdrawn" or "undo". price: "2 chaos"; guess: its estimate in exalted."""
        now, row = time.time(), self.find(text)
        if state == "undo":
            if row is None:
                raise ValueError("nothing is marked for this item")
            self.rows.remove(row)
            self.save()
            return None
        got = in_exalted(self.market, price) if price else None
        if price and got is None:
            raise ValueError("not a price: %s (use for example \"2 chaos\")" % price)
        if row is None or row["state"] != "listed":
            row = row_of(parse(text), now)
            self.rows.append(row)
        row.update(state=state, seen=now, guess=row["guess"] or guess)
        if state == "listed":
            if got is None:
                raise ValueError("give the price it is listed for")
            row["asked"] = got
        else:
            row["ended"] = now
        if state == "sold":
            row["got"] = got if got is not None else row["asked"]
            if row["got"] is None:
                self.rows.remove(row)
                raise ValueError("give the price it sold for")
        self.save()
        return row

    def rules(self):
        return rules.infer(self.rows)

    def learned(self):
        """The rules, then the rows they come from, for a reader who wants to look further than the greedy search."""
        found = self.rules()
        lines = ["Rules from your sales (%d):" % len(found)] + ["  " + rules.say(r) for r in found]
        if not found:
            lines.append("  none yet: a rule needs %d sales that agree" % rules.LEAST)
        lines.append("Data (state | title | class | estimate ex | asked ex | got ex | days | modifiers):")
        for row in self.rows[-200:]:
            lines.append("  " + " | ".join(str(v) for v in (
                row["state"], row["title"], row["class"], "%.3g" % row["guess"] if row.get("guess") else "-",
                "%.3g" % row["asked"] if row.get("asked") else "-", "%.3g" % row["got"] if row.get("got") else "-",
                "%.0f" % ((row.get("ended", time.time()) - row["since"]) / 86400), "; ".join(row.get("mods", [])))))
        return "\n".join(lines)

    def remember_estimates(self):
        """Sales without an estimate get the one that was made before they sold, if there was one."""
        before, found = estimated(self.market.league), 0
        for row in self.rows:
            when, price = before.get(row["id"], (0, None))
            if row["state"] == "sold" and not row.get("guess") and price and when <= row["ended"]:
                row["guess"], found = price, found + 1
        return found

    def accuracy(self):
        """How the estimates did against what was really paid, in one line."""
        shares = self.shares()
        if not shares:
            return "Estimates against sales: no sale had an estimate yet. Price an item before you list it."
        off = statistics.median(max(share, 1 / share) for share in shares if share)
        return "Estimates against sales: %d with an estimate, half of them within x%.1f, the middle one brought %.0f%% of it." % (len(shares), off, 100 * statistics.median(shares))

    def shares(self):
        """What each of the newest sales brought, as a share of what similar items were listed for."""
        sold = sorted((r for r in self.rows if r["state"] == "sold" and r.get("guess")), key=lambda r: r["ended"])
        return [r["got"] / r["guess"] for r in sold[-LAST:]]

    def share(self):
        """(share of the asking price to count as income, where it comes from)"""
        shares = self.shares()
        if len(shares) < LEAST:
            return USUAL, "a guess; %d of %d sales known" % (len(shares), LEAST)
        return min(1.2, max(0.3, statistics.median(shares))), "from your last %d sales" % len(shares)

    def report(self):
        now, days = time.time(), lambda row: "%.0f days" % ((row.get("ended", time.time()) - row["since"]) / 86400)
        last = max((r["seen"] for r in self.rows), default=now)
        lines = ["Open listings (%d):" % len(self.open())]
        for row in sorted(self.open(), key=lambda r: r["since"]):
            lines.append("  %s: ~%.0f ex%s, listed for %s%s" % (row["title"], row["asked"] or 0, ", similar ones ~%.0f ex" % row["guess"] if row["guess"] else "",
                                                         days(row), " | not in the last list that was read: sold?" if row["seen"] < last else ""))
        sold = [r for r in self.rows if r["state"] == "sold"]
        lines.append("Sold (%d, ~%.0f ex):" % (len(sold), sum(r["got"] for r in sold)))
        lines += ["  %s: ~%.0f ex after %s" % (r["title"], r["got"], days(r)) for r in sold[-10:]]
        withdrawn = sum(r["state"] == "withdrawn" for r in self.rows)
        lines.append(self.accuracy())
        return "\n".join(lines + (["Withdrawn unsold: %d" % withdrawn] if withdrawn else []) + [
            "sell_plan counts %.0f%% of an asking price as income (%s)." % (self.share()[0] * 100, self.share()[1])])


def value(market, action="list", item=None, price=None):
    ledger = Ledger(market)
    if action not in ("list", "sold", "withdrawn", "rules"):
        raise ValueError("action is list, sold, withdrawn or rules")
    if action == "list":
        return ledger.report()
    if action == "rules":
        return ledger.learned()
    if not item:
        raise ValueError("give the name of the item")
    row = ledger.close(item, action, price)
    return "%s: %s%s\n%s" % (row["title"], action, " for ~%.0f ex" % row["got"] if action == "sold" else "", ledger.report())


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("action", nargs="?", default="list", choices=("list", "sold", "withdrawn", "rules"))
    parser.add_argument("item", nargs="?")
    parser.add_argument("price", nargs="?", help='for example "2 chaos"')
    args = parser.parse_args()
    cli.run(lambda: value(Market(), args.action, args.item, args.price))


if __name__ == "__main__":
    main()
