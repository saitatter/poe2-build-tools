"""Plans of several crafting steps for a Rare item: every orb, omen, essence, bone and reforging material that applies.

Used by crafting.py. A plan is a fixed list of steps; it ends early when the goal is reached or when something needed
is lost. Plans are grown step by step on simulated items, the promising ones are kept and simulated again with more runs.

Rules (sources in crafting-knowledge.md): a bone on a full item removes a random modifier, of one side only with a
Necromancy omen; one of three revealed modifiers is chosen; an item holds one desecrated and one essence modifier.
"""
import collections, heapq, itertools

LORDS = {"ulaman": "Omen of the Sovereign", "amanamu": "Omen of the Liege", "kurgal": "Omen of the Blackblooded"}
SIDES = {"Prefix": "Sinistral", "Suffix": "Dextral"}
GRADES = (("", 0), ("Greater ", 35), ("Perfect ", 50))
REVEALED = (0.8, 0.15, 0.05)  # chance of 1, 2, 3 desecrated-only modifiers among the options (craftofexile.com)
BONES = {"Jewel": "Cranium", "Amulet": "Collarbone", "Ring": "Collarbone", "Belt": "Collarbone", "Helmet": "Rib", "Gloves": "Rib",
         "Boots": "Rib", "Body Armour": "Rib", "Shield": "Rib", "Buckler": "Rib", "Focus": "Rib"}  # the others: Jawbone
METALS = {"Jawbone": ("Crimson Iron", "Sanguine Iron", "Sovereign Iron"), "Rib": ("Scarlet Hide", "Incurable Hide", "Undying Hide"),
          "Collarbone": ("Vermilion Gold", "Auric Gold", "Eternal Gold")}
# catalyst -> tag of the modifiers it favours; "Refined ..." for jewels
CATALYSTS = {"Flesh": "life", "Neural": "mana", "Carapace": "defences", "Uul-Netol's": "physical", "Xoph's": "fire", "Tul's": "cold",
             "Esh's": "lightning", "Chayula's": "chaos", "Reaver": "attack", "Sibilant": "caster", "Skittering": "speed",
             "Adaptive": "attribute", "Necrotic": "minion"}
FAVOUR = 5  # how much 20% quality raises the weight of such modifiers with Omen of Catalysing Exaltation (one wiki, not official)
CHAOS_AFTER = (5, 15)  # Chaos Orbs used after a Fracturing Orb
PARTICLES, WIDTH, LENGTH, FINAL = 150, 16, 5, 4000
LEAST = 0.01  # a plan that works less often is not worth naming
LOST = -1000.0

# act(mods) -> new modifiers, or None when the step cannot be used on them
Step = collections.namedtuple("Step", "name cost act")


