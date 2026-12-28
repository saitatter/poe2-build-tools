"""Uniques for find_upgrades: Path of Building knows them all, so they are measured first and only the good ones are searched for."""
import re

from poe2.core import config
from poe2.core.measure import FIELDS, after_hit, boss, gains, numbers, problems
from poe2.trade.kinds import KINDS

SEARCHED = 2  # uniques looked up on the trade site per search
CLOSE = 0.8  # variants worth this share of the best one are searched too; weaker ones are cheaper and would fill the results


def shortlist(engine, xml, name, level):
    """Every unique of the kind at a middle roll, best first, each in its best variant and slot. For speed only the first skill counts
    here; the listings are measured with all of them. [{title, base, variant, own, slot, score, damage, ehp, broken, choices}];
    choices: the modifiers of the variants about as good as the best one, best first"""
    kind = KINDS[name]
    lines = [line.split("\t") for line in engine.run("uniques.lua", xml, boss(
        config.SKILLS[0], slots=kind.slots, type=kind.item, level=level)).splitlines()]
    at = lambda line: (lambda row: dict(row, dps=[row["dps"]]))(numbers(line[-len(FIELDS):]))
    after = after_hit(engine, xml, "uniques.lua", slots=kind.slots, type=kind.item, level=level)
    hit, hit_old = {tuple(line[1:6]): at(line) for line in after[1:]}, at(after[0])
    old, best, choices = at(lines[0]), {}, {}
    for line in lines[1:]:
        _, slot, title, base, variant, own, unread = line[:7]
        new = at(line)
        dps, ehp, score = gains(new, old)
        # only the EHP that is left after a hit counts
        lasts = min(ehp, gains(hit.get(tuple(line[1:6]), new), hit_old)[1])
        ehp, score = lasts, score - config.EHP_WEIGHT * (ehp - lasts)
        row = {"title": title, "base": base, "variant": variant, "own": [m for m in own.split("\x1f") if m], "slot": slot, "score": score,
               "damage": dps[0], "ehp": ehp, "broken": problems(new, old), "unread": int(unread)}
        if len(row["own"]) == 1 and not row["broken"] and score >= 2 and ehp > -10:
            kept = choices.setdefault(title, {})
            kept[row["own"][0]] = max(score, kept.get(row["own"][0], score))
        order = lambda r: (not r["broken"], r["score"])
        if title not in best or order(row) > order(best[title]):
            best[title] = row
    for title, row in best.items():
        kept = choices.get(title, {})
        row["choices"] = [m for m in sorted(kept, key=lambda m: -kept[m]) if kept[m] >= CLOSE * max(kept.values())]
    return sorted(best.values(), key=lambda r: -r["score"])


def worth_it(rows):
    """Those that beat the worn item: first the ones that break nothing."""
    good = [r for r in rows if r["score"] >= 2 and r["ehp"] > -10]
    return sorted(good, key=lambda r: (bool(r["broken"]), -r["score"]))


def queries(market, rows, level, budget):
    """[(label, query, sort)] for the best ones that break nothing, with the modifier that makes the variant."""
    found = []
    for row in [r for r in rows if not r["broken"]][:SEARCHED]:
        several = len(row.get("choices", [])) > 1
        wanted = row["choices"] if several else row["own"][:2]
        # a roll is written as a range: its lowest value finds the modifier; a modifier that is one choice of a list has the
        # id "stat|choice", which has to be sent whole: as a value, {"option": choice}, the site accepts it and finds nothing
        ids, _ = market.filters({"class": "", "mods": [re.sub(r"\((\d+(?:\.\d+)?)-\d+(?:\.\d+)?\)", r"\1", m) for m in wanted]})
        stats = [{"id": stat} for stat, _ in ids]
        group = {"type": "count", "value": {"min": 1}, "filters": stats} if several else {"type": "and", "filters": stats}
        found.append(("unique %s%s up to %d ex" % (
            row["title"], " (any of %d good variants)" % len(stats) if several else " (%s)" % row["variant"] if stats else "", budget), {
            "status": {"option": "securable"}, "name": row["title"], "type": row["base"], "stats": [group],
            "filters": {"req_filters": {"filters": {"lvl": {"max": level}}}, "trade_filters": {"filters": {"price": {"max": budget}}}}},
            {"price": "asc"}))
    return found


def report(rows):
    if not rows:
        return ["Uniques: none beats the worn item in PoB"]
    show = lambda r: "  score %+.1f | damage %+.1f%%, EHP %+.1f%% | %s, %s%s | %s%s%s" % (
        r["score"], r["damage"], r["ehp"], r["title"], r["base"], " (%s)" % r["variant"] if r["variant"] and r["variant"] != "Current" else "", r["slot"],
        " | BREAKS: " + ", ".join(r["broken"]) if r["broken"] else "", " | PoB does not count %d of its modifiers" % r["unread"] if r["unread"] else "")
    return ["Uniques that beat the worn item in PoB (middle rolls, %s; without a price here, the search below has them):" % config.SKILLS[0]] + [show(r) for r in rows[:6]]
