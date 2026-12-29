"""Is an item (Normal, Magic or Rare) worth crafting on? Which modifiers to keep, plans with every orb, omen, essence and bone, odds, cost, when to stop.

Usage: python -m poe2.crafting.crafting ITEM.txt [--slot "Ring 1"] [--goal 5] [--worth 300] [--runes "Rune A,Rune B"] [--spare-attributes 24]
ITEM.txt holds the text of the item (Ctrl+C in the game). Read-only. Takes about a minute.

PoB measures the item, each of its modifiers and what can roll in their place. The chances are simulated with the
spawn weights of craftofexile.com, which are community estimates: Path of Exile 2 does not publish them.
"""
import argparse, collections, itertools, json, math, random, re, urllib.request

from poe2.core import builds, cli, config
from poe2.crafting import craft_plan
from poe2.trade.market import Market, MarketError
from poe2.core.measure import CAP, boss, legend, numbers, text_file
from poe2.core.pob_engine import Engine

SITE = "https://www.craftofexile.com/json/poe2/main/poec_data.json"
CHAOS = (("Chaos Orb", 0), ("Greater Chaos Orb", 35), ("Perfect Chaos Orb", 50))  # and the least modifier level
STEPS = (1, 3, 7, 15)
RUNS = 4000
RESISTED = (8, 16, 24, 32, 45)  # added resistance at which EHP is measured, one element at a time
RANGE = re.compile(r"\((-?[\d.]+)-(-?[\d.]+)\)|(\d+(?:\.\d+)?)")

# what may not get worse, next to the score: attributes over the requirement, uncapped resistances, speed and free spirit
LIMITS = ("Str", "Dex", "Int", "fire res", "cold res", "lightning res", "movement speed", "spirit")

# lines: [text]; effect: change of log damage per skill, log EHP, then the values of LIMITS
Mod = collections.namedtuple("Mod", "side group level weight lines effect fractured made tags", defaults=("", ()))  # made: crafted, desecrated


# -- modifier texts
def template(text):
    """The modifier without its numbers; the lines of a hybrid in a fixed order, because sources order them differently."""
    parts = [re.sub(r"\+(?=#)", "", RANGE.sub("#", part)).strip().lower() for part in re.split(r"\x1f|, (?=[+#\d(])", text)]
    return ", ".join(sorted(parts))


def ranges(text):
    return [(float(a), float(b)) if a else (float(c), float(c)) for a, b, c in RANGE.findall(text)]


def fill(text, values):
    """The modifier text with values in place of its ranges."""
    values = iter(values)
    decimal = "." in text
    return RANGE.sub(lambda _: "%g" % round(next(values), 2 if decimal else 0), text)


def middle(text):
    return fill(text, [(a + b) / 2 for a, b in ranges(text)])


def one_by_one(text):
    """An advanced copy (Ctrl+Alt+C) without its headers and ranges. It lists every modifier apart, so two that add to the
    same value stay two lines; a normal copy shows only their sum."""
    if not re.search(r"^\{.*Modifier.*\}", text, re.M):
        return text
    lines, flags = [], ""
    for line in text.splitlines():
        if line.startswith("{"):
            flags = "".join(" (%s)" % f for f in ("implicit", "fractured", "desecrated", "crafted") if f in line.split("\u2014")[0].split('"')[0].lower())
            continue
        if line.startswith("---"):
            flags = ""
        elif flags is not None and line.strip():
            line = re.sub(r"(\d)\(-?[\d.]+--?[\d.]+\)", r"\1", line).split(" \u2014 ")[0].strip()
            line += "".join(" (%s)" % f for f in re.findall(r"\((\w+)\)", flags) if "(%s)" % f not in line)
        lines.append(line)
    return "\n".join(lines)