class Steps:
    def __init__(self, item, judge, bench, known):
        self.item, self.judge, self.bench, self.known, self.random = item, judge, bench, known, bench.random
        self.good = lambda mods: False  # set by search(): when a step of several orbs can stop
        self.most = len(judge.missing(judge.total(item["mods"])))
        self._worth, self._made = {}, {}

    def worth(self, mods):
        """The score, or LOST when more is missing than at the start."""
        key = frozenset(map(id, mods))
        if key not in self._worth:
            total = self.judge.total(mods)
            self._worth[key] = LOST if len(self.judge.missing(total)) > self.most else self.judge.score(total)
        return self._worth[key]

    # -- what the currency does
    def remove(self, mods, only=None, made=None, lowest=False):
        loose = [i for i, m in enumerate(mods) if not m.fractured and only in (None, m.side) and made in (None, m.made)]
        if not loose:
            return None
        gone = min(loose, key=lambda i: mods[i].level) if lowest else self.random.choice(loose)
        return mods[:gone] + mods[gone + 1:]

    def chaos(self, minimum, only=None, lowest=False):
        def act(mods):
            rest = self.remove(mods, only, lowest=lowest)
            return rest if rest is None else self.bench.add(rest, minimum)
        return act

    def exalt(self, minimum, only=None):
        def act(mods):
            more = self.bench.add(mods, minimum, only)
            return more if len(more) > len(mods) else None
        return act

    def exalt_twice(self, minimum, only=None):
        """Omen of Greater Exaltation. With one free place it would be wasted, so that is no step."""
        one = self.exalt(minimum, only)

        def act(mods):
            first = one(mods)
            return first and one(first)
        return act

    def essence(self, essence, omen):
        def act(mods):
            if any(m.made == "crafted" for m in mods):
                return None
            loose = [i for i, m in enumerate(mods) if not m.fractured and omen in (None, m.side)]
            results = [mods[:i] + mods[i + 1:] for i in loose]
            results = [r for r in results if self.bench.room(r, essence.side) > 0 and all(m.group != essence.group for m in r)]
            # without the omen it is not known what a full side does: such a step is not offered
            return self.random.choice(results) + [essence] if results and len(results) == len(loose) else None
        return act

    def reveal(self, mods, side, minimum, lord):
        """The three options at the Well of Souls."""
        taken, options = {m.group for m in mods}, []
        own = [(name, m) for name, m in self.item["desecrated"] if m.side == side]

        def draw(choices, weights):
            fit = [(m, w) for m, w in zip(choices, weights) if m.group not in taken]
            if fit:
                options.append(self.random.choices([m for m, _ in fit], [w for _, w in fit])[0])
                taken.add(options[-1].group)
        if lord:
            draw([m for name, m in own if name == lord], itertools.repeat(1))
        number = self.random.choices((1, 2, 3), REVEALED)[0]
        while len(options) < number and any(m.group not in taken for _, m in own):
            draw([m for _, m in own], itertools.repeat(1))
        fit, _ = self.bench.choices(mods, minimum, side)
        while len(options) < 3 and any(m.group not in taken for m in fit):
            draw(fit, [m.weight for m in fit])
        return options

    def desecrate(self, minimum, only=None, lord=None, again=False):
        def act(mods):
            if any(m.made == "desecrated" for m in mods):
                return None
            open_ = [s for s in SIDES if only in (None, s) and self.bench.room(mods, s) > 0]
            if open_:
                side, rest = self.random.choice(open_), mods
            else:
                rest = self.remove(mods, only)
                if rest is None:
                    return None
                side = next(s for s in SIDES if self.bench.room(rest, s) > self.bench.room(mods, s))
            if lord and not any(name == lord and m.side == side for name, m in self.item["desecrated"]):
                return None
            best = None
            for _ in range(2 if again else 1):
                for option in self.reveal(rest, side, minimum, lord):
                    result = rest + [option if option.made else option._replace(made="desecrated")]
                    result = self.same(result)
                    if best is None or self.worth(result) > self.worth(best):
                        best = result
                if best and self.worth(best) > self.worth(mods) + 5:
                    break  # good enough: the omen is kept, but its price is still counted
            return best
        return act

    def same(self, mods):
        """The last modifier as one lasting object per kind: scores are remembered by object."""
        return mods[:-1] + [self._made.setdefault(mods[-1], mods[-1])]

    def reforge(self, minimum, marks):
        def act(mods):
            if any(m.fractured for m in mods) or len(mods) < marks:
                return None
            for _ in range(marks):  # the marked modifiers are chosen, not random
                order = sorted((i for i, m in enumerate(mods) if not m.fractured), key=lambda i: -self.worth(mods[:i] + mods[i + 1:]))
                side, rest = mods[order[0]].side, mods[:order[0]] + mods[order[0] + 1:]
                more = self.bench.add(rest, minimum, side)
                mods = self.same(more[:-1] + [more[-1]._replace(fractured=True)]) if len(more) > len(rest) else mods
            return mods
        return act

    def catalysed(self, tag, minimum, only=None):
        """An Exalted Orb with Omen of Catalysing Exaltation and 20% quality of the catalyst for this tag."""
        kept = {}

        def act(mods):
            fit, sums = self.bench.choices(mods, minimum, only)
            if not fit:
                return None
            if id(sums) not in kept:  # choices() keeps its lists, so they can be told apart by object
                kept[id(sums)] = list(itertools.accumulate(m.weight * (FAVOUR if tag in m.tags else 1) for m in fit))
            return mods + self.random.choices(fit, cum_weights=kept[id(sums)])
        return act

    def favoured(self, most=3):
        """The catalysts that raise the average worth of an added modifier most."""
        if self.item["class"] not in ("Ring", "Amulet", "Jewel"):
            return []
        zero = self.judge.total(self.item["mods"])
        value = [self.judge.score([a + b for a, b in zip(zero, m.effect)]) for m in self.bench.pool]
        plain = sum(m.weight * max(0, v) for m, v in zip(self.bench.pool, value)) / sum(m.weight for m in self.bench.pool)

        def mean(tag):
            weights = [m.weight * (FAVOUR if tag in m.tags else 1) for m in self.bench.pool]
            return sum(w * max(0, v) for w, v in zip(weights, value)) / sum(weights)
        return [name for name in sorted(CATALYSTS, key=lambda n: -mean(CATALYSTS[n])) if mean(CATALYSTS[name]) > plain][:most]

    def fracture(self, mods):
        """Fracturing Orb: at least four modifiers that can be fractured (not desecrated ones), none fractured yet."""
        loose = [i for i, m in enumerate(mods) if m.made != "desecrated"]
        if len(loose) < 4 or any(m.fractured for m in mods):
            return None
        at = self.random.choice(loose)
        locked = mods[at]._replace(fractured=True)
        return mods[:at] + [self._made.setdefault(locked, locked)] + mods[at + 1:]

    def fracture_then(self, minimum, orbs):
        """Fracture, then Chaos Orbs until the goal: alone the fracture changes no number, so a search would never keep it."""
        chaos = self.chaos(minimum)

        def act(mods):
            mods = self.fracture(mods)
            for _ in range(orbs if mods else 0):
                if self.good(mods) or self.worth(mods) == LOST:
                    break
                mods = chaos(mods)
            return mods
        return act

    def openings(self):
        """[(step, ...)] that make the Normal or Magic item Rare, priced or not: (names, act)."""
        start, one = self.item["mods"], self.bench

        def magic(mods, minimum):  # one prefix and one suffix at most
            sides = [s for s in SIDES if all(m.side != s for m in mods)]
            return one.add(mods, minimum, sides[0] if len(sides) == 1 else None) if sides else mods

        def upgrade(mods, essence):
            return mods + [essence] if one.room(mods, essence.side) > 0 and all(m.group != essence.group for m in mods) else None
        found = []
        for grade, low, high in (("", 0, 0), ("Greater ", 44, 35), ("Perfect ", 70, 50)):
            names, first = [], []
            if self.item["rarity"] == "NORMAL":
                names.append(grade + "Orb of Transmutation")
                first.append(lambda mods, low=low: one.add(mods, low))
            if len(start) < 2:
                names.append(grade + "Orb of Augmentation")
                first.append(lambda mods, low=low: magic(mods, low))
            ends = [([grade + "Regal Orb"], lambda mods, high=high: one.add(mods, high))]
            ends += [([name], lambda mods, essence=essence: upgrade(mods, essence)) for name, essence in self.item["upgrades"]]
            for last, end in ends:
                def act(mods, first=tuple(first), end=end):
                    if mods is not start:
                        return None
                    for do in first:
                        mods = do(mods)
                    return end(mods)
                found.append((names + last, act))
        if self.item["rarity"] == "NORMAL":  # sources disagree on Magic items, so only this
            found.append((["Orb of Alchemy"], lambda mods: one.add(one.add(one.add(one.add(mods)))) if mods is start else None))
        return found

    def bloodvial(self, mods):
        """Replaces a suffix with a random Bloodforged modifier, which is fractured. Which suffix goes is taken as random."""
        fits = [m for m in self.item["bloodforged"] if all(m.group != o.group for o in mods)]
        rest = self.remove(mods, "Suffix")
        if rest is None or not fits or any(m.made == "bloodforged" for m in mods):
            return None
        return self.same(rest + [self.random.choice(fits)])

    def every(self, budget):
        """Every step whose currency has a known price within the budget."""
        found = []

        rare = "upgrades" not in self.item or self.item["rarity"] == "RARE"  # sell_plan makes Magic items Rare itself

        def step(act, *names, count=1, counts=None, name=None):
            """count: how many of everything; counts: how many of each"""
            prices = [self.known.get(n.lower()) for n in names]
            cost = None if None in prices else sum(p * n for p, n in zip(prices, counts or [count] * len(names)))
            if cost is not None and cost <= budget:
                # orbs for Rare items do nothing before the item is one
                use = act if rare else lambda mods: None if mods is self.item["mods"] else act(mods)
                found.append(Step(name or ("%d x " % count if count > 1 else "") + " + ".join(names), cost, use))
        for names, act in [] if rare else self.openings():
            prices = [self.known.get(name.lower()) for name in names]
            if None not in prices and sum(prices) <= budget:
                found.append(Step(", ".join(names), sum(prices), act))
        favoured, refined = self.favoured(), "Refined " if self.item["class"] == "Jewel" else ""
        for grade, minimum in GRADES:
            step(self.chaos(minimum), grade + "Chaos Orb")
            step(self.exalt(minimum), grade + "Exalted Orb")
            step(self.exalt_twice(minimum), grade + "Exalted Orb", "Omen of Greater Exaltation")
            step(self.chaos(minimum, lowest=True), grade + "Chaos Orb", "Omen of Whittling")
            for side, omen in SIDES.items():
                step(self.chaos(minimum, side), grade + "Chaos Orb", "Omen of %s Erasure" % omen)
                step(self.exalt(minimum, side), grade + "Exalted Orb", "Omen of %s Exaltation" % omen)
                step(self.exalt_twice(minimum, side), grade + "Exalted Orb", "Omen of Greater Exaltation", "Omen of %s Exaltation" % omen)
            for name in favoured:
                for side, omen in [(None, None)] + list(SIDES.items()):
                    names = [grade + "Exalted Orb", "Omen of Catalysing Exaltation"] + (["Omen of %s Exaltation" % omen] if omen else [])
                    catalyst = "%s%s Catalyst" % (refined, name)
                    step(self.catalysed(CATALYSTS[name], minimum, side), *names + [catalyst], counts=[1] * len(names) + [20],
                         name=" + ".join(names) + " after 20 x " + catalyst)
            for orbs in CHAOS_AFTER:
                step(self.fracture_then(minimum, orbs), "Fracturing Orb", grade + "Chaos Orb", counts=[1, orbs],
                     name="Fracturing Orb, then up to %d x %sChaos Orb" % (orbs, grade))
        step(self.remove, "Orb of Annulment")
        step(lambda mods: self.remove(mods, made="desecrated"), "Orb of Annulment", "Omen of Light")
        for side, omen in SIDES.items():
            step(lambda mods, side=side: self.remove(mods, side), "Orb of Annulment", "Omen of %s Annulment" % omen)
        for name, essence in self.item["essences"]:
            step(self.essence(essence, None), name)
            for side, omen in SIDES.items():
                step(self.essence(essence, side), name, "Omen of %s Crystallisation" % omen)
        if self.item.get("bloodforged"):  # its price is not on poe.ninja: it counts when the user gives one
            step(self.bloodvial, "Bloodvial")
        kind = BONES.get(self.item["class"], "Jawbone")
        for bone, minimum in (("Preserved ", 0), ("Ancient ", 40)):
            for side, omen in [(None, None)] + list(SIDES.items()):
                for lord in [None] + (list(LORDS) if kind in ("Jawbone", "Collarbone") else []):
                    for again in (False, True):
                        names = [bone + kind] + (["Omen of %s Necromancy" % omen] if omen else []) + ([LORDS[lord]] if lord else [])
                        step(self.desecrate(minimum, side, lord, again), *names + (["Omen of Abyssal Echoes"] if again else []))
        for (_, minimum), metal in zip(GRADES, METALS.get(kind, ())):
            if minimum or self.item["level"] <= 64:
                for marks in (1, 2, 3):
                    step(self.reforge(minimum, marks), metal, count=marks)
        return found


