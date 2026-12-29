"""Runes, soul cores and idols for a worn item, measured in PoB and priced.

Usage: python -m poe2.character.augments SLOT [--max-price EXALTED] [--conditions FLAG,FLAG] [--build NAME]
SLOT: weapon, helmet, body, gloves, boots. An empty socket is filled; without one, each augment is replaced in turn.
"""
import argparse, re

from poe2.core import builds, cli, config
from poe2.trade.market import Market, MarketError
from poe2.core.measure import combined, gains, legend, problems, tables
from poe2.core.pob_engine import Engine

SLOTS = {"weapon": "Weapon 1", "helmet": "Helmet", "body": "Body Armour", "gloves": "Gloves", "boots": "Boots"}

EXTRA = " (gives an extra arrow, which PoB counts as nothing: keep it unless the gain is large)"


def rank(engine, xml, slot, conditions=""):
    """([augments in the sockets], [row]); row: socket, name, effect, unread, dps [%], ehp %, score, broken."""
    found = tables(engine, xml, "augments.lua", conditions, slot=SLOTS[slot])[0]
    sockets = [line[2] + (EXTRA if re.search("additional (Arrow|Projectile)", line[3]) else "") for line in found[0] if line[0] == "socket"]
    keyed = [{tuple(line[1:3]): line for line in lines if line[0] == "augment"} for lines in found]
    bases = [next(line for line in lines if line[0] == "base") for lines in found]
    old, rows = combined(bases, 1), []
    for key, line in keyed[0].items():
        new = combined([k[key] for k in keyed], 5)
        dps, ehp, score = gains(new, old)
        rows.append({"socket": int(key[0]), "name": key[1], "effect": line[3], "unread": line[4], "dps": dps, "ehp": ehp,
                     "score": score, "broken": problems(new, old)})
    return sockets, rows


POINT = 60  # exalted that one point of score is worth, as in what_next


def best_value(rows, price):
    """The row that gives most after its price; None when nothing priced and unbroken is better than what is there."""
    fits = [r for r in rows if not r["broken"] and price(r) is not None]
    best = max(fits, key=lambda r: (r["score"] - price(r) / POINT, r["name"]), default=None)
    return best if best and best["score"] - price(best) / POINT > 0 else None


def report(slot, sockets, rows, known, conditions="", max_price=None, most=10, owned=()):
    have = {name.lower() for name in owned}
    unknown = sorted(have - {r["name"].lower() for r in rows} - {s.split(" (gives")[0].lower() for s in sockets})
    price = lambda row: 0.0 if row["name"].lower() in have else known.get(row["name"].lower())
    affordable = [r for r in rows if not max_price or (price(r) is not None and price(r) <= max_price)]

    def show(row):
        return "  %+5.1f | damage %s, EHP %+.1f%% | %s | %s | %s%s" % (
            row["score"], " / ".join("%+.1f%%" % d for d in row["dps"]), row["ehp"],
            "owned" if row["name"].lower() in have else "price unknown" if price(row) is None else "~%.0f ex" % price(row), row["name"], row["effect"],
            " | BREAKS: " + ", ".join(row["broken"]) if row["broken"] else "")
    lines = ["%s sockets: %s" % (SLOTS[slot], ", ".join("EMPTY" if s == "None" else s for s in sockets))]
    for socket in sorted({r["socket"] for r in rows}):
        here = [r for r in affordable if r["socket"] == socket]
        now = sockets[socket - 1]
        lines.append("In the empty socket:" if now == "None" else "In place of %s (change against now):" % now)
        good = sorted((r for r in here if not r["broken"]), key=lambda r: (-r["score"], r["name"]))[:most]
        lines += [show(r) for r in good] or ["  nothing in this price range"]
        worth = best_value(here, price)
        lines.append("  BEST FOR ITS PRICE: " + ("keep the extra arrow, unless only one target matters" if EXTRA in now else
                                                show(worth).strip() if worth else "keep what is there"))
        mine = [r for r in here if r["name"].lower() in have and r not in good]
        lines += ["  Owned, not among the best:"] + [show(r) for r in sorted(mine, key=lambda r: -r["score"])] if mine else []
        strong = sorted((r for r in here if r["broken"] and r["score"] > 1), key=lambda r: (-r["score"], r["name"]))[:3]
        lines += [show(r) for r in strong]
    silent = sorted({r["name"]: r for r in affordable if r["unread"] and abs(r["score"]) < 0.1 and price(r) is not None}.values(),
                    key=lambda r: price(r))[:15]
    if silent:
        lines += ["PoB does not calculate these; judge the text:"] + ["  ~%.0f ex | %s | %s" % (price(r), r["name"], r["effect"]) for r in silent]
    lines += ["Do not fit this item or are worn already: " + ", ".join(unknown)] if unknown else []
    lines += ["Damage is per skill: %s." % ", ".join(config.SKILLS),
              "An augment is lost when another one is put in its socket. Mana is not part of the score.",
              "Each line changes one socket only: the gains of two lines do not add up, and one augment may not go in twice.", legend(conditions, "", 0)]
    return "\n".join(lines)


def value(engine, xml, market, slot, conditions="", max_price=None, owned=()):
    if slot not in SLOTS:
        raise ValueError("unknown slot %s: use one of %s" % (slot, ", ".join(SLOTS)))
    sockets, rows = rank(engine, xml, slot, conditions)
    try:
        known, problem = market.ninja(), ""
    except MarketError as error:
        known, problem = {}, "\nNo prices: %s" % error
    return report(slot, sockets, rows, known, conditions, max_price, owned=owned) + problem


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("slot", choices=list(SLOTS))
    parser.add_argument("--build", default=config.BUILD)
    parser.add_argument("--max-price", type=float, help="exalted")
    parser.add_argument("--conditions", default="", help="PoB config flags, comma separated")
    args = parser.parse_args()
    cli.run(lambda: value(Engine(), builds.load(args.build), Market(), args.slot, args.conditions, args.max_price))


if __name__ == "__main__":
    main()
