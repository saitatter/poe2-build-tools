"""Every notable that can be instilled on the worn amulet, measured in PoB and priced.

Usage: python -m poe2.character.instills [--max-price EXALTED] [--conditions FLAG,FLAG] [--sometimes FLAG] [--uptime 0.3] [--build NAME]
"""
import argparse

from poe2.core import builds, cli, config
from poe2.trade.market import Market, MarketError
from poe2.core.measure import UPTIME, after_hit, average, breakeven, change, lasting, legend, percent, states, tables, unless_hit
from poe2.core.pob_engine import Engine

# the name in a recipe -> the item (poe.ninja and the currency exchange)
EMOTIONS = {"Ire": "Diluted Liquid Ire", "Guilt": "Diluted Liquid Guilt", "Greed": "Diluted Liquid Greed",
            "Paranoia": "Liquid Paranoia", "Envy": "Liquid Envy", "Disgust": "Liquid Disgust", "Despair": "Liquid Despair",
            "Fear": "Concentrated Liquid Fear", "Suffering": "Concentrated Liquid Suffering",
            "Isolation": "Concentrated Liquid Isolation", "Melancholy": "Potent Liquid Melancholy",
            "Ferocity": "Potent Liquid Ferocity", "Contempt": "Potent Liquid Contempt"}


def cost(recipe, known):
    """Exalted for the emotions of a recipe, or None if one has no price."""
    values = [known.get(EMOTIONS.get(name, name).lower()) for name in recipe]
    return None if None in values else sum(values)


def rank(engine, xml, conditions="", sometimes="", known=None, most=None):
    """known, most: prices, to leave out what costs more than most exalted (except what is worn).
    (name of the worn notable, [row]); row: name, damage per state, ehp, short, recipe, effect."""
    steps, parts, bases = states(conditions, sometimes), [], []
    only, worn, first = None, "", None
    limit = {}
    if known and most:
        limit = {"most": most, "prices": ",".join("%s=%r" % (short, known[item.lower()]) for short, item in EMOTIONS.items() if item.lower() in known)}
    # the state with every condition comes first: what does nothing there does nothing in the other one, nor for other skills
    for state in reversed(steps):
        parts.insert(0, [])
        bases.insert(0, [])
        for skill in config.SKILLS:
            lines = tables(engine, xml, "instills.lua", state, skills=[skill], only=only, **limit)[0][0]
            worn, base = lines[0][1], lines[1]
            parts[0].append({line[1]: line for line in lines if line[0] == "node"})
            bases[0].append(float(base[1]))
            if first is None:
                first, pool = base, float(base[2])
                names = [name for name, line in parts[0][0].items() if name == worn or abs(float(line[3]) / pool - 1) > 0.001
                         or (bases[0][0] and abs(float(line[2]) / bases[0][0] - 1) > 0.001)]
                only = "|".join(names) or "none"
    after = after_hit(engine, xml, "instills.lua", conditions, only=only, **limit)
    hit, hit_pool = {line[1]: float(line[3]) for line in after if line[0] == "node"}, float(after[1][2])
    rows = []
    for name in names:
        line = parts[0][0][name]
        rows.append({"name": name, "damage": change([[float(s[name][2]) for s in state] for state in parts], bases),
                     **lasting((float(line[3]) / pool - 1) * 100, (hit[name] / hit_pool - 1) * 100), "short": int(line[4]) - int(first[3]),
                     "recipe": line[6].split("+"), "effect": line[7]})
    return worn, rows


def report(worn, rows, known, conditions="", sometimes="", uptime=UPTIME, max_price=None):
    score = lambda r: average(r["damage"], uptime) + config.EHP_WEIGHT * r["ehp"]
    now = next((r for r in rows if r["name"] == worn), None)
    old = now["damage"] if now else [0.0] * (2 if sometimes else 1)

    def show(row):
        price = cost(row["recipe"], known)
        text = "  %5.1f | damage %s, EHP %+.1f%% | %s | %s | %s | %s" % (
            score(row), percent(row["damage"]), row["ehp"], "price unknown" if price is None else "~%.0f ex" % price,
            row["name"], ", ".join(EMOTIONS.get(r, r) for r in row["recipe"]), row["effect"]) + unless_hit(row)
        if row is not now and sometimes:
            text += " | more damage than the worn one: " + breakeven(row["damage"], old)
        return text + ("; %d attribute points short" % row["short"] if row["short"] > 0 else "")
    lines = ["Worn: " + (worn or "nothing instilled"), "Numbers are against the same amulet with nothing instilled."]
    if now:
        lines.append(show(now))
    others = sorted((r for r in rows if r is not now and score(r) > 0.3), key=lambda r: (-score(r), r["name"]))
    shown = set()
    limits = [l for l in config.BUDGETS if not max_price or l < max_price] + [max_price or float("inf")]
    for limit in limits:
        fits = [r for r in others if (cost(r["recipe"], known) or 0) <= limit and r["name"] not in shown
                and (cost(r["recipe"], known) is not None or limit == limits[-1])][:6]
        lines.append("Best up to %.0f ex:" % limit if limit != float("inf") else "Best at any price:")
        lines += [show(r) for r in fits] or ["  nothing better than the ones above"]
        shown |= {r["name"] for r in fits}
    lines += ["Emotions go in the order shown. They are used up, and the notable now on the amulet is replaced.",
              "Notables PoB cannot calculate are not listed.", legend(conditions, sometimes, uptime)]
    return "\n".join(lines)


def value(engine, xml, market, conditions="", sometimes="", uptime=UPTIME, max_price=None):
    try:
        known, problem = market.ninja(), ""
    except MarketError as error:
        known, problem = {}, "\nNo prices: %s" % error
    worn, rows = rank(engine, xml, conditions, sometimes, known, max_price)
    return report(worn, rows, known, conditions, sometimes, uptime, max_price) + problem


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--build", default=config.BUILD)
    parser.add_argument("--max-price", type=float, help="exalted")
    parser.add_argument("--conditions", default="", help="PoB config flags that are always on, comma separated")
    parser.add_argument("--sometimes", default="", help="PoB config flags that hold part of the time")
    parser.add_argument("--uptime", type=float, default=UPTIME, help="how much of the time, 0-1")
    args = parser.parse_args()
    cli.run(lambda: value(Engine(), builds.load(args.build), Market(), args.conditions, args.sometimes, args.uptime, args.max_price))


if __name__ == "__main__":
    main()
