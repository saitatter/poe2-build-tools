"""Uniques for find_upgrades: Path of Building knows them all, so they are measured first and only the good ones are searched for."""
import re

from poe2.core import config
from poe2.core.measure import FIELDS, after_hit, boss, gains, numbers, problems, tables
from poe2.trade.kinds import KINDS

SEARCHED = 2  # uniques looked up on the trade site per search
CLOSE = 0.8  # variants worth this share of the best one are searched too; weaker ones are cheaper and would fill the results
ALLOCATES = "enchant.stat_2954116742|"  # a jewel that allocates a passive: this and the number of the passive
ASKED = 10  # passives in one search: without a login the site refuses more than about 14


def megalomaniac(engine, xml, market):
    """The row of shortlist() for Megalomaniac, which PoB cannot rank: its passives are among a thousand, and which two (or three) a copy
    has decides everything. The notables are measured one by one and the best ones are searched for. None when none is worth it."""
    first = config.SKILLS[:1]
    base, *lines = tables(engine, xml, "notables.lua", skills=first)[0][0]
    share = lambda line, old, at: (float(line[at + 2]) / float(old[at]) - 1) * 100 if float(old[at]) else 0.0
    value = lambda damage, ehp: damage + config.EHP_WEIGHT * ehp
    rows = [(line[1], line[2], share(line, base, 1), share(line, base, 2)) for line in lines if market.has_stat(ALLOCATES + line[1])]
    top = sorted(rows, key=lambda r: -value(*r[2:]))[:3 * ASKED]
    if not top:
        return None
    hit_base, *hit = after_hit(engine, xml, "notables.lua", only=",".join(r[0] for r in top))
    lasts = {line[1]: share(line, hit_base, 2) for line in hit}  # only the EHP that is left after a hit counts
    top = sorted(((value(damage, min(ehp, lasts[number])), number, name, damage, min(ehp, lasts[number])) for number, name, damage, ehp in top), reverse=True)
    score, _, name, damage, ehp = top[0]
    good = [row for row in top if row[0] >= max(2, score / 2)][:ASKED]
    return good and {"title": "Megalomaniac", "base": "Diamond", "variant": "Allocates " + name, "own": [], "slot": "a jewel socket", "score": score,
                     "damage": damage, "ehp": ehp, "broken": [], "unread": 0, "stats": [ALLOCATES + number for _, number, _, _, _ in good],
                     "choices": ["Allocates " + row[2] for row in good]} or None


def with_megalomaniac(rows, engine, xml, market):
    """rows from shortlist() with the passives of Megalomaniac looked at one by one; unchanged when it is not among them (worn)."""
    if not any(r["title"] == "Megalomaniac" for r in rows):
        return rows
    better = megalomaniac(engine, xml, market)
    return sorted([r for r in rows if r["title"] != "Megalomaniac"] + ([better] if better else []), key=lambda r: -r["score"])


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
        stats = [{"id": stat} for stat in row.get("stats") or [i for i, _ in ids]]
        several = several or bool(row.get("stats"))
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
