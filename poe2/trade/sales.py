"""What was listed and what it really sold for, so that the income in sell_plan is not a guess.

Usage: python -m poe2.trade.sales                          open listings, sales and the share of the asking price they brought
       python -m poe2.trade.sales sold "Horror Mark" "1 divine"      without a price: what it was listed for last
       python -m poe2.trade.sales withdrawn "Horror Mark"            taken off the market unsold
The triage adds every item whose copied text has a price note ("Note: ~price 2 chaos"). Everything stays in data/sales.json;
the sales are what the user reports, nothing is read from the account.
"""
import argparse, hashlib, os, re, statistics, time

from poe2.core import cli, config
from poe2.trade.market import Market

FILE = os.path.join(config.ROOT, "data", "sales.json")
USUAL = 0.8      # share of the asking price a seller gets, as long as too few sales are known: a guess
LEAST, LAST = 5, 20  # sales needed to replace it, and how many of the newest ones count
SHORT = {"ex": "exalted", "exalts": "exalted", "div": "divine", "divines": "divine", "chaos orb": "chaos", "exalted orb": "exalted", "divine orb": "divine"}


def in_exalted(market, text):
    """"2 chaos", "1.5 div" or "~price 2 chaos" in exalted, or None when it is not a price."""
    found = re.fullmatch(r"(?:~(?:price|b/o) )?\s*(\d+(?:\.\d+)?)(?:/(\d+))?\s*([a-z][a-z' -]*)", (text or "").strip().lower())
    if not found:
        return None
    amount, parts, currency = found.groups()
    rate = market._rate(SHORT.get(currency.strip(), currency.strip()))
    return float(amount) / float(parts or 1) * rate if rate and float(parts or 1) else None


class Ledger:
    def __init__(self, market):
        self.market, self.kept = market, market._load(FILE)
        self.rows = self.kept.setdefault(market.league, [])

    def save(self):
        self.market._save(FILE, self.kept)

    def open(self):
        return [r for r in self.rows if r["state"] == "listed"]

    def record(self, items, now=None):
        """Items from items.parse; item["worth"] is what similar ones are listed for. Returns how many have a price note."""
        now, seen = now or time.time(), 0
        for item in items:
            asked = in_exalted(self.market, item["note"])
            if asked is None:
                continue
            seen += 1
            name = hashlib.sha1("|".join([item["class"], item["title"], str(item["ilvl"])] + item["mods"]).encode("utf-8")).hexdigest()
            row = next((r for r in self.open() if r["id"] == name), None)
            if row is None:
                row = {"id": name, "title": item["title"], "class": item["class"], "since": now, "state": "listed", "guess": None}
                self.rows.append(row)
            row.update(asked=asked, seen=now, guess=row["guess"] or item.get("worth"))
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
            lines.append("  %s: ~%.0f ex%s, listed for %s%s" % (row["title"], row["asked"], ", similar ones ~%.0f ex" % row["guess"] if row["guess"] else "",
                                                         days(row), " | not in the last list that was read: sold?" if row["seen"] < last else ""))
        sold = [r for r in self.rows if r["state"] == "sold"]
        lines.append("Sold (%d, ~%.0f ex):" % (len(sold), sum(r["got"] for r in sold)))
        lines += ["  %s: ~%.0f ex after %s" % (r["title"], r["got"], days(r)) for r in sold[-10:]]
        withdrawn = sum(r["state"] == "withdrawn" for r in self.rows)
        return "\n".join(lines + (["Withdrawn unsold: %d" % withdrawn] if withdrawn else []) + [
            "sell_plan counts %.0f%% of an asking price as income (%s)." % (self.share()[0] * 100, self.share()[1])])


def value(market, action="list", item=None, price=None):
    ledger = Ledger(market)
    if action not in ("list", "sold", "withdrawn"):
        raise ValueError("action is list, sold or withdrawn")
    if action == "list":
        return ledger.report()
    if not item:
        raise ValueError("give the name of the item")
    row = ledger.close(item, action, price)
    return "%s: %s%s\n%s" % (row["title"], action, " for ~%.0f ex" % row["got"] if action == "sold" else "", ledger.report())


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("action", nargs="?", default="list", choices=("list", "sold", "withdrawn"))
    parser.add_argument("item", nargs="?")
    parser.add_argument("price", nargs="?", help='for example "2 chaos"')
    args = parser.parse_args()
    cli.run(lambda: value(Market(), args.action, args.item, args.price))


if __name__ == "__main__":
    main()