def identify(lines, affixes, limit, notes=None):
    """Which modifiers make up the lines of an item. lines: [(flags, text)]; affixes: [(side, group, level, text)], most
    likely first. Returns [(affix or None, [line texts], flags)]; None = not recognised. A second way to read the item is
    reported in notes."""
    keys, values = [template(text) for _, text in lines], [[a for a, _ in ranges(text)] for _, text in lines]
    known = []
    for affix in affixes:
        parts = affix[3].split("\x1f")
        places = [[i for i, key in enumerate(keys) if key == template(part)] for part in parts]
        for touched in itertools.product(*places):  # the same text can stand on the item twice
            if len(set(touched)) == len(parts):
                known.append((affix, dict(zip(touched, parts))))

    def fits(index, chosen):
        total = [(0.0, 0.0)] * len(values[index])
        for _, parts in chosen:
            if index in parts:
                total = [(a + c, b + d) for (a, b), (c, d) in zip(total, ranges(parts[index]))]
        return all(a - 0.51 <= v <= b + 0.51 for v, (a, b) in zip(values[index], total))

    def solve(index, chosen, unknown):
        if index == len(lines):
            yield chosen
            return
        covered = any(index in parts for _, parts in chosen)
        if covered and fits(index, chosen):
            yield from solve(index + 1, chosen, unknown)
            return
        free = [k for k in known if index in k[1] and min(k[1]) >= index
                and all(k[0][1] != c[0][1] for c in chosen if c[0]) and sum(c[0] is not None and c[0][0] == k[0][0] for c in chosen) < limit]
        for size in (1, 2):
            for extra in itertools.combinations(free, size):
                sides = [c[0][0] for c in chosen + list(extra) if c[0]]
                if (len({k[0][1] for k in extra}) == size and max(map(sides.count, sides)) <= limit  # two at once can be one too many
                        and fits(index, chosen + list(extra))):
                    yield from solve(index + 1, chosen + list(extra), unknown)
        if unknown and not covered:
            yield from solve(index + 1, chosen + [(None, {index: lines[index][1]})], unknown - 1)

    solutions = next(s for s in (list(itertools.islice(solve(0, [], unknown), 200)) for unknown in range(len(lines) + 1)) if s)
    solution = solutions[0]
    names = lambda s: sorted("%s %s level %d" % (a[0], a[1], a[2]) for a, _ in s if a)
    ordinary = [s for s in solutions if all(a and a[4:] != ("other",) for a, _ in s)]  # not an essence or another item's modifier
    other = next((s for s in ordinary if names(s) != names(solution)), None)
    if other and notes is not None:
        notes.append("UNCERTAIN: this text can be read in more than one way (%s, or %s). Copy the item with Ctrl+Alt+C, which lists "
                     "every modifier apart." % tuple(", ".join(sorted(set(names(a)) - set(names(b)))) for a, b in ((solution, other), (other, solution))))
    rest, found = [list(v) for v in values], []
    for number, (affix, parts) in enumerate(solution):
        texts = []
        for index, part in parts.items():
            if affix is None:
                texts.append(part)
                continue
            # a line can be the sum of two modifiers: leave at least the minimum for the ones that follow
            later = [ranges(p[index]) for a, p in solution[number + 1:] if index in p]
            mine = [min(b, v - sum(r[i][0] for r in later)) if later else v
                    for i, (v, (_, b)) in enumerate(zip(rest[index], ranges(part)))]
            rest[index] = [v - m for v, m in zip(rest[index], mine)]
            texts.append(fill(part, mine))
        found.append((affix, texts, lines[min(parts)][0]))
    return found


# -- spawn weights
def _download():
    request = urllib.request.Request(SITE, headers={"User-Agent": "poe2-price-helper"})
    try:
        with urllib.request.urlopen(request, timeout=60) as response:
            text = response.read().decode("utf-8")
        return condense(json.loads(text[text.index("{"):].rstrip().rstrip(";")))
    except (OSError, ValueError, KeyError, TypeError) as error:
        raise MarketError("no spawn weights from craftofexile.com: %s" % error) from error


