"""Sell an item as it is, or improve it cheaply first? Every step is judged by what buyers pay, not by the own build.

Usage: python -m poe2.crafting.sell_plan ITEM.txt [--max-cost 100] [--price EX] [--refresh 4]
ITEM.txt holds the text of a Rare, Magic or Normal item (Ctrl+Alt+C in the game). Read-only.

The item is worth the best paid combination of modifiers it has (trade/combos.py), or what similar items are listed for
(trade/price_item.py), whichever is more. Steps (orbs, omens, essences, bones) are simulated with the spawn weights of
craftofexile.com, the same ones craft_odds uses, and every result is priced in the same way. A result that matches no
combination counts as no better than before, so the profit is estimated low rather than high. A Normal item is sold to people
who craft on it themselves: once it has modifiers only a paid combination brings anything.
"""
import argparse, collections, re

from poe2.core import builds, cli, config
from poe2.core.pob_engine import Engine
from poe2.crafting import craft_plan
from poe2.crafting.crafting import Bench, Mod, fill, identify, middle, one_by_one, ranges, spawn_weights, template
from poe2.items.items import parse
from poe2.trade import price_item, sales
from poe2.trade.combos import Book, Lines, base_values, features, fits, share, show, words
from poe2.trade.market import CATEGORIES, Market, MarketError

PARTICLES, WIDTH, LENGTH, FINAL = 200, 12, 4, 6000
WORTH_IT = 5         # least net profit in exalted worth the clicks
FIXED = re.compile(r"\((?:rune|implicit|enchant)\)$")


def load(engine, xml, market, text):
    """The item, its modifiers and everything that can be added to it, without any measuring in PoB."""
    parsed, text = parse(text), one_by_one(text)
    kind = parsed["class"]
    if parsed["rarity"] not in ("Rare", "Magic", "Normal"):
        raise ValueError("only Rare, Magic and Normal items can be planned; for a Unique use price_item")
    text = re.sub(r"^Exceptional (?=%s$)" % re.escape(parsed["base"]), "", text, flags=re.M)  # not part of the base's name in PoB
    if parsed["corrupted"] or re.search(r"^(Mirrored|Sanctified)$", text, re.M):
        raise ValueError("this item cannot be changed any more (corrupted, mirrored or sanctified): use price_item")
    if kind not in CATEGORIES:
        raise ValueError("no trade category for the class: " + (kind or "unknown (copy the whole text)"))
    if parsed["unidentified"]:
        raise ValueError("identify the item first")
    parts = [line.split("\t") for line in engine.run("craft.lua", xml, {"item": text, "off": config.DISABLED, "market": "1"}).splitlines()]
    rows = lambda name: [p[1:] for p in parts if p[0] == name]
    _, base, type_, _, level, _ = rows("item")[0]
    level, limit = int(level), 2 if type_ == "Jewel" else 3
    if not level:
        raise ValueError("the item text has no item level: copy it in the game")
    weights, notes = spawn_weights(market, base), []
    affixes = sorted(((a[0], a[1], int(a[2]), a[3], a[4]) for a in rows("affix")), key=lambda a: a[4] != "roll")
    own = []
    for affix, lines, flags in identify([tuple(line) for line in rows("line")], affixes, limit, notes):
        side = affix[0] if affix else min(("Prefix", "Suffix"), key=lambda s: sum(m.side == s for m in own))
        if not affix:
            notes.append("Not recognised, taken as a %s: %s" % (side.lower(), " / ".join(lines)))
        own.append(Mod(side, affix[1] if affix else "unknown %d" % len(own), affix[2] if affix else 0, 0, tuple(lines), (), "fractured" in flags,
                       next((f for f in ("crafted", "desecrated") if f in flags), "")))
    pool = []
    for a in affixes:
        weight = weights.get("%s|%s|%d" % (a[0].lower(), template(a[3]), a[2]), 0) if a[4] == "roll" and a[2] <= level else 0
        if weight:  # the low and the high half of a tier apart: buyers ask for a least value
            for at in (0.25, 0.75):
                pool.append(Mod(a[0], a[1], a[2], weight / 2, tuple(fill(a[3], [low + (high - low) * at for low, high in ranges(a[3])]).split("\x1f")), (), False))
    if not pool:
        raise ValueError("craftofexile.com has no spawn weights that match " + base)
    extra = [(e[4], Mod(e[0], e[1], int(e[2]), 0, tuple(middle(e[3]).split("\x1f")), (), False, "crafted")) for e in rows("essence")]
    first = [(e[4], Mod(e[0], e[1], int(e[2]), 0, tuple(middle(e[3]).split("\x1f")), (), False, "crafted")) for e in rows("upgrade") if int(e[2]) <= level]
    plain = {template(a[3]): a[1] for a in affixes if a[4] == "roll"}
    hidden = [(d[4], Mod(d[0], plain.get(template(d[3].split("\x1f")[0]), d[1]), int(d[2]), 1, tuple(middle(d[3]).split("\x1f")), (), False, "desecrated"))
              for d in rows("desecrated") if int(d[2]) <= level]
    return {"kind": kind, "title": parsed["title"], "rarity": parsed["rarity"], "class": type_, "level": level, "limit": limit, "mods": own, "pool": pool,
            "essences": extra, "rising": first, "desecrated": hidden, "values": base_values(text),
            "fixed": [line for line in text.splitlines() if FIXED.search(line.strip())], "notes": notes}