# gates: the least score to go on with, per step; reach: share of the tries that get to each step; finals: goal reached
Plan = collections.namedtuple("Plan", "steps gates reach chance cost lost wins")
Try = collections.namedtuple("Try", "path won lost mods")  # path: [(step number, score before it, its cost)]


def attempts(steps, tools, start, goal, runs):
    good, found = tools.judge.good(goal), []
    for _ in range(runs):
        mods, path = start, []
        for number, step in enumerate(steps):
            if good(mods) or tools.worth(mods) == LOST:
                break
            after = step.act(mods)
            if after is not None:
                path.append((number, tools.worth(mods), step.cost))
                mods = after
        found.append(Try(path, good(mods), tools.worth(mods) == LOST, mods))
    return found


def gates(tries, length, prize):
    """The least score to go on with before each step, so that chance x prize - cost is highest. Found from the last step
    back; the first step has no gate."""
    limits = [LOST] * length
    for number in range(length - 1, 0, -1):
        rest = []
        for t in tries:
            at = next((i for i, (n, _, _) in enumerate(t.path) if n == number), None)
            if at is None:
                continue
            spent, going = 0.0, True
            for n, score, cost in t.path[at:]:
                going = n == number or score >= limits[n]
                if not going:
                    break
                spent += cost
            rest.append((t.path[at][1], (prize if t.won and going else 0) - spent))
        rest.sort(reverse=True)
        total, best, limits[number] = 0.0, 0.0, float("inf")
        for i, (score, value) in enumerate(rest):
            total += value
            if total > best and (i + 1 == len(rest) or rest[i + 1][0] < score):
                best, limits[number] = total, score
    return limits


