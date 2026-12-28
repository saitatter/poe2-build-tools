"""Items compared the way they would end up: with quality, catalysts, the best augments, an instilled notable and runeforging, whatever pays for
itself. The worn item gets the same, or an upgrade would look bigger than it is. What only may happen (a bone, the Reforging Bench) is given as odds."""
import re

from poe2.core import config
from poe2.core.measure import boss, cautions, gains, measure, problems, text_file
from poe2.trade.listings import drawbacks, item_link, pob_text
from poe2.trade.market import MarketError

POINT = 60     # exalted that one point of score is worth, as in what_next
MOST = 10      # listings that are finished per slot
SPEND = 200    # exalted at most for finishing one item, unless the item costs more
NOTABLES = 6   # instilled notables tried on each amulet


def promising(results, owners, slot, limit=MOST):
    """Indexes of the listings to finish: the best as they are, with a lost resistance or attribute counted lightly, because an augment may bring
    it back; half of the places go to what is good for its price."""
    old, seen = results[0, slot], {}
    for (index, place), new in results.items():
        if index and place == slot:
            entry, price, runes = owners[index - 1]
            lost = sum(max(0, old[r] - new[r]) for r in ("fire", "cold", "lightning")) + max(0, new["short"] - old["short"])
            if not runes and not drawbacks(entry["item"]):
                seen[index] = gains(new, old)[2] - 0.2 * lost, price
    best = sorted(seen, key=lambda i: -seen[i][0])
    value = sorted(seen, key=lambda i: -(seen[i][0] - seen[i][1] / POINT))
    chosen = best[:limit - limit // 2]
    chosen += [i for i in value if i not in chosen][:limit - len(chosen)]
    return chosen


def notables(engine, xml, known):
    """{notable: exalted}: the ones that give most on this build after their price, and the one worn now."""
    from poe2.character import instills
    worn, rows = instills.rank(engine, xml, known=known, most=SPEND)
    priced = [(sum(r["damage"]) / len(r["damage"]) + config.EHP_WEIGHT * r["ehp"] - instills.cost(r["recipe"], known) / POINT, r["name"], instills.cost(r["recipe"], known))
              for r in rows if instills.cost(r["recipe"], known) is not None and r["short"] <= 0]
    best = sorted(priced, reverse=True)[:NOTABLES]
    return {name: price for _, name, price in best + [p for p in priced if p[1] == worn]}


def finished(engine, xml, slot, texts, known, spend=SPEND, wanted=None):
    """{number: {"spent", "done", "text"}} of the texts in one slot; 0 is the worn item."""
    names = lambda prices: "\n".join("%s\t%.4f" % pair for pair in prices.items())
    asked = {"slot": slot, "most": spend, "point": POINT, "weight": config.EHP_WEIGHT}
    with text_file(texts) as items, text_file([names(known)]) as prices, text_file([names(wanted or {})]) as extra:
        lines = engine.run("finish.lua", xml, boss(config.SKILLS[0], items=items, prices=prices, notables=extra, **asked)).splitlines()
    found = {}
    for line in lines:
        kind, number, spent, done, text = line.split("\t", 4)
        if kind == "final":
            found[int(number)] = {"spent": float(spent), "done": [d for d in done.split("; ") if d], "text": text.replace("\x1f", "\n")}
    return found


def odds(engine, xml, market, known, slot, texts):
    """[text or None] per item: what a bone or the bench may still do to it."""
    from poe2.crafting import craft_plan, crafting, worn
    with text_file(texts) as path:
        plain = dict(re.findall(r"=====(.+?)\n(.*?)(?=\n=====|\Z)", engine.run("worn.lua", xml, {"items": path}), re.S))
    found = []
    for number in range(1, len(texts) + 1):
        text = plain.get(str(number), "")
        if not text or text.rstrip().endswith("Corrupted"):
            found.append(None)
            continue
        try:
            item = crafting.study(engine, xml, market, text, slot, "", "")
        except (ValueError, StopIteration, MarketError):
            found.append(None)
            continue
        tools = craft_plan.Steps(item, crafting.Judge(item["worn"], item["start"], 0, item["shield"]), crafting.Bench(item["pool"], item["limit"]), known)
        good = [r for r in worn.judge(slot, tools, known) if worn.worthwhile(r)]
        found.append("; ".join("%s %s: better %.0f%%, worse %.0f%%, average %+.1f, %s" % (
            r["way"], r["takes"], r["better"] * 100, r["worse"] * 100, r["mean"], "price unknown" if r["price"] is None else "~%.0f ex" % r["price"]) for r in good) or None)
    return found


def compare(engine, xml, slot, results, owners, known, budget, wanted=None):
    """(row of the worn item, [row]) best first; row: score against the finished worn item, plain (the score as it is sold), total price..."""
    chosen = promising(results, owners, slot)
    done = finished(engine, xml, slot, [pob_text(owners[i - 1][0]["item"], named=True) for i in chosen], known, max(SPEND, budget / 5), wanted)
    if 0 not in done:
        return None, []
    order = sorted(done)
    measured, _ = measure(engine, xml, [done[n]["text"] for n in order], slot)
    old, start = results[0, slot], measured.get((1, slot))
    if not start:
        return None, []
    rows = []
    for at, number in enumerate(order[1:], 2):
        new = measured.get((at, slot))
        if new:
            index = chosen[number - 1]
            entry, price, _ = owners[index - 1]
            dps, ehp, score = gains(new, start)
            rows.append(dict(done[number], entry=entry, price=price, total=price + done[number]["spent"], dps=dps, ehp=ehp, score=score,
                             plain=gains(results[index, slot], old)[2], broken=problems(new, old), cautions=cautions(new, start)))
    dps, ehp, score = gains(start, old)
    return dict(done[0], dps=dps, ehp=ehp, score=score), sorted(rows, key=lambda r: (bool(r["broken"]), -(r["score"] - r["total"] / POINT)))


def pick(rows, budget, most=4):
    """What to show: whole items within the budget that beat the finished worn one, best after the price, then the strongest at any price in it."""
    fits = [r for r in rows if not r["broken"] and r["total"] <= budget and r["score"] >= 1]
    shown = fits[:most - 1]
    strongest = max(fits, key=lambda r: r["score"], default=None)
    return shown + [strongest] if strongest and strongest not in shown else shown


def nearly(rows, budget, most=2):
    """Items that lose a requirement and are still clearly better than everything offered: often a few attribute points on the tree repair them."""
    best = max([r["score"] for r in rows if not r["broken"] and r["total"] <= budget], default=0)
    found = [r for r in rows if r["broken"] and r["total"] <= budget and r["score"] >= max(0, best) + 2]
    return sorted(found, key=lambda r: -r["score"])[:most]


def repairs(market, rows):
    """Report lines for the rows of nearly()."""
    lines = ["Better, but something has to be repaired first (fix_requirements shows which attribute points of the tree can change):"] if rows else []
    for row in rows:
        item = row["entry"]["item"]
        lines += ["  %+.1f against the finished worn item | ~%.0f ex in total | %s, %s | %s" % (
            row["score"], row["total"], item.get("name") or "-", item["typeLine"], ", ".join(row["broken"])),
            "      do: " + ("; ".join(row["done"]) or "nothing"), "      " + item_link(market, row["entry"])]
    return lines


def report(engine, xml, market, slot, results, owners, known, budget, wanted=None, chances=2):
    mine, rows = compare(engine, xml, slot, results, owners, known, budget, wanted)
    if not mine:
        return []
    damage = lambda row: ", ".join("%s %+.1f%%" % pair for pair in zip(config.SKILLS, row["dps"]))
    lines = ["\n#### %s IN FINAL FORM: every item with the sure improvements that pay for themselves, the worn one too" % slot,
             "Worn item finished: score %+.1f for ~%.0f ex (%s)" % (mine["score"], mine["spent"], "; ".join(mine["done"]) or "nothing left to do")]
    shown, almost = pick(rows, budget), repairs(market, nearly(rows, budget))
    if not shown:
        best = next((r for r in rows if not r["broken"]), None)
        return lines + ["Nothing that can be worn at once beats it within %.0f ex%s%s" % (
            budget, " (closest %+.1f)" % best["score"] if best else "", "." if almost else ": improve the worn item instead.")] + almost
    more = odds(engine, xml, market, known, slot, [r["text"] for r in shown[:chances]])
    for number, row in enumerate(shown):
        item = row["entry"]["item"]
        lines.append("  %+.1f against the finished worn item (as sold %+.1f) | %s, EHP %+.1f%% | ~%.0f ex + ~%.0f ex = ~%.0f ex | %s, %s" % (
            row["score"], row["plain"], damage(row), row["ehp"], row["price"], row["spent"], row["total"], item.get("name") or "-", item["typeLine"]))
        lines.append("      do: " + ("; ".join(row["done"]) or "nothing"))
        lines += ["      CAREFUL: " + text for text in row["cautions"]]
        if number < len(more) and more[number]:
            lines.append("      may also help (a gamble, not counted): " + more[number])
        lines.append("      " + item_link(market, row["entry"]))
    return lines + almost