class Buyers:
    """Stands in for the Judge of craft_plan: the score of a set of modifiers is what it sells for."""

    def __init__(self, item, combos, now=0.0, sells_at=sales.USUAL):
        """combos: [(Combo, price)]; now: what the item is worth as it is; sells_at: share of an asking price that is income"""
        self.item, self.combos, self.now, self.sells_at = item, combos, now, sells_at
        self.own = {id(m) for m in item["mods"]}
        self.seen = {}

    def have(self, mods):
        return features([line for m in mods for line in m.lines], self.item["values"], self.item["fixed"])

    def look(self, mods):
        """(price, combination or None, hope): hope also counts combinations that are only partly there."""
        key = frozenset(map(id, mods))
        if key not in self.seen:
            have, price, best, hope = self.have(mods), 0.0, None, 0.0
            for combo, worth in self.combos:
                parts = share(combo, have)
                hope = max(hope, worth * (sum(parts) / len(parts)) ** 3)
                if min(parts) >= 1 and worth > price:
                    price, best = worth, combo
            whole = self.own <= key if self.own else not key  # a blank item is worth its price only while it is blank
            if whole and self.now >= price:  # everything it had is still there
                price, best = self.now, None
            self.seen[key] = price, best, max(price, hope)
        return self.seen[key]

    def price(self, mods):
        return self.look(mods)[0]

    # what craft_plan.Steps asks a judge
    def total(self, mods):
        return mods

    def missing(self, mods):
        return []

    def score(self, mods):
        price, _, hope = self.look(mods)
        return price + hope / 100  # the hope only decides between equal prices


Plan = collections.namedtuple("Plan", "steps stops net cost better worse finds")


def walk(steps, start, runs):
    """[[(modifiers, cost to get there from the step before)]] for each run; a step that cannot be used costs nothing"""
    found = []
    for _ in range(runs):
        path = [(start, 0.0)]
        for step in steps:
            after = step.act(path[-1][0])
            path.append((path[-1][0], 0.0) if after is None else (after, step.cost))
        found.append(path)
    return found


def stops(paths, price, length):
    """The asking price from which to stop and sell before each step, found from the last step back. The first step has none."""
    limits = [float("inf")] * length
    ahead = [price(p[-1][0]) - p[-1][1] for p in paths]  # value of going on from before the last step
    for number in range(length - 1, 0, -1):
        rows = sorted(((price(p[number][0]), value, i) for i, (p, value) in enumerate(zip(paths, ahead))), reverse=True)
        gain = best = 0.0
        for at, (now, value, _) in enumerate(rows):
            gain += now - value
            if gain > best + 1e-9 and (at + 1 == len(rows) or rows[at + 1][0] < now):
                best, limits[number] = gain, now
        ahead = [(price(p[number][0]) if price(p[number][0]) >= limits[number] else value) - p[number][1] for p, value in zip(paths, ahead)]
    return limits


