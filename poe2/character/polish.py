"""What can be raised on the things already worn: gem levels, quality, runeforged bases and catalysts, with what each costs.

Usage: python -m poe2.character.polish [--conditions FLAG,FLAG] [--build NAME]
"""
import argparse, re, urllib.request

from poe2.core import builds, cli, config
from poe2.core.measure import FIELDS, cautions, combined, gains, legend, problems, tables
from poe2.core.pob_engine import Engine
from poe2.trade.market import Market, MarketError


SITE = "https://poe2db.tw/us/Verisium"  # the only place that lists the costs; one page, read once a week


def _download():
    request = urllib.request.Request(SITE, headers={"User-Agent": "poe2-price-helper"})
    try:
        with urllib.request.urlopen(request, timeout=30) as response:
            costs = forge_costs(response.read().decode("utf-8", "replace"))
    except OSError as error:
        raise MarketError("no Verisium costs from poe2db.tw: %s" % error) from error
    if not costs:  # an empty answer must not be kept for a week
        raise MarketError("the Verisium page of poe2db.tw has changed")
    return costs


def forge_costs(page):
    """{name of the new base: Verisium}"""
    text = re.sub(r"\s+", " ", re.sub(r"<[^>]*>", " ", page))
    # "Runeforging: Adorned Coat , Verisium 400" stands under Runeforged Adorned Coat
    costs = {"Runeforged " + base.strip(): int(cost) for base, cost in re.findall(r"Runeforging: ([^,:]{3,40}), Verisium (\d+)", text)}
    return {name: cost for name, cost in costs.items() if name in text}


def verisium(market):
    try:
        return market.cached("runeforging costs", 24 * 7, _download)
    except MarketError:
        return {}


def _price(line, known, costs):
    """(exalted or None if the price is not known, how it is done). Quality and catalysts are counted at 1% each: the most they can take."""
    kind = line[0]
    if kind == "gem":
        name = "Uncut %s Gem (Level %s)" % (line[4].capitalize(), line[5])
        return known.get(name.lower()), "%s, from level %s" % (name, line[3])
    if kind == "quality":
        orb = "Blacksmith's Whetstone" if line[1].startswith("Weapon") else "Armourer's Scrap"
        count = 20 - int(line[3])
        return known[orb.lower()] * count if orb.lower() in known else None, "up to %d x %s, from %s%% quality" % (count, orb, line[3])
    if kind == "catalyst":
        orb, count = line[4] + " Catalyst", 20 - int(line[3])
        return known[orb.lower()] * count if orb.lower() in known else None, "up to %d x %s; replaces another catalyst's quality" % (count, orb)
    cost = costs.get(line[3])
    return 0, "runeforging for %s: keeps modifiers and sockets" % ("%d Verisium" % cost if cost else "Verisium (see the anvil)")


def rank(engine, xml, known, conditions="", costs=None):
    """[row]: kind, name, damage % (average of the skills), ehp %, score, price (None = unknown), how, step for together.lua, warnings."""
    found = tables(engine, xml, "polish.lua", conditions)[0]
    size, rows = len(FIELDS), []
    old = combined([lines[0] for lines in found], len(found[0][0]) - size)
    for at, line in enumerate(found[0][1:], 1):
        new = combined([lines[at] for lines in found], len(line) - size)
        dps, ehp, score = gains(new, old)
        kind = line[0]
        if kind == "gem":
            name, step = "%s to level %s" % (line[2], line[5]), ("level", line[2], line[5])
        elif kind == "quality":
            name, step = "%s to 20%% quality" % line[2], ("gear quality", line[1], "")
        elif kind == "runeforge":
            name, step = line[3], ("runeforge", line[1], line[4])
        else:
            name, step = "%s Catalysts on %s" % (line[4], line[2]), ("catalyst", line[1], line[4])
        price, how = _price(line, known, costs or {})
        rows.append({"kind": kind, "name": name, "place": "%s %s" % (kind, line[2] if kind == "gem" else line[1]), "score": score,
                     "damage": sum(dps) / len(dps), "ehp": ehp, "price": price, "how": how if kind == "gem" else "%s: %s" % (line[1], how),
                     "step": step, "broken": problems(new, old), "cautions": cautions(new, old), "cost": ("%s Verisium" % (costs or {}).get(line[3], "")).strip() if kind == "runeforge" else ""})
    return rows


def best(rows):
    """One row per gem and per item and kind of change: the most valuable after its price (60 ex count as a point)."""
    chosen = {}
    for row in rows:
        if row["price"] is not None and not row["broken"] and row["score"] > 0.3:
            net = lambda r: r["score"] - r["price"] / 60
            if row["place"] not in chosen or net(row) > net(chosen[row["place"]]):
                chosen[row["place"]] = row
    return sorted(chosen.values(), key=lambda r: -r["score"])


def silent(rows):
    """Gems whose next level changes nothing in PoB: {name: how}."""
    seen = {}
    for row in rows:
        if row["kind"] == "gem" and abs(row["damage"]) + abs(row["ehp"]) < 0.05:
            seen.setdefault(row["step"][1], row)
    return seen


def report(rows, conditions=""):
    price = lambda r: r["cost"] or ("price unknown" if r["price"] is None else "~%.0f ex" % r["price"])
    lines = ["What can be raised on the worn things, each measured alone:"]
    for row in best(rows):
        lines.append("  %+5.1f | damage %+.1f%%, EHP %+.1f%% | %s | %s | %s" % (row["score"], row["damage"], row["ehp"], price(row), row["name"], row["how"]))
        lines += ["         CAREFUL: " + text for text in row["cautions"]]
    lines += ["  nothing"] if len(lines) == 1 else []
    lost = [r for r in rows if r["price"] is None and not r["broken"] and r["score"] >= 1]
    lines += ["No price known: %+.1f %s" % (r["score"], r["name"]) for r in lost]
    quiet = silent(rows)
    if quiet:
        lines += ["No gain for the skills in config.json, but a level still helps the gem itself:"]
        lines += ["  %s | %s | %s" % (r["name"], price(r), r["how"]) for r in quiet.values()]
    if any(r["kind"] == "runeforge" for r in rows):
        lines.append("Runeforging trades some defence for Runic Ward; Verisium costs are from poe2db.tw; the anvil shows the real one.")
    return "\n".join(lines + [legend(conditions, "", 0)])


def value(engine, xml, market, conditions=""):
    try:
        known, note = market.ninja(), ""
    except MarketError as error:
        known, note = {}, "\nNo prices: %s" % error
    return report(rank(engine, xml, known, conditions, verisium(market)), conditions) + note


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--conditions", default="", help="PoB config flags, comma separated")
    parser.add_argument("--build", default=config.BUILD)
    args = parser.parse_args()
    cli.run(lambda: value(Engine(), builds.load(args.build), Market(), args.conditions))


if __name__ == "__main__":
    main()
