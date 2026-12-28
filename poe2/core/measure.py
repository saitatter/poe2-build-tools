"""Items measured in Path of Building: what changes and what breaks. Used by every search and comparison."""
import contextlib, os, tempfile

from poe2.core import config

# the values of buildNumbers() in pob_engine.py, in the same order
FIELDS = ("dps", "ehp", "fire", "cold", "lightning", "chaos", "short", "spirit", "life", "move", "charmslots", "charms",
          "str", "dex", "int", "mana", "es", "manacost", "manaregen", "physhit", "chaoshit", "elementhit", "over")
CAP = 75


@contextlib.contextmanager
def text_file(texts):
    """A file with texts separated by \\x1e, the way the Lua scripts read them."""
    with tempfile.TemporaryDirectory(prefix="items_") as folder:
        path = os.path.join(folder, "items.txt")
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            f.write("\x1e".join(texts))
        yield path.replace("\\", "/")


def numbers(values):
    return dict(zip(FIELDS, map(float, values)))


def boss(skill, **more):
    """The arguments every comparison uses."""
    return dict(more, skill=skill, off=config.DISABLED, boss="Pinnacle")


def measure(engine, xml, texts, slots):
    """({(index, slot): numbers}, {slot: (worn item, its base)}); index 0 = as worn; "dps" is one value per skill."""
    results, worn = {}, {}
    with text_file(texts) as path:
        for skill in config.SKILLS:
            for line in engine.run("upgrades.lua", xml, boss(skill, items=path, slots=slots)).splitlines():
                parts = line.split("\t")
                if parts[0] == "worn":
                    worn[parts[1]] = tuple(parts[2:4])
                    continue
                if parts[0] == "equip":  # attributes on the item itself may not count while it is being put on
                    results[int(parts[1]), parts[2]]["equip"] = int(parts[3])
                    continue
                row = numbers(parts[3:])
                kept = results.setdefault((int(parts[1]), parts[2]), dict(row, dps=[]))
                kept["dps"].append(row["dps"])
    return results, worn


def gains(new, old):
    """(damage % per skill, effective hit pool %, score)."""
    dps = [(n / o - 1) * 100 if o else 0.0 for n, o in zip(new["dps"], old["dps"])]
    ehp = (new["ehp"] / old["ehp"] - 1) * 100 if old["ehp"] else 0.0
    return dps, ehp, sum(dps) / len(dps) + config.EHP_WEIGHT * ehp


HIT = "conditionBeenHitRecently"  # PoB configuration option


def problems(new, old):
    found = ["%s res %d -> %d" % (r, old[r], new[r]) for r in ("fire", "cold", "lightning") if new[r] < old[r]]
    if new["short"] > old["short"]:
        found.append("%d attribute points short" % new["short"])
    if new["spirit"] < min(0, old["spirit"]):
        found.append("spirit %d" % new["spirit"])
    if new["move"] <= old["move"] - 1:
        found.append("move speed %d%% -> %d%%" % (old["move"], new["move"]))
    if new.get("over", 0) > old.get("over", 0):
        found.append("%d more of a jewel than its limit allows" % new["over"])
    if new["charmslots"] < min(old["charmslots"], new["charms"]):
        found.append("only %d charm slots for %d charms" % (new["charmslots"], new["charms"]))
    return found


def cautions(new, old):
    """What gets worse without breaking a requirement: mana of the main skill and the largest hit survived. The score shows neither."""
    found = []
    before, after = old["manaregen"] - old["manacost"], new["manaregen"] - new["manacost"]
    if after < 0 and after < before - max(3, 0.05 * old["manacost"]):
        found.append("mana %+.0f/s -> %+.0f/s while attacking (regeneration minus cost, leech and flasks not counted)" % (before, after))
    for key, name in (("physhit", "physical"), ("chaoshit", "chaos"), ("elementhit", "elemental")):
        if new[key] < 0.9 * old[key]:
            found.append("largest %s hit survived %.0f -> %.0f" % (name, old[key], new[key]))
    return found


# Bonuses such as "against electrocuted enemies" count only part of the time. A comparison is therefore made twice: with
# the conditions that are always on, and with those that are on sometimes as well. uptime (0-1) is the share of the
# second state in the average.
UPTIME = 0.3


def combined(lines_per_skill, at):
    """numbers() of the same line for every skill, with "dps" as a list. at: where buildNumbers() starts in the line."""
    return dict(numbers(lines_per_skill[0][at:]), dps=[float(line[at]) for line in lines_per_skill])


def states(conditions="", sometimes=""):
    both = ",".join(c for c in (conditions, sometimes) if c)
    return [conditions or ""] + ([both] if sometimes else [])


def tables(engine, xml, script, conditions="", sometimes="", skills=None, **args):
    """The answer of a Lua script as [state][skill] -> lines split at tabs."""
    return [[[line.split("\t") for line in engine.run(script, xml, boss(skill, conditions=state, **args)).splitlines()]
             for skill in skills or config.SKILLS] for state in states(conditions, sometimes)]


def after_hit(engine, xml, script, conditions="", skills=None, **args):
    """The lines of tables() for the first skill when you have been hit recently: some defences hold only while nothing hits you."""
    state = ",".join(c for c in (conditions, HIT) if c)
    return tables(engine, xml, script, state, skills=(skills or config.SKILLS)[:1], **args)[0][0]


def lasting(calm, hit):
    """{"ehp": the change that also holds after a hit, "calm": the one while nothing hits you}, from changes in %"""
    return {"ehp": min(calm, hit), "calm": calm}


def unless_hit(row):
    """What to add to a line when part of the EHP is gone after a hit."""
    return " | EHP %+.1f%% while not hit recently" % row["calm"] if row.get("calm", row["ehp"]) - row["ehp"] >= 1 else ""


def change(new, old):
    """Damage % per state, averaged over the skills. new, old: [state][skill] -> damage"""
    return [sum((n / o - 1) * 100 if o else 0.0 for n, o in zip(a, b)) / len(b) for a, b in zip(new, old)]


def average(per_state, uptime=UPTIME):
    return per_state[0] if len(per_state) == 1 else (1 - uptime) * per_state[0] + uptime * per_state[1]


def breakeven(new, old):
    """When new (damage % per state) beats old: "always", "never", "above N% uptime" or "below N% uptime"."""
    low, high = new[0] - old[0], new[-1] - old[-1]
    if low >= 0 and high >= 0 and (low or high):
        return "always"
    if low <= 0 and high <= 0:
        return "never"
    return "%s %.0f%% uptime" % ("above" if high > 0 else "below", 100 * low / (low - high))


def percent(per_state):
    return " / ".join("%+.1f%%" % value for value in per_state)


def legend(conditions, sometimes, uptime):
    """What the numbers assume, for the end of a report."""
    text = "Always on: %s." % (conditions or "no extra condition")
    if sometimes:
        text += (" Two damage numbers are without / with %s; the order assumes it is on %d%% of the time, which is an "
                 "assumption, not a measurement." % (sometimes, round(uptime * 100)))
    return text + (" PoB numbers against a Pinnacle boss with %s off; score = damage %% + %g x EHP %%."
                   % (config.DISABLED or "nothing", config.EHP_WEIGHT))
