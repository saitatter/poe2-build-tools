"""Records the sales that the trade site lists in your history: the price each item really brought. No window and no requests:
app/session.py reads the history with your login and gives the answer to record().

An answer is {"result": [{"item_id", "time": "2026-12-29T10:00:00Z", "price": {"amount", "currency"}, "item": as in a listing}, ...]}.
"""
import calendar, os, time

from poe2.core import store
from poe2.items import public_tabs, stash_jobs, stash_tab, triage
from poe2.items.items import bare, parse
from poe2.trade import sales
from poe2.trade.site import SITE

APART = 20 * 60    # seconds between two readings that count, and after the import: the history may be late
READINGS = 2       # without a sale before an item that left the public tabs counts as taken back
SHOWN = 7 * 86400  # that long it can be corrected in the to do list
FULL = 100         # an answer this long may leave out older sales
RECENT = 3 * 86400  # an item without modifiers, as currency, is only looked for this long: later it is another one like it


def moment(text):
    return calendar.timegm(time.strptime(text[:19], "%Y-%m-%dT%H:%M:%S"))


def value_of(price, rates, digest):
    """In exalted, or None without a rate for its orb."""
    unit = str(price["currency"]).lower()
    rate = 1.0 if unit in ("exalted", "exalted orb") else rates.get(unit) or digest.get(unit)
    return float(price["amount"]) * rate if rate else None


def record(base, rates, answer, known=None, now=None):
    """Writes the sales that are not in the ledger yet, and takes what was sold out of its tab and off the list of what to settle.
    What left the public tabs and is in no reading of the history was taken back by the user.
    {"new": [titles], "unknown": how many have no usable price or text, "back": [titles taken back]}. The same answer again records nothing twice."""
    now = now or time.time()
    ledger = sales.Ledger(stash_jobs.LocalMarket(rates))
    league, known = ledger.market.league, public_tabs.bases() if known is None else known
    digest = (store.entry(SITE, "ninja " + league) or {}).get("value") or {}
    have = {row.get("sale") for row in ledger.rows}
    there, worth = {}, {}  # what lies in the tabs, and what it was found to be worth
    for path, prices in stash_jobs.tabs(base).values():
        for row in stash_tab.read_scan(path) if os.path.exists(path) else []:
            there.setdefault(stash_tab.same_item(parse(row[4])), []).append((path, row[:2], row[4]))
        for item in store.load(prices or triage.DETAILS).get("items", []):
            worth[bare(item["text"])] = item.get("worth")
    new, unknown, changed = [], 0, 0
    for sale in answer.get("result") or []:
        try:
            key, when = "%s|%s" % (sale["item_id"], sale["time"]), moment(sale["time"])
            if sale["item"].get("league", league) != league:
                continue
            if key in have:  # recorded by a version that did not keep the item
                for row in ledger.rows:
                    if row.get("sale") == key and not row.get("item"):
                        row["item"], changed = sale["item"], changed + 1
                continue
            item, got = parse(public_tabs.text_of({"item": sale["item"]}, known)), value_of(sale["price"], rates, digest)
        except (KeyError, TypeError, ValueError, IndexError, AttributeError):
            unknown += 1
            continue
        if got is None:
            unknown += 1  # not marked as read: the next time its orb may have a rate
            continue
        # rows of older versions have only a title: then that has to do
        same = [r for r in ledger.rows if not r.get("sale") and r["title"] == item["title"]
                and r.get("ilvl", item["ilvl"]) == item["ilvl"] and r.get("mods", item["mods"]) == item["mods"]]
        # the row of its listing, or what the user marked by hand: the site knows the price better
        row = next((r for state in ("listed", "sold", "withdrawn") for r in reversed(same) if r["state"] == state and r.get("since", 0) <= when + 86400
                    and (state != "withdrawn" or r.get("auto"))), None)
        if row is None:
            row = sales.row_of(item, when)
            ledger.rows.append(row)
        copies = there.get(stash_tab.same_item(item), [])
        if copies:
            row["asked"] = row.get("asked") or stash_tab.noted(parse(copies[0][2])["note"], rates)
            row["guess"] = row.get("guess") or worth.get(bare(copies[0][2]))
        row.update(state="sold", ended=when, seen=max(row.get("seen", 0), when), got=got, sale=key, text=bare(item["text"]), found=False)
        for part, value in sales.row_of(item, when).items():
            row.setdefault(part, value)
        row["since"] = min(row["since"], when)
        row.pop("auto", None)
        if not sales.tiered(row.get("item")):  # that of its listing says more
            row["item"] = sale["item"]
        have.add(key)
        new.append(item["title"])
    changed += tidy(base, ledger, there) or 0
    changed += ledger.remember_estimates()
    entries = answer.get("result") or []
    # a sale that could not be read may be the very item
    back = [] if unknown else taken_back(base, ledger, now, min((moment(s["time"]) for s in entries), default=0) if len(entries) >= FULL else 0)
    if changed or new or back:
        ledger.save()
    return {"new": new, "unknown": unknown, "back": back}


def taken_back(base, ledger, now, reaches):
    """The titles of what now counts as taken back unsold. reaches: how far back the answer goes, 0 for all the way."""
    file = stash_tab.left_file(base)
    left, back = store.load(file).get("items", []), []
    kept = [e for e in left if now - e.get("withdrawn", now) < SHOWN]
    for entry in kept:
        item = parse(entry["text"])
        # one stack of currency is like another, and a part of it may be sold: that stays a question
        if entry.get("withdrawn") or not item["mods"] or now - entry.get("checked", entry["time"]) < APART or reaches > entry["time"] - 86400:
            continue
        entry.update(checked=now, readings=entry.get("readings", 0) + 1)
        if entry["readings"] < READINGS:
            continue
        entry["withdrawn"] = now
        row = ledger.find(entry["text"])
        if row is None or row["state"] != "listed":
            row = sales.row_of(item, entry["time"])
            ledger.rows.append(row)
        row.update(state="withdrawn", ended=now, seen=now, asked=row.get("asked") or entry["asked"], auto=True)
        back.append(entry["title"])
    if left:
        store.save(file, {"items": kept})
    return back


def tidy(base, ledger, there):
    """Each sale accounts for one item: in a tab, or among those that left the public tabs. Whether anything changed."""
    left, changed = store.load(stash_tab.left_file(base)).get("items", []), False
    before = len(left)
    for row in ledger.rows:
        if row.get("found") is not False or not row.get("sale"):
            continue
        item = row["title"], row["ilvl"], tuple(row["mods"])
        if not row["mods"] and time.time() - row["ended"] > RECENT:
            continue
        entry = next((e for e in left if (stash_tab.same_item(parse(e["text"])) == item if row["mods"] else bare(e["text"]) == row["text"])), None)
        copy = there.get(item, [None])[0] if row["mods"] else None  # one stack of currency is like another: the next import tells
        if entry:
            left.remove(entry)
        elif not (copy and stash_tab.take_out(copy[0], copy[1], "sold")):
            continue
        else:
            there[item].remove(copy)
        row["found"] = changed = True
    if len(left) != before:
        store.save(stash_tab.left_file(base), {"items": left})
    return changed