def judge(steps, buyers, start, runs):
    """The plan with its stops, which are chosen on one half of the runs and judged on the other."""
    price = lambda mods: buyers.price(mods) * buyers.sells_at
    paths = walk(steps, start, runs)
    limits, rest = stops(paths[::2], price, len(steps)), paths[1::2]
    now, profits, costs, worse, finds = price(start), [], [], 0, collections.Counter()
    for path in rest:
        cost, mods = path[1][1], path[1][0]
        for number in range(1, len(steps)):
            if price(mods) >= limits[number]:
                break
            mods, cost = path[number + 1][0], cost + path[number + 1][1]
        profits.append(price(mods) - now - cost)
        costs.append(cost)
        worse += price(mods) < now - 0.5
        combo = buyers.look(mods)[1]
        if price(mods) > now + 0.5 and combo:
            finds[combo] += 1
    count = len(rest)
    return Plan(steps, limits, sum(profits) / count, sum(costs) / count, sum(p > 0 for p in profits) / count, worse / count,
                [(combo, n / count) for combo, n in finds.most_common(4)])


def search(steps, buyers, start, most):
    """(the plan with the highest net profit, the one with the highest profit per exalted spent, the best net profit found).
    A plan is None when it does not pay; the last value is None when nothing had to be tried, because even the best paid
    combination does not bring enough more."""
    if (max((price for _, price in buyers.combos), default=0) - buyers.now) * buyers.sells_at < WORTH_IT:
        return None, None, None
    beam, tried = [((), [start] * PARTICLES, 0.0)], []
    for _ in range(LENGTH):
        grown = []
        for done, items, cost in beam:
            for step in steps:
                results = [step.act(mods) for mods in items]
                used = sum(r is not None for r in results)
                total = cost + step.cost * used / PARTICLES
                if used < PARTICLES / 10 or total > most:
                    continue
                results = [mods if r is None else r for mods, r in zip(items, results)]
                looks = [buyers.look(mods) for mods in results]
                gain = sum(price for price, _, _ in looks) / PARTICLES * buyers.sells_at - total
                hope = sum(hope for _, _, hope in looks) / PARTICLES * buyers.sells_at - total
                grown.append((done + (step,), results, total, gain, hope))
        tried += [(g[3], g[0]) for g in grown]
        beam, seen = [], set()
        for value in (3, 4):
            for g in sorted(grown, key=lambda g: -g[value])[:WIDTH]:
                names = tuple(sorted(s.name for s in g[0]))
                if names not in seen:
                    seen.add(names)
                    beam.append(g[:3])
    tried.sort(key=lambda t: -t[0])
    plans = [judge(done, buyers, start, FINAL // 5) for _, done in tried[:60]]
    good = [p for p in plans if p.net >= WORTH_IT]
    if not good:
        return None, None, max((p.net for p in plans), default=0.0)
    picked = max(good, key=lambda p: p.net), max(good, key=lambda p: p.net / max(p.cost, 1))
    # chosen because they looked best, so they are measured again on new runs
    again = [judge(p.steps, buyers, start, FINAL) for p in picked]
    return tuple(p if p.net >= WORTH_IT else None for p in again) + (max(p.net for p in again),)


GRADES = (("", 0, 0), ("Greater ", 44, 35), ("Perfect ", 70, 50))  # least modifier level of Transmutation and Augmentation, of Regal


def first_steps(item, known, most, bench):
    """(steps that make a Normal or Magic item Rare, number of modifiers it has while it is Magic). A Normal item gets both of its
    Magic modifiers in one step, and a Magic item with one modifier the second: so the number tells whether it is Rare."""
    own, steps = item["mods"], []
    full = max(2, len(own))

    def step(act, *names):
        prices = [known.get(n.lower()) for n in names]
        if None not in prices and sum(prices) <= most:
            steps.append(craft_plan.Step(", then ".join(names), sum(prices), act))

    def fill(least):
        def act(mods):
            while len(mods) < full:
                sides = [s for s in craft_plan.SIDES if all(m.side != s for m in mods)]  # one prefix and one suffix
                more = bench.add(mods, least, sides[0] if len(sides) == 1 else None)
                if len(more) == len(mods):
                    return None
                mods = more
            return mods
        return lambda mods: act(mods) if len(mods) == len(own) < full else None

    def with_essence(essence):
        fits = lambda mods: len(mods) == full and bench.room(mods, essence.side) > 0 and all(m.group != essence.group for m in mods)
        return lambda mods: mods + [essence] if fits(mods) else None
    for grade, low, high in GRADES:
        if len(own) < full:
            step(fill(low), *([grade + "Orb of Transmutation"] if item["rarity"] == "Normal" else []) + [grade + "Orb of Augmentation"])
        step(lambda mods, high=high: bench.add(mods, high) if len(mods) == full else None, grade + "Regal Orb")
    if item["rarity"] == "Normal":
        step(lambda mods: None if mods else bench.add(bench.add(bench.add(bench.add(mods)))), "Orb of Alchemy")
    for name, essence in item.get("rising", ()):
        step(with_essence(essence), name)
    return steps, full


def available(item, buyers, known, most):
    bench = Bench(item["pool"], item["limit"])
    tools = craft_plan.Steps(item, buyers, bench, known)
    steps = tools.every(most)
    if item["rarity"] == "Rare":
        return steps
    first, full = first_steps(item, known, most, bench)
    regal = [s for s in first if s.name == "Regal Orb"]
    # one step does both, because orbs for Rare items do nothing before the Regal Orb
    joined = lambda a, b: lambda mods: (lambda rare: rare and (b.act(rare) or rare))(a.act(mods))
    return first + [craft_plan.Step(a.name + ", then " + b.name, a.cost + b.cost, joined(a, b)) for a in regal for b in steps if "Exalted" in b.name] + [
        craft_plan.Step(s.name, s.cost, lambda mods, s=s: s.act(mods) if len(mods) > full else None) for s in steps]


def near(item, book):
    """The combinations of this class, the ones the item is closest to first."""
    have = features([line for m in item["mods"] for line in m.lines], item["values"], item["fixed"])
    lacks = lambda combo: sum(1 - part for part in share(combo, have)) / len(combo.needs)
    return sorted(book.combos.get(item["kind"], []), key=lacks)


def explain(plan, sells_at):
    lines = ["  net about +%.0f ex on average | spends ~%.0f ex | profit in %.0f%% of the tries | ends below today's price in %.0f%%" % (
        plan.net, plan.cost, plan.better * 100, plan.worse * 100)]
    for number, (step, stop) in enumerate(zip(plan.steps, plan.stops)):
        limit = "" if number == 0 or stop == float("inf") else " | only while it would list for less than ~%.0f ex" % (stop / sells_at)
        lines.append("  %d. %s (~%.1f ex)%s" % (number + 1, step.name, step.cost, limit))
    return lines + ["  hits: %.0f%% %s (%s)" % (chance * 100, combo.name, words(combo)) for combo, chance in plan.finds]


def report(item, market, now, source, plans, combos, missing, most, problem, income=(sales.USUAL, "a guess")):
    lines = ["%s (%s, item level %d)" % (item["title"], item["kind"], item["level"])]
    room = {side: item["limit"] - sum(m.side == side for m in item["mods"]) for side in ("Prefix", "Suffix")}
    lines.append("Free places: %d prefix, %d suffix" % (room["Prefix"], room["Suffix"]))
    lines.append("As it is: " + ("list at %s (%s)" % (show(market, now), source) if now else "NO PRICE: %s" % source))
    best, lean, most_found = plans
    keeps = lambda plan: plan.worse < 0.005
    if not best and not lean:
        lines.append("SELL AS IT IS: no known combination of this class sells for enough more." if most_found is None and now else
                     "SELL AS IT IS: no plan of up to %g ex brings %d ex or more on top (the best one: about %+.0f ex)." % (most, WORTH_IT, most_found) if now else
                     "No cheap plan found, and no price as it is: list it high and lower it day by day.")
    else:
        if not now:
            lines.append("DO NOT CRAFT YET: without a price for the item as it is, the profit below assumes that it is worth nothing. "
                         "Give price=<exalted> if you know it.")
        shown = [("BEST PLAN", best)] if best else []
        if lean and (not best or [s.name for s in lean.steps] != [s.name for s in best.steps]):
            shown.append(("CHEAPEST FOR WHAT IT BRINGS", lean))
        for title, plan in shown:
            lines += ["", title + (" (adds only, nothing can be lost)" if now and keeps(plan) else "")] + explain(plan, income[0])
    lines += ["", "Priced with: " + ("; ".join("%s %s" % (combo.name, show(market, price)) for combo, price in sorted(combos, key=lambda c: -c[1])[:8])
                                     or "no combination of this class has a price yet")]
    if missing:
        lines.append("%d combinations of %s have no price yet: call combos with this class, then this again." % (missing, item["kind"]))
    if problem:
        lines.append(problem)
    return "\n".join(lines + item["notes"] + [
        "Prices are asked, not paid: %.0f%% of them is counted as income (%s). Chances use community spawn weights. "
        "After each step copy the item and call this again; the next step depends on what came out." % (income[0] * 100, income[1])])


def own_price(market, text, given):
    """(asking price of the item as it is or 0, where it comes from, problem)"""
    if given is not None:
        return float(given), "your price", None
    try:
        price, source = price_item.estimate(market, text)
    except MarketError as error:
        return 0.0, str(error), None
    return (price, source, None) if price else (0.0, "fewer than three similar listings", None)


def value(engine, xml, market, text, most=100, given=None, refresh=4):
    item = load(engine, xml, market, text.strip())
    book, log = Book(market), Lines()
    near_first = near(item, book)
    problem = book.refresh(near_first, refresh, log)
    combos = [(c, book.price(c)) for c in near_first if book.price(c)]
    now, source, _ = own_price(market, text, given)
    have = features([line for m in item["mods"] for line in m.lines], item["values"], item["fixed"])
    match = max(((price, c) for c, price in combos if fits(c, have)), key=lambda r: r[0], default=None)
    if match and match[0] > now and given is None:
        now, source = match[0], "it has: " + match[1].name
    known = market.ninja()
    income = sales.Ledger(market).share()
    buyers = Buyers(item, combos, now, income[0])
    plans = search(available(item, buyers, known, most), buyers, item["mods"], most) if combos else (None, None, 0.0)
    return report(item, market, now, source, plans, combos, sum(book.entry(c) is None for c in near_first), most, problem, income)


def quick(engine, xml, market, book, text, now, most, sells_at):
    """(the plan that brings the most or None, why there is none), for the triage: saved combination prices only, no request."""
    parsed = parse(text)
    offers = [(c, book.price(c)) for c in book.combos.get(parsed["class"], []) if book.price(c)]
    if not offers:  # nothing to judge a result by, which is not the same as "does not pay"
        raise ValueError("no combination of %s has a price yet" % parsed["class"])
    combo, best = max(offers, key=lambda offer: offer[1])
    if (best - now) * sells_at < WORTH_IT:
        return None, "the best paid combination known (%s, %s) does not bring enough more" % (combo.name, show(market, best))
    item = load(engine, xml, market, text.strip())
    buyers = Buyers(item, offers, now, sells_at)
    plan, _, found = search(available(item, buyers, market.ninja(), most), buyers, item["mods"], most)
    return plan, None if plan else "the best plan of up to %g ex: about %+.0f ex" % (most, found or 0)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("item", help="file with the item text")
    parser.add_argument("--max-cost", type=float, default=100, help="most exalted to spend, default 100")
    parser.add_argument("--price", type=float, help="what the item lists for as it is, in exalted; default: searched")
    parser.add_argument("--refresh", type=int, default=4, help="most combination prices to ask for, default 4")
    parser.add_argument("--build", default=config.BUILD)
    args = parser.parse_args()
    with open(args.item, encoding="utf-8-sig") as file:
        text = file.read()

    def run():
        market = Market()
        market.patience = 1800
        return value(Engine(), builds.load(args.build), market, text, args.max_cost, args.price, args.refresh)
    cli.run(run)


if __name__ == "__main__":
    main()