def judge_plan(steps, tools, start, goal, prize, runs):
    """The plan with its gates; the gates are chosen on one half of the runs and judged on the other."""
    tries = attempts(steps, tools, start, goal, runs)
    limits, rest = gates(tries[::2], len(steps), prize), tries[1::2]
    reach, cost, wins, lost = [0] * len(steps), 0.0, [], 0
    for t in rest:
        for number, score, price in t.path:
            if score < limits[number]:
                break
            reach[number] += 1
            cost += price
        else:
            lost += t.lost
            if t.won:
                wins.append(t.mods)
    used = max([i + 1 for i, n in enumerate(reach) if n >= len(rest) * 0.005] or [1])
    return Plan(steps[:used], limits[:used], [n / len(rest) for n in reach[:used]], len(wins) / len(rest), cost / len(rest), lost / len(rest), wins)


def race(plans, judge, values, runs, keep):
    """The plans judged with this many runs, without spending them on the weak ones: all get an eighth of the runs, the best by
    any of the values (higher is better) half, and the best of those all of them. keep: how many stay per value at the end."""
    for part in (8, 2):
        if len(plans) > keep:
            judged, plans = [judge(steps, runs // part) for steps in plans], {}
            for value in values:
                for plan in sorted(judged, key=value, reverse=True)[:keep * part // 2]:
                    plans[tuple(s.name for s in plan.steps)] = plan.steps
            plans = list(plans.values())
    return [judge(steps, runs) for steps in plans]


def search(tools, goal, budget):
    """The best plans, highest chance first, each cheaper than the one before."""
    good, start = tools.judge.good(goal), tools.item["mods"]
    tools.good = good
    steps, floor = tools.every(budget), tools.worth(start) - 15
    worth, lost = tools.worth, LOST

    def grow(plan, first, last):
        """More of the runs of one plan: the items, which go on, how many used the last step, sums of success and score."""
        (_, items, _, going), step, results, active, used, wins, hope = plan
        for mods, on in zip(items[first:last], going[first:last]):
            after = step.act(mods) if on else None
            if after is not None:
                mods, used = after, used + 1
            score, won = worth(mods), good(mods)
            results.append(mods)
            active.append(on and not won and score != lost)
            wins += won
            hope += max(floor, min(goal, score))
        return plan[0], step, results, active, used, wins, hope

    def best(grown, most):
        """The best for several prices of one point of score, so that cheap and expensive plans both survive."""
        kept = {}
        spent = lambda g: g[0][2] + g[1].cost * g[4] / len(g[2])
        for rate in (0.0, 0.005, 0.02, 0.08):
            for value in (lambda g: g[6] / len(g[2]), lambda g: 100 * g[5] / len(g[2])):
                for g in heapq.nsmallest(most, grown, key=lambda g: rate * spent(g) - value(g)):
                    kept.setdefault(tuple(s.name for s in g[0][0] + (g[1],)), g)
        return list(kept.values())
    beam, candidates = [((), [start] * PARTICLES, 0.0, (True,) * PARTICLES)], []
    for _ in range(LENGTH):
        # every step gets a few runs, only the promising ones get the rest
        few = PARTICLES // 5
        grown = [g for g in (grow((plan, step, [], [], 0, 0, 0.0), 0, few) for plan in beam for step in steps) if g[4]]
        grown = [grow(g, few, PARTICLES) for g in best(grown, 2 * WIDTH)]
        grown = [g for g in grown if g[4] >= PARTICLES * 0.02 and g[0][2] + g[1].cost * g[4] / PARTICLES <= budget]
        plan = lambda g: (g[0][0] + (g[1],), g[2], g[0][2] + g[1].cost * g[4] / PARTICLES, g[3])
        candidates += [(g[5] / PARTICLES, plan(g)[2], plan(g)[0]) for g in grown if g[5]]
        beam = [plan(g) for g in best(grown, WIDTH // 2 + 1)]
    # the promising ones again, with gates and more runs
    chosen = {}
    for share in (0.05, 0.15, 0.4, 1.0):
        fit = [c for c in candidates if c[1] <= budget * share]
        for c in sorted(fit, key=lambda c: (-c[0], c[1]))[:20] + sorted(fit, key=lambda c: c[1] / c[0])[:20]:
            chosen[tuple(s.name for s in c[2])] = c[2]
    value = lambda p: p.chance * budget - p.cost
    values = value, lambda p: (p.chance, -p.cost), lambda p: -p.cost / max(p.chance, 0.01)
    plans = race(list(chosen.values()), lambda steps, runs: judge_plan(steps, tools, start, goal, budget, runs), values, FINAL // 5, 8)
    if not plans:
        return []
    picked = [max(plans, key=v) for v in values]
    picked = {tuple(s.name for s in p.steps): p for p in picked if p.chance >= LEAST}
    final = [judge_plan(p.steps, tools, start, goal, budget, FINAL) for p in picked.values()]
    return sorted((p for p in final if p.chance >= LEAST), key=value, reverse=True)


def report(plans, start, goal, budget, confirmed):
    title = "Plans of up to %d steps with every orb, omen, essence, bone and reforging material" % LENGTH
    if not plans:
        return ["%s, up to %g ex: none reaches the goal in %.0f%% of the tries or more." % (title, budget, LEAST * 100)]
    lines = ["%s, if reaching the goal is worth %g ex to you (best first)." % (title, budget),
             "Stop when the goal is reached (score %+g), when something needed is lost, or below the score a step asks for:" % goal]
    for number, plan in enumerate(plans):
        lines.append("  %s: %.0f%% reach the goal | ~%.0f ex on average, at most %.0f | ~%.0f ex per success | needed modifier lost: %.0f%%%s" % (
            "ABC"[number], plan.chance * 100, plan.cost, sum(s.cost for s in plan.steps), plan.cost / plan.chance if plan.chance else 0,
            plan.lost * 100, " | PoB check %d of %d" % confirmed[number][:2] if confirmed[number][1] else ""))
        for i, (step, gate, reach) in enumerate(zip(plan.steps, plan.gates, plan.reach)):
            asks = "" if i == 0 else " | only with a score of %+.1f or more" % gate if gate > LOST else ""
            lines.append("     %d. %s (~%.0f ex)%s | %.0f%% of the tries get here" % (i + 1, step.name, step.cost, asks, reach * 100))
        finds = collections.Counter(" / ".join(m.lines) for mods in plan.wins for m in mods if m not in start)
        lines += ["     what the successes found: " + "; ".join("%s (%.0f%%)" % (name, 100 * n / len(plan.wins)) for name, n in finds.most_common(5))]
    return lines + ["A plan is a guide: after each step run craft_odds again on the changed item, because the best next step depends on it."]