def condense(data):
    """{"bases": {item base: class id}, "weights": {class id: {"side|template|level": weight}}}"""
    normal = {g["id_mgroup"] for g in data["mgroups"]["seq"] if g["name_mgroup"] == "Base"}
    mods = {m["id_modifier"]: m for m in data["modifiers"]["seq"]
            if m["id_mgroup"] in normal and m["affix"] in ("prefix", "suffix")}
    weights = {}
    for base, ids in data["basemods"].items():
        weights[base] = {"%s|%s|%s" % (mods[i]["affix"], template(mods[i]["name_modifier"]), tier["ilvl"]): float(tier["weighting"])
                         for i in ids if i in mods for tier in data["tiers"].get(i, {}).get(base, [])}
    return {"bases": {b["name_bitem"]: b["id_base"] for b in data["bitems"]["seq"]}, "weights": weights}


def spawn_weights(market, base):
    data = market.cached("spawn weights", 24, _download)
    if base not in data["bases"]:
        raise ValueError("craftofexile.com has no spawn weights for " + base)
    return data["weights"][data["bases"][base]]


# -- simulation
class Bench:
    """Adds and removes modifiers the way the orbs do."""

    def __init__(self, pool, limit, seed=1):
        self.pool, self.limit, self.random, self._drawn = pool, limit, random.Random(seed), {}
        self.top = {}
        for mod in pool:
            self.top[mod.group] = max(mod.level, self.top.get(mod.group, 0))

    def room(self, mods, side):
        room = self.limit
        for m in mods:
            room -= m.side == side
        return room

    def choices(self, mods, minimum=0, only=None):
        """(modifiers that can be added, their cumulative weights). A group below the minimum keeps its highest tier."""
        prefixes, taken = 0, []  # this runs millions of times in a search
        for m in mods:
            prefixes += m.side == "Prefix"
            taken.append(m.group)
        no_prefix = prefixes >= self.limit or only == "Suffix"
        no_suffix = len(mods) - prefixes >= self.limit or only == "Prefix"
        key = (no_prefix, no_suffix, minimum, frozenset(taken))
        if key not in self._drawn:
            full = {side for side, no in (("Prefix", no_prefix), ("Suffix", no_suffix)) if no}
            fit = [m for m in self.pool if m.side not in full and m.group not in key[3] and m.weight > 0
                   and (m.level >= minimum or m.level == self.top[m.group])]
            self._drawn[key] = fit, list(itertools.accumulate(m.weight for m in fit))
        return self._drawn[key]

    def add(self, mods, minimum=0, only=None):
        fit, weights = self.choices(mods, minimum, only)
        return mods + self.random.choices(fit, cum_weights=weights) if fit else mods

    def chaos(self, mods, minimum=0):
        loose = [i for i, m in enumerate(mods) if not m.fractured]
        if not loose:
            return mods
        gone = self.random.choice(loose)
        return self.add(mods[:gone] + mods[gone + 1:], minimum)

    def fill(self, mods, good=lambda mods: False):
        """Exalted Orbs into the free places, until good(mods)"""
        while not good(mods):
            more = self.add(mods)
            if len(more) == len(mods):
                break
            mods = more
        return mods

    def attempts(self, mods, minimum, good, most, runs=RUNS):
        """[(Chaos Orbs used until good(mods), or None, the final modifiers)]; free places are filled first"""
        found = []
        for _ in range(runs):
            now, used = self.fill(mods, good), 0
            while not good(now) and used < most:
                now, used = self.chaos(now, minimum), used + 1
            found.append((used if good(now) else None, now))
        return found


def odds(found, orbs):
    """(chance of success, average orbs used) with at most this many orbs"""
    done = [used for used, _ in found if used is not None and used <= orbs]
    return len(done) / len(found), (sum(done) + orbs * (len(found) - len(done))) / len(found)


