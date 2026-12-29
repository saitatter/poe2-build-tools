"""Everything that can be improved now in one list: passives, jewel sockets nearby, the instilled notable, runes, gem levels, quality,
runeforging, catalysts, bones and reforging on the worn items, and the upgrades found by the
last searches. The best ones that fit the budget are then measured together.

Usage: python -m poe2.character.what_next [--budget EXALTED] [--conditions FLAG,FLAG] [--sometimes FLAG] [--uptime 0.3] [--build NAME]
It makes no trade search: run find_upgrades for the slots first, their results count for a day.
"""
import argparse, concurrent.futures, json, os, subprocess, sys, time

from poe2.character import augments, gems, instills, passives, polish, sockets
from poe2.core import program, builds, cli, config
from poe2.core.measure import UPTIME, after_hit, average, change, combined, gains, legend, percent, problems, tables, text_file, unless_hit
from poe2.core.pob_engine import Engine
from poe2.crafting import worn
from poe2.trade import report as pages
from poe2.trade.market import Market, MarketError

PARTS = ("polish", "passives", "sockets", "instill", "gems", "weapon", "gloves", "helmet", "body", "boots",  # the slots are for runes
         "crafts 0", "crafts 1", "crafts 2")  # the worn items in three shares, because each one takes seconds
FOUND_FOR = 24 * 3600  # seconds a found upgrade is still worth naming


def _passives(engine, xml, known, budget, asked):
    tree = passives.Tree(engine, xml, 5, asked["conditions"], asked["sometimes"], asked["uptime"])
    found = passives.best_swaps(tree)
    toughest = sorted(found[4:], key=lambda f: -f[3]["ehp"])[:1]  # the best four are often all damage
    return [{"kind": "passives", "name": new["name"], "score": tree.score(row), "damage": average(row["damage"], asked["uptime"]),
             "ehp": row["ehp"], "price": 0, "how": "refund " + " and ".join(r["name"] for r in removed),
             "calm": row["calm"], "step": ("passives", ",".join(sorted(new["ids"])), ",".join(sorted(ids)))}
            for new, removed, ids, row in found[:4] + [f for f in toughest if f[3]["ehp"] > max(b[3]["ehp"] for b in found[:4])]]


def _instill(engine, xml, known, budget, asked):
    worn, rows = instills.rank(engine, xml, asked["conditions"], asked["sometimes"], known, budget)
    score = lambda r: average(r["damage"], asked["uptime"]) + config.EHP_WEIGHT * r["ehp"]
    now = next((r for r in rows if r["name"] == worn), None)
    old = (score(now), average(now["damage"], asked["uptime"]), now["ehp"]) if now else (0.0, 0.0, 0.0)
    found = []
    for row in rows:
        price = instills.cost(row["recipe"], known)
        if row is not now and price is not None and price <= budget and row["short"] <= 0:
            found.append({"kind": "instill", "name": row["name"], "score": score(row) - old[0],
                          "damage": average(row["damage"], asked["uptime"]) - old[1], "ehp": row["ehp"] - old[2], "calm": row["calm"] - old[2], "price": price,
                          "how": "%s on the amulet, in place of %s" % (", ".join(instills.EMOTIONS.get(r, r) for r in row["recipe"]),
                                                                       worn or "nothing"), "step": ("instill", row["name"], "")})
    return sorted(found, key=lambda r: -r["score"])[:4]


def _augments(engine, xml, known, budget, asked, slots):
    found = []
    for slot in slots:
        try:
            filled, rows = augments.rank(engine, xml, slot, asked["conditions"])
        except Exception as error:  # an empty slot or an item without sockets
            if "socket" in str(error) or "nothing is worn" in str(error):
                continue
            raise
        for socket in sorted({r["socket"] for r in rows if augments.EXTRA not in filled[r["socket"] - 1]}):
            fits = [r for r in rows if r["socket"] == socket and not r["broken"] and known.get(r["name"].lower(), budget + 1) <= budget]
            best = augments.best_value(fits, lambda r: known[r["name"].lower()])
            for row in [best] if best else []:
                found.append({"kind": "augment", "name": row["name"], "score": row["score"], "damage": sum(row["dps"]) / len(row["dps"]),
                              "ehp": row["ehp"], "price": known[row["name"].lower()], "how": "%s socket %d, in place of %s" % (
                                  augments.SLOTS[slot], socket, filled[socket - 1]),
                              "step": ("augment", augments.SLOTS[slot], "%d %s" % (socket, row["name"]))})
    return found


def _gems(engine, xml, known, budget, asked):
    prism = known.get("gemcutter's prism", 0)
    return [{"kind": "quality", "name": row["gem"] + " to 20% quality", "score": row["damage"] + config.EHP_WEIGHT * row["ehp"],
             "damage": row["damage"], "ehp": row["ehp"], "price": gems.prisms(row) * prism,
             "how": "%d Gemcutter's Prisms" % gems.prisms(row), "step": ("quality", row["gem"], "")}
            for row in gems.rank(engine, xml, asked["conditions"])]


