"""The best set of items for a budget, out of the listings find_upgrades has saved: one item can bring back what another loses, so the
best set is not the best item of every slot.

Usage: python -m poe2.trade.best_set BUDGET [--slots ring,belt,boots] [--hours 48] [--damage-first] [--build NAME]
Makes no trade search: run find_upgrades for the slots first. Every listing is measured alone, sets are put together from those numbers
within the budget, and the promising ones are measured as a whole in PoB. Read-only: it gives links, the user buys.
"""
import argparse, math, os, time

from poe2.core import builds, cli, config
from poe2.core.measure import cautions, combined, gains, measure, problems, tables, text_file
from poe2.core.pob_engine import Engine
from poe2.trade.find_upgrades import saved_file, variants, worn_runes
from poe2.trade.listings import drawbacks
from poe2.trade.kinds import FLASKS, KINDS
from poe2.trade.market import Market
from poe2.trade.find_upgrades import item_link

HOURS = 48         # older listings are left out: most of them are sold
PER_SLOT = 14      # candidates kept per slot
WIDTH = 30         # sets kept per price step while they are put together
PRICE_STEPS = 12
MEASURED = 40      # sets measured as a whole
SUMS = ("fire", "cold", "lightning", "str", "dex", "int", "spirit", "move")


def saved_listings(market, names, hours, now=None):
    """({kind: [entry]}, notes) of the searches that are recent enough and for this league."""
    found, notes, now = {}, [], now or time.time()
    for name in names:
        saved = market._load(saved_file(name))
        listings = list((saved.get("listings") or {}).values())
        if not listings or saved.get("league") != market.league:
            notes.append("%s: no saved search" % name)
            continue
        age = (now - os.path.getmtime(saved_file(name))) / 3600
        if age > hours:
            notes.append("%s: the search is %.0f h old, left out" % (name, age))
            continue
        found[name] = listings
        if age > 6:
            notes.append("%s: the search is %.0f h old, some items may be sold" % (name, age))
    return found, notes


def candidates(engine, xml, market, listings, budget):
    """[{slot: [candidate]}, texts, old]; candidate: price, entry, runes, text number, change = (log damage per skill, log EHP, SUMS)."""
    slots, texts, old = {}, [], None
    for name, entries in listings.items():
        owners, own, mine = [], [], worn_runes(xml, name)
        for entry in entries:
            price = entry["listing"].get("price")
            rate = price and market._rate(price["currency"])
            if rate and price["amount"] * rate <= budget and not drawbacks(entry["item"]):
                for runes, text in variants(entry["item"], name, mine):
                    owners.append((entry, price["amount"] * rate, runes))
                    own.append(text)
        results, _ = measure(engine, xml, own, KINDS[name].slots)
        for (index, slot), new in results.items():
            if not index:
                old = old or new
                continue
            now = results[0, slot]
            if not all(new["dps"]) or not new["ehp"]:
                continue
            entry, price, runes = owners[index - 1]
            change = [math.log(n / o) for n, o in zip(new["dps"], now["dps"])] + [math.log(new["ehp"] / now["ehp"])]
            slots.setdefault(slot, []).append({
                "price": price, "entry": entry, "runes": runes, "text": len(texts) + index, "score": gains(new, now)[2],
                "change": change + [new[k] - now[k] for k in SUMS], "short": new["short"] - now["short"]})
        texts += own
    return {slot: shortlist(rows) for slot, rows in slots.items()}, texts, old