class Shield:
    """The part of log EHP that comes from elemental resistances. They stop at 75%, so two modifiers for one resistance are worth
    less than the sum of both: this part is taken out of every measured effect and counted once, for the total."""

    def __init__(self, points):
        self.points = points  # per element: [(resistance, log EHP)] with nothing else changed

    @staticmethod
    def elements():
        return range(len(config.SKILLS) + 4, len(config.SKILLS) + 7)  # where LIMITS has them in a row

    def of(self, row):
        return sum(_between(points, max(min(row[i], CAP), points[0][0]))[0] - points[0][1][0]
                   for i, points in zip(self.elements(), self.points) if len(points) > 1)

    def without(self, row):
        at = len(config.SKILLS)
        return row[:at] + [row[at] - self.of(row)] + row[at + 1:]


class Judge:
    """Scores a set of modifiers against the worn item, adding up the measured effects. With a shield, totals leave out what
    resistances do for EHP and score() adds it."""

    def __init__(self, worn, start, spare=0, shield=None):
        self.worn, self.start, self.skills, self.shield = worn, start, len(config.SKILLS), shield
        limits = worn[self.skills + 1:]
        self.need = ([min(0, v) - spare for v in limits[:3]] + [min(CAP, v) for v in limits[3:6]]
                     + [limits[6], min(0, limits[7])])

    def total(self, mods):
        return [sum(column) for column in zip(self.start, *(m.effect for m in mods))]

    def score(self, total):
        if self.shield:
            total = total[:self.skills] + [total[self.skills] + self.shield.of(total)] + total[self.skills + 1:]
        change = [(math.exp(t - w) - 1) * 100 for t, w in zip(total, self.worn[:self.skills + 1])]
        return sum(change[:-1]) / self.skills + config.EHP_WEIGHT * change[-1]

    def missing(self, total):
        return ["%.0f %s" % (n - v, name) for name, v, n in zip(LIMITS, total[self.skills + 1:], self.need) if v < n - 0.5]

    def good(self, goal):
        seen = {}

        def check(mods):
            key = frozenset(map(id, mods))
            if key not in seen:
                total = self.total(mods)
                seen[key] = self.score(total) >= goal and not self.missing(total)
            return seen[key]
        return check


# -- measuring
def _measure(engine, xml, texts, slot, runes, conditions):
    """[vector per text], the item worn now first: log damage per skill, log EHP, LIMITS"""
    rows = {}
    with text_file(texts) as path:
        for skill in config.SKILLS:
            for line in engine.run("craft_measure.lua", xml, boss(skill, items=path, slot=slot, runes=runes, conditions=conditions)).splitlines():
                parts = line.split("\t")
                row = numbers(parts[1:-6])
                rows.setdefault(int(parts[0]), []).append((row, list(map(float, parts[-6:])) + [row["move"], row["spirit"]]))
    log = lambda value: math.log(max(value, 1e-9))
    if not all(row["dps"] for row, _ in rows[0]):
        raise ValueError("PoB has no DPS for the skills in config.json with the worn item")
    return [[log(row["dps"]) for row, _ in rows[i]] + [log(rows[i][0][0]["ehp"])] + rows[i][0][1] for i in range(len(texts) + 1)]


def _less(a, b):
    return tuple(x - y for x, y in zip(a, b))


def _between(points, at):
    """Effect at a value, on the line between the measured ones."""
    points = sorted(points)
    for (a, low), (b, high) in zip(points, points[1:]):
        if at <= b:
            share = (at - a) / (b - a) if b > a else 0
            return tuple(x + (y - x) * share for x, y in zip(low, high))
    return points[-1][1]