def _polish(engine, xml, known, budget, asked):
    rows = [r for r in polish.rank(engine, xml, known, asked["conditions"], polish.verisium(pages.Market())) if r["price"] is not None and r["price"] <= budget]
    return [dict(r, how="; ".join([r["how"]] + ["CAREFUL: " + c for c in r["cautions"]])) for r in polish.best(rows)]


def _sockets(engine, xml, known, budget, asked):
    return [sockets.offer(row) for row in sockets.rank(engine, xml, asked["conditions"], asked["sometimes"], asked["uptime"])[:3]]


def _crafts(engine, xml, known, budget, share):
    rows, notes = worn.rank(engine, xml, Market(), known, None, (share, 3))
    return [r for r in rows if (r["price"] or 0) <= budget] + [{"kind": "craft note", "text": n} for n in notes]


def part(name, engine, xml, known, budget, asked):
    if name.startswith("crafts"):
        return _crafts(engine, xml, known, budget, int(name.split()[1]))
    run = {"passives": _passives, "instill": _instill, "gems": _gems, "polish": _polish, "sockets": _sockets}.get(name)
    rows = run(engine, xml, known, budget, asked) if run else _augments(engine, xml, known, budget, asked, (name,))
    return [r for r in rows if r["score"] > 0.3]


def parts(path, known, budget, asked):
    """Every part in its own process, because each needs an engine of its own; a few at a time, on a third of the processors."""
    job = json.dumps({"path": path, "known": known, "budget": budget, "asked": asked})

    def one(name):
        done = subprocess.run(program.command("poe2.character.what_next", "--part", name), input=job, capture_output=True,
                              encoding="utf-8", cwd=config.ROOT, timeout=600)
        if done.returncode:
            raise ValueError("%s: %s" % (name, (done.stderr or done.stdout).strip().split("\n")[-1]))
        return json.loads(done.stdout)
    with concurrent.futures.ThreadPoolExecutor(max(2, min(len(PARTS), (os.cpu_count() or 2) // 3))) as pool:
        return [row for rows in pool.map(one, PARTS) for row in rows]


def listed(name, budget, now=None, xml=None):
    """The upgrades of the last searches for this build that the budget allows. xml: the build, to leave out what was measured
    against an item that is no longer in it."""
    found = []
    for slot, kept in pages.Market._load(pages.ROWS).items():
        if (now or time.time()) - kept["time"] > FOUND_FOR or name not in (kept["build"], "working"):
            continue
        for row in kept["rows"]:
            # what it was compared with is gone, or the item itself (or the same unique, usually limited to one) is worn by now
            replaced = xml is not None and (row["old"].split(",")[0].encode("utf-8") not in xml or row["name"].encode("utf-8") in xml)
            if not row["broken"] and not replaced and row["ex"] <= budget:
                damage = sum(row["dps"]) / len(row["dps"])
                found.append({"kind": "item", "name": "%s, %s" % (row["name"], row["base"]), "score": damage + config.EHP_WEIGHT * row["ehp"],
                              "damage": damage, "ehp": row["ehp"], "price": row["ex"], "step": None, "how": "%s, in place of %s%s | %s" % (
                                  row["slot"], row["old"], ", with " + row["runes"] if row["runes"] else "", row["link"])})
    return found


def worth(row, damage_first=False):
    """The score, or with damage first a tenth of the EHP change instead of the usual weight."""
    return row["damage"] + 0.1 * row["ehp"] if damage_first else row["score"]


def choose(rows, budget, damage_first=False):
    """The steps to take together, one per kind and place: the one worth most after its price (60 ex count as a point), and at
    least 1 point. The cheapest gain comes first."""
    net = lambda r: worth(r, damage_first) - r["price"] / 60
    place = lambda r: {"augment": r["step"][1] + r["step"][2][:1], "quality": r["name"]}.get(r["kind"], r.get("place") or r["kind"])
    taken, used, named = [], set(), set()
    for row in sorted((r for r in rows if r["step"] and worth(r, damage_first) >= 1 and net(r) > 0), key=net, reverse=True):
        plain = row["name"].split(" #")[0]
        # one of each unique rune, and no notable both on the tree and on the amulet
        if place(row) in used or plain in named or row["price"] > budget:
            continue
        used.add(place(row))
        named.add(plain)
        budget -= row["price"]
        taken.append(row)
    return sorted(taken, key=lambda r: -worth(r, damage_first) / (r["price"] + 20))


def together(engine, xml, steps, asked):
    """The numbers after each step, compared with now: [(damage % per state, ehp %, problems)]"""
    with text_file(["\t".join(s["step"]) for s in steps]) as path:
        found = tables(engine, xml, "together.lua", asked["conditions"], asked["sometimes"], steps=path)
        hit = [combined([line], 1) for line in after_hit(engine, xml, "together.lua", asked["conditions"], steps=path)]
    damage = [[[float(lines[n][1]) for lines in state] for state in found] for n in range(len(steps) + 1)]
    rows = [combined([lines[n] for lines in found[0]], 1) for n in range(len(steps) + 1)]
    return [(change(damage[n], damage[0]), min(gains(rows[n], rows[0])[1], gains(hit[n], hit[0])[1]), problems(rows[n], rows[0])) for n in range(1, len(rows))]


def settle(steps, measure, damage_first=False):
    """(steps, their numbers) without the steps that make the total worse: two good changes can work against each other.
    measure(steps) -> the answer of together()"""
    while steps:
        found, before = measure(steps), 0.0
        worst = None
        for step, (damage, ehp, _) in zip(steps, found):
            total = worth({"damage": damage[0], "ehp": ehp, "score": damage[0] + config.EHP_WEIGHT * ehp}, damage_first)
            if total < before - 0.1 and (worst is None or total - before < worst[0]):
                worst = total - before, step
            before = total
        if not worst:
            return steps, found
        steps = [s for s in steps if s is not worst[1]]
    return steps, []


def report(rows, steps, measured, asked, budget, damage_first=False, crafts=()):
    show = lambda r: "  %+5.1f | damage %+.1f%%, EHP %+.1f%% | %s | %s | %s" % (
        r["score"], r["damage"], r["ehp"], "~%.0f ex" % r["price"] if r["price"] else r.get("cost") or "gold", r["name"], r["how"]) + unless_hit(r)
    lines = ["Up to %.0f ex, best first, each measured alone:" % budget]
    lines += [show(r) for r in sorted(rows, key=lambda r: -worth(r, damage_first))[:20]] or ["  nothing"]
    if steps:
        lines.append("One after another, measured together (total change after each step):")
        spent = 0
        for step, (damage, ehp, broken) in zip(steps, measured):
            spent += step["price"]
            lines.append("  %s | ~%.0f ex in total | damage %s, EHP %+.1f%%%s" % (
                step["name"], spent, percent(damage), ehp, " | BREAKS: " + ", ".join(broken) if broken else ""))
    if any(r["kind"] == "socket" for r in rows):
        lines.append("Jewel sockets are not in the total: they need a new point or a jewel you do not have, and the jewel is an example, not a listing.")
    if any(r["kind"] == "item" for r in rows):
        lines.append("Items are not in the total: check them with check_set. A new amulet loses the instilled notable and a new armour piece or "
                     "weapon its runes, so buy those first.")
    else:
        lines.append("No upgrades from the last day: run find_upgrades for the slots to include items.")
    if crafts:
        lines += worn.lines([r for r in crafts if r["kind"] == "craft"], [r["text"] for r in crafts if r["kind"] == "craft note"])
    lines += ["PoB counts nothing for many triggers and buffs: see the notes of stats and gem_quality.",
              legend(asked["conditions"], asked["sometimes"], asked["uptime"])]
    return "\n".join(lines)


def value(engine, name, market, budget=None, conditions="", sometimes="", uptime=UPTIME, damage_first=False):
    path = builds.build_path(name)
    budget = float(budget or max(config.BUDGETS))
    asked = {"conditions": conditions or "", "sometimes": sometimes or "", "uptime": uptime}
    try:
        known = market.ninja()
    except MarketError as error:
        raise ValueError("no prices, so nothing can be compared: %s" % error)
    found = parts(path, known, budget, asked)
    rows, crafts = [r for r in found if not r["kind"].startswith("craft")], [r for r in found if r["kind"].startswith("craft")]
    xml = builds.load(path)
    steps, measured = settle(choose(rows, budget, damage_first), lambda some: together(engine, xml, some, asked), damage_first)
    return report(rows + listed(name or config.BUILD, budget, xml=xml), steps, measured, asked, budget, damage_first, crafts)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--build", default=config.BUILD)
    parser.add_argument("--budget", type=float, help="exalted, default the highest budget in config.json")
    parser.add_argument("--conditions", default="", help="PoB config flags that are always on, comma separated")
    parser.add_argument("--sometimes", default="", help="PoB config flags that hold part of the time")
    parser.add_argument("--uptime", type=float, default=UPTIME, help="how much of the time, 0-1")
    parser.add_argument("--damage", action="store_true", help="order by damage; EHP hardly counts")
    parser.add_argument("--part", choices=PARTS, help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.part:
        job = json.loads(sys.stdin.buffer.read().decode("utf-8"))
        rows = part(args.part, Engine(), builds.load(job["path"]), job["known"], job["budget"], job["asked"])
        sys.stdout.buffer.write(json.dumps(rows).encode("utf-8"))
        sys.stdout.flush()
        os._exit(0)  # skip the Lua teardown, like cli.leave
    cli.run(lambda: value(Engine(), args.build, Market(), args.budget, args.conditions, args.sometimes, args.uptime, args.damage))


if __name__ == "__main__":
    main()
