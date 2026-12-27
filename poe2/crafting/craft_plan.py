"""Plans of several crafting steps for a Rare item: every orb, omen, essence, bone and reforging material that applies.

Used by crafting.py. A plan is a fixed list of steps; it ends early when the goal is reached or when something needed
is lost. Plans are grown step by step on simulated items, the promising ones are kept and simulated again with more runs.

Rules (sources in crafting-knowledge.md): a bone on a full item removes a random modifier, of one side only with a
Necromancy omen; one of three revealed modifiers is chosen; an item holds one desecrated and one essence modifier.
"""
import collections, itertools

LORDS = {"ulaman": "Omen of the Sovereign", "amanamu": "Omen of the Liege", "kurgal": "Omen of the Blackblooded"}
SIDES = {"Prefix": "Sinistral", "Suffix": "Dextral"}
GRADES = (("", 0), ("Greater ", 35), ("Perfect ", 50))
REVEALED = (0.8, 0.15, 0.05)  # chance of 1, 2, 3 desecrated-only modifiers among the options (craftofexile.com)
BONES = {"Jewel": "Cranium", "Amulet": "Collarbone", "Ring": "Collarbone", "Belt": "Collarbone", "Helmet": "Rib", "Gloves": "Rib",
         "Boots": "Rib", "Body Armour": "Rib", "Shield": "Rib", "Buckler": "Rib", "Focus": "Rib"}  # the others: Jawbone
METALS = {"Jawbone": ("Crimson Iron", "Sanguine Iron", "Sovereign Iron"), "Rib": ("Scarlet Hide", "Incurable Hide", "Undying Hide"),
          "Collarbone": ("Vermilion Gold", "Auric Gold", "Eternal Gold")}
PARTICLES, WIDTH, LENGTH, FINAL = 150, 16, 5, 4000
LOST = -1000.0

# act(mods) -> new modifiers, or None when the step cannot be used on them
Step = collections.namedtuple("Step", "name cost act")


class Steps:
    def __init__(self, item, judge, bench, known):
        self.item, self.judge, self.bench, self.known, self.random = item, judge, bench, known, bench.random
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

    def every(self, budget):
        """Every step whose currency has a known price within the budget."""
        found = []

        def step(act, *names, count=1):
            prices = [self.known.get(name.lower()) for name in names]
            if None not in prices and sum(prices) * count <= budget:
                found.append(Step(("%d x " % count if count > 1 else "") + " + ".join(names), sum(prices) * count, act))
        for grade, minimum in GRADES:
            step(self.chaos(minimum), grade + "Chaos Orb")
            step(self.exalt(minimum), grade + "Exalted Orb")
            step(self.chaos(minimum, lowest=True), grade + "Chaos Orb", "Omen of Whittling")
            for side, omen in SIDES.items():
                step(self.chaos(minimum, side), grade + "Chaos Orb", "Omen of %s Erasure" % omen)
                step(self.exalt(minimum, side), grade + "Exalted Orb", "Omen of %s Exaltation" % omen)
        step(self.remove, "Orb of Annulment")
        step(lambda mods: self.remove(mods, made="desecrated"), "Orb of Annulment", "Omen of Light")
        for side, omen in SIDES.items():
            step(lambda mods, side=side: self.remove(mods, side), "Orb of Annulment", "Omen of %s Annulment" % omen)
        for name, essence in self.item["essences"]:
            step(self.essence(essence, None), name)
            for side, omen in SIDES.items():
                step(self.essence(essence, side), name, "Omen of %s Crystallisation" % omen)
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


def search(tools, goal, budget):
    """The best plans, highest chance first, each cheaper than the one before."""
    good, start = tools.judge.good(goal), tools.item["mods"]
    steps, floor = tools.every(budget), tools.worth(start) - 15
    beam, candidates = [((), [start] * PARTICLES, 0.0, (True,) * PARTICLES)], []
    for _ in range(LENGTH):
        grown = []
        for done, items, cost, going in beam:
            for step in steps:
                results, used, active = [], 0, []
                for mods, on in zip(items, going):
                    after = step.act(mods) if on else None
                    used += after is not None
                    mods = mods if after is None else after
                    results.append(mods)
                    active.append(on and not good(mods) and tools.worth(mods) != LOST)
                total = cost + step.cost * used / PARTICLES
                if used < PARTICLES * 0.02 or total > budget:
                    continue
                chance = sum(map(good, results)) / PARTICLES
                hope = sum(max(floor, min(goal, tools.worth(m))) for m in results) / PARTICLES
                grown.append((done + (step,), results, total, tuple(active), chance, hope))
        candidates += [(g[4], g[2], g[0]) for g in grown if g[4]]
        # kept: the best for several prices of one point of score, so that cheap and expensive plans both survive
        beam, seen = [], set()
        for rate in (0.0, 0.005, 0.02, 0.08):
            for value in (lambda g: g[5], lambda g: g[4] * 100):
                for g in sorted(grown, key=lambda g: rate * g[2] - value(g))[:WIDTH // 2 + 1]:
                    names = tuple(s.name for s in g[0])
                    if names not in seen:
                        seen.add(names)
                        beam.append(g[:4])
    # the promising ones again, with gates and more runs
    chosen = {}
    for share in (0.05, 0.15, 0.4, 1.0):
        fit = [c for c in candidates if c[1] <= budget * share]
        for c in sorted(fit, key=lambda c: (-c[0], c[1]))[:20] + sorted(fit, key=lambda c: c[1] / c[0])[:20]:
            chosen[tuple(s.name for s in c[2])] = c[2]
    plans = [judge_plan(s, tools, start, goal, budget, FINAL // 5) for s in chosen.values()]
    if not plans:
        return []
    value = lambda p: p.chance * budget - p.cost
    picked = [max(plans, key=value), max(plans, key=lambda p: (p.chance, -p.cost)), min(plans, key=lambda p: p.cost / max(p.chance, 0.01))]
    picked = {tuple(s.name for s in p.steps): p for p in picked if p.chance}
    return sorted((judge_plan(p.steps, tools, start, goal, budget, FINAL) for p in picked.values()), key=value, reverse=True)


def report(plans, start, goal, budget, confirmed):
    title = "Plans of up to %d steps with every orb, omen, essence, bone and reforging material" % LENGTH
    if not plans:
        return ["%s, up to %g ex: none reaches the goal." % (title, budget)]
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