def study(engine, xml, market, text, slot, runes, conditions):
    """Everything known about the item: its modifiers, what can roll and what each is worth."""
    notes, text = [], one_by_one(text)
    parts = [line.split("\t") for line in engine.run(
        "craft.lua", xml, {"item": text, "slot": slot, "runes": runes, "off": config.DISABLED}).splitlines()]
    kind = lambda name: [p[1:] for p in parts if p[0] == name]
    slot, base, type_, rarity, level, corrupted = kind("item")[0]
    if corrupted == "1":
        raise ValueError("this item is corrupted: orbs and essences cannot change it")
    if rarity not in ("NORMAL", "MAGIC", "RARE"):
        raise ValueError("a %s item cannot be crafted with orbs" % rarity.capitalize())
    level, limit = int(level), 2 if type_ == "Jewel" else 3
    if not level:
        raise ValueError("the item text has no item level: copy it with Ctrl+C in the game")
    head = kind("head")[0][0].replace("\x1f", "\n").rstrip()
    if rarity != "RARE":  # measured as the Rare item it will be
        body = head.split("\n")
        head = "\n".join(["Rarity: RARE", "New Item", base] + body[next(i for i, line in enumerate(body) if base in line) + 1:])
    build = lambda lines: "\n".join([head] + lines)
    weights = spawn_weights(market, base)
    affixes = sorted(((a[0], a[1], int(a[2]), a[3], a[4]) for a in kind("affix")), key=lambda a: a[4] != "roll")
    tags = {(a[1], int(a[2]), a[3]): tuple(a[5].split(",")) for a in kind("affix") if len(a) > 5}
    own = identify([tuple(line) for line in kind("line")], affixes, limit, notes)

    # three tiers of each group are measured, the others lie between them
    roll = [a[:4] for a in affixes if a[4] == "roll" and a[2] <= level]
    weight = lambda a: weights.get("%s|%s|%d" % (a[0].lower(), template(a[3]), a[2]), 0)
    groups = collections.defaultdict(list)
    for a in roll:
        if weight(a):
            groups[a[0], a[1], template(a[3])].append(a)
    texts, asked = [build([line for _, lines, _ in own for line in lines])], []
    without = lambda group: [line for a, lines, _ in own if a is None or a[1] != group for line in lines]
    for i in range(len(own)):
        texts.append(build([line for j, (_, lines, _) in enumerate(own) if j != i for line in lines]))
    essences = [(e[0], e[1], int(e[2]), e[3], e[4]) for e in kind("essence")]
    upgrades = [(e[0], e[1], int(e[2]), e[3], e[4]) for e in kind("upgrade") if int(e[2]) <= level] if rarity != "RARE" else []
    abyss = [(d[0], d[1], int(d[2]), d[3], d[4]) for d in kind("desecrated") if int(d[2]) <= level]
    blood = [(b[0], b[1], int(b[2]), b[3]) for b in kind("bloodforged") if int(b[2]) <= level]
    for tiers in groups.values():
        tiers.sort(key=lambda a: a[2])
        asked += [tiers[i] for i in sorted({0, len(tiers) // 2, len(tiers) - 1})]
    special = essences + abyss + blood + upgrades
    for a in asked + special:
        texts.append(build(without(a[1]) + middle(a[3]).split("\x1f")))
    names = ("Fire", "Cold", "Lightning")
    texts += [build([])] + [build(["+%d%% to %s Resistance" % (more, name)]) for name in names for more in RESISTED]
    rows = _measure(engine, xml, texts, slot, runes, conditions)
    probes, bare = rows[-len(names) * len(RESISTED):], rows[-len(names) * len(RESISTED) - 1]
    points = []
    for n, at in enumerate(Shield.elements()):
        own_probes = [bare] + probes[n * len(RESISTED):(n + 1) * len(RESISTED)]
        points.append(sorted({min(row[at], CAP): (row[len(config.SKILLS)],) for row in own_probes}.items()))
    shield = Shield(points)
    rows = [rows[0]] + [shield.without(row) for row in rows[1:]]
    worn, now = rows[0], rows[1]
    removed = rows[2:2 + len(own)]
    before = {a[1]: removed[i] for i, (a, _, _) in enumerate(own) if a}  # the item without the modifier of that group
    effects = {a: _less(row, before.get(a[1], now)) for a, row in zip(asked + special, rows[2 + len(own):])}

    mods = []
    for i, (a, lines, flags) in enumerate(own):
        side = a[0] if a else min(("Prefix", "Suffix"), key=lambda s: sum(m.side == s for m in mods))
        if not a:
            notes.append("Not recognised, taken as a %s: %s" % (side.lower(), " / ".join(lines)))
        mods.append(Mod(side, a[1] if a else "unknown %d" % i, a[2] if a else 0, 0, tuple(lines), _less(now, removed[i]), "fractured" in flags,
                        next((f for f in ("crafted", "desecrated") if f in flags), "")))
    size = lambda a: sum(sum(r) for r in ranges(a[3]))
    pool = []
    for tiers in groups.values():
        points = [(size(a), effects[a]) for a in tiers if a in effects]
        pool += [Mod(a[0], a[1], a[2], weight(a), tuple(middle(a[3]).split("\x1f")), _between(points, size(a)), False, "", tags.get((a[1], a[2], a[3]), ())) for a in tiers]
    if not pool:
        raise ValueError("craftofexile.com has no spawn weights that match " + base)
    start = [n - sum(column) for n, column in zip(now, zip(*(m.effect for m in mods)))] if mods else now
    extra = [(e[4], Mod(e[0], e[1], e[2], 0, tuple(middle(e[3]).split("\x1f")), effects[e], False, "crafted")) for e in essences]
    first = [(e[4], Mod(e[0], e[1], e[2], 0, tuple(middle(e[3]).split("\x1f")), effects[e], False, "crafted")) for e in upgrades]
    # a desecrated modifier that starts like an ordinary one excludes it (attack speed with attack speed)
    plain = {key[2]: key[1] for key in groups}
    hidden = [(d[4], Mod(d[0], plain.get(template(d[3].split("\x1f")[0]), d[1]), d[2], 1, tuple(middle(d[3]).split("\x1f")), effects[d],
                         False, "desecrated")) for d in abyss]
    marked = [Mod(b[0], b[1], b[2], 1, tuple(middle(b[3]).split("\x1f")), effects[b], True, "bloodforged") for b in blood]
    return {"slot": slot, "rarity": rarity, "upgrades": first, "bloodforged": marked, "base": base, "class": type_, "desecrated": hidden, "level": level, "limit": limit, "worn name": kind("worn")[0][0], "worn": worn,
            "start": start, "shield": shield, "mods": mods, "pool": pool, "essences": extra, "build": build, "notes": notes}


def confirm(engine, xml, item, judge, results, goal, runes, conditions, most=10):
    """(how many of the results reach the goal in PoB, how many were tried, average error of the estimate)"""
    tried = list({frozenset(map(id, mods)): mods for mods in results}.values())[:most]
    if not tried:
        return 0, 0, 0.0
    rows = _measure(engine, xml, [item["build"]([line for m in mods for line in m.lines]) for mods in tried], item["slot"], runes, conditions)[1:]
    rows = [item["shield"].without(row) for row in rows]  # the way the judge counts
    error = sum(abs(judge.score(row) - judge.score(judge.total(mods))) for row, mods in zip(rows, tried)) / len(tried)
    return sum(judge.score(row) >= goal and not judge.missing(row) for row in rows), len(tried), error


# -- report
def report(item, judge, bench, found, known, goal, checked, plans, conditions):
    mods, now = item["mods"], judge.total(item["mods"])
    score = judge.score(now)
    price = lambda name: known.get(name.lower())
    cost = lambda value: "price unknown" if value is None else "~%.0f ex" % value
    gain = lambda effect: judge.score([n + e for n, e in zip(now, effect)]) - score
    lines = ["%s, item level %d, against %s in %s" % (item["base"], item["level"], item["worn name"], item["slot"]),
             "As it is: score %+.1f%s" % (score, " | MISSING: " + ", ".join(judge.missing(now)) if judge.missing(now) else ""),
             "", "Its modifiers (score lost without each):"]
    for mod in mods:
        loss = gain([-e for e in mod.effect])
        breaks = judge.missing([n - e for n, e in zip(now, mod.effect)])
        worse = [b for b in breaks if b not in judge.missing(now)]
        verdict = "fractured, stays" if mod.fractured else "KEEP" if loss <= -3 or worse else "can go"
        lines.append("  %-16s %s | %+.1f | %s%s" % (verdict, mod.side, loss, " / ".join(mod.lines),
                                                  " | without it missing: " + ", ".join(worse) if worse else ""))
    room = {side: item["limit"] - sum(m.side == side for m in mods) for side in ("Prefix", "Suffix")}
    rare = item["rarity"] == "RARE"
    if any(room.values()) and rare:
        lines.append("Room for %d prefix, %d suffix: Exalted Orb (%s) adds without removing. Below, those are used first." % (
            room["Prefix"], room["Suffix"], cost(price("Exalted Orb") or 1)))

    lines += ["", "Best that can roll (score added; chance that an added modifier of that side is one at least half as good):"]
    taken, best = {m.group for m in mods if m.fractured}, {}
    for mod in item["pool"]:
        if mod.group not in taken and (mod.group not in best or gain(mod.effect) > gain(best[mod.group].effect)):
            best[mod.group] = mod
    for mod in sorted(best.values(), key=lambda m: -gain(m.effect))[:10]:
        if gain(mod.effect) >= 1:
            side = [m for m in item["pool"] if m.side == mod.side and m.group not in taken]
            share = sum(m.weight for m in side if m.group == mod.group and gain(m.effect) >= gain(mod.effect) / 2)
            lines.append("  %+5.1f | %s | %.1f%% | %s" % (gain(mod.effect), mod.side, 100 * share / sum(m.weight for m in side), " / ".join(mod.lines)))

    if item["bloodforged"] and rare:
        values = sorted(((gain(m.effect), " / ".join(m.lines)) for m in item["bloodforged"]), reverse=True)
        lines += ["", "A Bloodvial replaces a suffix with one of %d Bloodforged modifiers (fractured; on average %+.1f, before the lost suffix):" % (
            len(values), sum(v for v, _ in values) / len(values))] + ["  %+5.1f | %s" % row for row in values]
        lines += [] if price("Bloodvial") else ["  poe.ninja has no price for it: give bloodvial=<exalted> to have it in the plans."]
    lines += ["", "Goal: score %+g or more over the worn item, nothing missing" % goal]
    if score >= goal and not judge.missing(now):
        return "\n".join(lines + ["The item already reaches the goal: wear it, or give a higher goal."] + item["notes"])
    if not rare:
        lines.append("  It is %s: every plan first makes it Rare. A failed item is thrown away: start again on another base, so look at the "
                     "cost per success and add the price of the bases." % item["rarity"].capitalize())
        return "\n".join(lines + [""] + plans + item["notes"] + [
            "Chances use craftofexile.com spawn weights (community estimates, not official); treat them as rough.", legend(conditions, "", 0)])
    if any(room.values()):
        lines.append("  Exalted Orbs alone: %.1f%%" % (100 * odds(found[CHAOS[0][0]], 0)[0]))
    for name, runs in found.items():
        if not any(used is not None for used, _ in runs):
            lines.append("  %s (%s): no success in %d simulated tries of %d orbs" % (name, cost(price(name)), len(runs), STEPS[-1]))
            continue
        each, cells = price(name), []
        for orbs in STEPS:
            chance, used = odds(runs, orbs)
            cells.append("%d: %.1f%%" % (orbs, chance * 100) + (" (%.0f ex)" % (used * each) if each else ""))
        chance, used = odds(runs, STEPS[-1])
        per = " | per success ~%.0f ex" % (used * each / chance) if each and chance else ""
        lines.append("  %s (%s) - chance with at most N orbs, average cost: %s%s" % (name, cost(each), " | ".join(cells), per))
    good, name = judge.good(goal), CHAOS[0][0]
    chance = lambda start: 100 * odds(bench.attempts(start, 0, good, 5, RUNS // 2), 5)[0]
    lines += [""] + plans + ["", "With Chaos Orbs only, when to stop (chance in the next 5 Chaos Orbs; now %.1f%%):" % chance(mods)]
    fillers = []  # kept, because scores are remembered by object
    for i, mod in enumerate(mods):
        if not mod.fractured and gain([-e for e in mod.effect]) <= -3:
            filler = mod._replace(group="nothing", effect=(0.0,) * len(mod.effect))
            fillers.append(filler)
            lines.append("  %.1f%% after losing %s" % (chance(mods[:i] + [filler] + mods[i + 1:]), " / ".join(mod.lines)))
    after = collections.Counter()
    for _ in range(RUNS):
        total = judge.total(bench.chaos(bench.fill(mods)))
        change = judge.score(total) - score
        after["unusable" if len(judge.missing(total)) > len(judge.missing(now)) else "better" if change > 1 else "worse" if change < -1 else "same"] += 1
    lines.append("  One %s: %s" % (name, ", ".join("%s %.0f%%" % (k, 100 * after[k] / RUNS) for k in ("better", "same", "worse", "unusable"))))
    lines.append("  Stop as soon as the goal is reached, when a KEEP modifier is gone, or at the budget chosen before starting.")
    confirmed, tried, error = checked
    if tried:
        lines += ["", "PoB check: %d of %d simulated successes reach the goal; the estimate is off by %.1f points on average.%s" % (
            confirmed, tried, error, " The odds above are too optimistic." if confirmed < 0.8 * tried else "")]
    return "\n".join(lines + [""] + item["notes"] + [
        "Chances use craftofexile.com spawn weights (community estimates, not official); treat them as rough.",
        "Weapons and armour are compared at 20% quality or more. Compare the cost per success with find_upgrades before starting.",
        legend(conditions, "", 0)])


def value(engine, xml, market, text, slot=None, goal=5, runes="", spare=0, conditions="", budget=300, bloodvial=None):
    item = study(engine, xml, market, text, slot, runes, conditions)
    judge, bench = Judge(item["worn"], item["start"], spare, item["shield"]), Bench(item["pool"], item["limit"])
    good = judge.good(goal)
    found = {name: bench.attempts(item["mods"], minimum, good, STEPS[-1]) for name, minimum in (CHAOS if item["rarity"] == "RARE" else ())}
    wins = [mods for runs in found.values() for used, mods in runs if used is not None]
    checked = confirm(engine, xml, item, judge, random.Random(1).sample(wins, min(len(wins), 30)), goal, runes, conditions)
    try:
        known, problem = dict(market.ninja(), **({"bloodvial": float(bloodvial)} if bloodvial else {})), ""
    except MarketError as error:
        known, problem = {}, "\nNo prices, so no plans: %s" % error
    plans = []
    if known and not good(item["mods"]):
        best = craft_plan.search(craft_plan.Steps(item, judge, bench, known), goal, budget)
        sure = [confirm(engine, xml, item, judge, plan.wins, goal, runes, conditions) for plan in best]
        plans = craft_plan.report(best, item["mods"], goal, budget, sure)
    return report(item, judge, bench, found, known, goal, checked, plans, conditions) + problem


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("item", help="file with the item text")
    parser.add_argument("--slot", help='e.g. "Ring 1"; default: the first one that fits')
    parser.add_argument("--goal", type=float, default=5, help="score to reach over the worn item, default 5")
    parser.add_argument("--worth", type=float, default=300, help="exalted that reaching the goal is worth, default 300")
    parser.add_argument("--runes", default="", help="augments to put in both items, comma separated")
    parser.add_argument("--spare-attributes", type=float, default=0, help="missing attribute points that can be fixed elsewhere")
    parser.add_argument("--bloodvial", type=float, help="price of the Bloodvial for this item in exalted, to plan with it")
    parser.add_argument("--conditions", default="", help="PoB config flags, comma separated")
    parser.add_argument("--build", default=config.BUILD)
    args = parser.parse_args()
    with open(args.item, encoding="utf-8-sig") as file:
        text = file.read()
    cli.run(lambda: value(Engine(), builds.load(args.build), Market(), text, args.slot, args.goal, args.runes,
                          args.spare_attributes, args.conditions, args.worth, args.bloodvial))


if __name__ == "__main__":
    main()