def shortlist(rows, most=PER_SLOT):
    """Items that are the best for their price, by score or by score with resistances counted too (they pay for another item)."""
    kept = {}
    helps = lambda r: 0.15 * sum(r["change"][-len(SUMS):][:3])
    for value in (lambda r: r["score"], lambda r: r["score"] + helps(r), lambda r: 0.3 * r["score"] + helps(r)):
        best, front = -1e9, []
        for row in sorted(rows, key=lambda r: (r["price"], -value(r))):
            if value(row) > best + 0.3:
                best = value(row)
                front.append(row)
        for row in front[-(most // 3 + 1):]:
            kept[row["text"]] = row
    return list(kept.values())


def estimate(change, old, damage_first=False):
    """(score, what is missing in points) of a set from the sum of its changes."""
    many = len(config.SKILLS)
    damage = sum(math.exp(c) - 1 for c in change[:many]) / many * 100
    sums = dict(zip(SUMS, change[many + 1:]))
    # measured resistances stop at the cap, so a set may keep more than this says: PoB has the last word
    lost = sum(max(0, -sums[k]) for k in ("fire", "cold", "lightning"))
    lost += max(0, -(old["spirit"] + sums["spirit"])) + max(0, -sums["move"])
    return damage + (0.1 if damage_first else config.EHP_WEIGHT) * (math.exp(change[many]) - 1) * 100, lost


def assemble(slots, old, budget, damage_first=False):
    """Sets [(score, missing, price, {slot: candidate})] put together slot by slot; per price step the best ones are kept."""
    size = len(config.SKILLS) + 1 + len(SUMS)
    states = [(0.0, (0.0,) * size, ())]
    order = sorted(slots, key=lambda s: -max(r["score"] for r in slots[s]))
    rate = lambda state: (lambda e: e[0] - 0.7 * e[1])(estimate(state[1], old, damage_first))
    for slot in order:
        grown = list(states)
        for price, change, picks in states:
            taken = {c["entry"]["id"] for _, c in picks}
            for row in slots[slot]:
                if price + row["price"] <= budget and row["entry"]["id"] not in taken:
                    grown.append((price + row["price"], tuple(a + b for a, b in zip(change, row["change"])), picks + ((slot, row),)))
        steps = {}
        for state in grown:
            steps.setdefault(int(state[0] / budget * PRICE_STEPS), []).append(state)
        states = [s for group in steps.values() for s in sorted(group, key=rate, reverse=True)[:WIDTH]]
    return [estimate(change, old, damage_first) + (price, dict(picks)) for price, change, picks in states if picks]


def whole(engine, xml, texts, sets):
    """(numbers as worn, [numbers of each set])"""
    with text_file(texts) as items, text_file(["|".join("%d@%s" % (c["text"], slot) for slot, c in one.items()) for one in sets]) as chosen:
        found = tables(engine, xml, "sets.lua", items=items, sets=chosen)[0]
    rows = [combined([lines[n] for lines in found], 1) for n in range(len(sets) + 1)]
    return rows[0], rows[1:]


def improve(measured, slots, budget, worth, most=4):
    """Climb from a set by changing, adding or leaving out one item at a time, always measured as a whole. measured(sets) -> [numbers]"""
    def climb(now, value):
        for _ in range(most):
            tried = []
            for slot, rows in slots.items():
                rest = {s: c for s, c in now.items() if s != slot}
                spent, taken = sum(c["price"] for c in rest.values()), {c["entry"]["id"] for c in rest.values()}
                tried += [dict(rest, **{slot: r}) for r in rows if spent + r["price"] <= budget and r["entry"]["id"] not in taken
                          and r is not now.get(slot)]
                tried += [rest] if slot in now and rest else []
            if not tried:
                break
            best, new = max(zip(map(worth, measured(tried), tried), range(len(tried))), key=lambda t: t[0])
            if best <= value + 0.2:
                break
            now, value = tried[new], best
        return now, value
    return climb


def choose(engine, xml, slots, texts, budget, damage_first=False):
    """(as worn, the best set {slot: candidate} or None, its numbers)."""
    old, _ = whole(engine, xml, texts, [])
    sets = sorted(assemble(slots, old, budget, damage_first), key=lambda s: -(s[0] - 0.7 * s[1]))
    sets = [s[3] for s in sorted(sets[:4 * MEASURED], key=lambda s: (s[1] > 12, -s[0]))[:MEASURED]]
    if not sets:
        return old, None, None

    def worth(new, items):
        dps, ehp, _ = gains(new, old)
        # a problem costs more than any gain; an exalted costs a little, so that a dearer item has to earn it
        return (sum(dps) / len(dps) + (0.1 if damage_first else config.EHP_WEIGHT) * ehp - 100 * len(problems(new, old))
                - 2 * sum(c["price"] for c in items.values()) / budget)
    measured = lambda some: whole(engine, xml, texts, some)[1]
    ranked = sorted(zip(map(worth, measured(sets), sets), range(len(sets))), reverse=True)
    climb = improve(measured, slots, budget, worth)
    best = max((climb(sets[n], value) for value, n in ranked[:3]), key=lambda r: r[1])[0]
    return old, best, measured([best])[0]


def report(engine, xml, market, best, old, new, texts, budget, notes):
    if best is None or problems(new, old) or gains(new, old)[2] < 1:
        return "\n".join(["No set for up to %g ex improves the build without breaking something." % budget] + notes)
    order, left, numbers = [], dict(best), {}
    while left:  # what to buy first: the item that helps most on top of those already bought, without breaking anything if possible
        bought = dict(order)
        tried = [dict(bought, **{slot: c}) for slot, c in left.items()]
        rows = whole(engine, xml, texts, tried)[1]
        slot, row = min(zip(left, rows), key=lambda r: (len(problems(r[1], old)), -gains(r[1], old)[2]))
        order.append((slot, left.pop(slot)))
        numbers[slot] = row
    dps, ehp, score = gains(new, old)
    lines = ["Best set found for up to %g ex, measured together: ~%.0f ex | score %+.1f" % (budget, sum(c["price"] for c in best.values()), score)]
    lines += ["  %-16s %+.1f%%" % (skill, d) for skill, d in zip(config.SKILLS, dps)] + ["  %-16s %+.1f%%" % ("EHP", ehp)]
    lines += ["CAREFUL: " + text for text in cautions(new, old)] + ["", "In this order (the numbers are the total after each step):"]
    for number, (slot, c) in enumerate(order, 1):
        row, item = numbers[slot], c["entry"]["item"]
        dps, ehp, _ = gains(row, old)
        broken = problems(row, old)
        lines.append("  %d. %s: %s, %s%s | %g %s (~%.0f ex) | damage %+.1f%%, EHP %+.1f%%%s" % (
            number, slot, item.get("name") or "-", item["typeLine"], " with " + c["runes"] if c["runes"] else "", c["entry"]["listing"]["price"]["amount"],
            c["entry"]["listing"]["price"]["currency"], c["price"], sum(dps) / len(dps), ehp,
            " | until the rest is bought: " + ", ".join(broken) if broken else ""))
        lines.append("     " + item_link(market, c["entry"]))
    return "\n".join(lines + [""] + notes + [
        "Only saved listings were used: an item that is gone changes the set, so open all links before buying the first one, and run this "
        "again if one is missing. Runes are not in the prices. PoB numbers against a Pinnacle boss with %s off." % (config.DISABLED or "nothing")])


def value(engine, xml, market, budget, names=None, hours=HOURS, damage_first=False):
    names = names or [n for n in KINDS if n not in FLASKS and os.path.exists(saved_file(n))]
    unknown = [n for n in names if n not in KINDS or n in FLASKS]
    if unknown:
        raise ValueError("unknown slot %s: use %s" % (", ".join(unknown), ", ".join(n for n in KINDS if n not in FLASKS)))
    if budget <= 0:
        raise ValueError("the budget has to be more than 0")
    listings, notes = saved_listings(market, names, hours)
    if not listings:
        raise ValueError("no recent listings: run find_upgrades for the slots first\n" + "\n".join(notes))
    slots, texts, _ = candidates(engine, xml, market, listings, budget)
    slots = {s: rows for s, rows in slots.items() if rows}
    if not slots:
        raise ValueError("none of the saved listings costs %g ex or less" % budget)
    old, best, new = choose(engine, xml, slots, texts, budget, damage_first)
    return report(engine, xml, market, best, old, new, texts, budget, notes)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("budget", type=float, help="exalted for the whole set")
    parser.add_argument("--slots", default="", help="kinds of items, comma separated; default: all that were searched")
    parser.add_argument("--hours", type=float, default=HOURS, help="oldest search used, default %d" % HOURS)
    parser.add_argument("--damage-first", action="store_true")
    parser.add_argument("--build", default=config.BUILD)
    args = parser.parse_args()
    cli.run(lambda: value(Engine(), builds.load(args.build), Market(), args.budget, [s.strip() for s in args.slots.split(",") if s.strip()],
                          args.hours, args.damage_first))


if __name__ == "__main__":
    main()
