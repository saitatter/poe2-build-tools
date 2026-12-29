"""Rules learned from what was really sold: which items go for more or less than similar ones are listed for, and which do not sell.

They are worked out again from the ledger (sales.py) every time, greedily: the condition (kind, rarity, price range or modifier, or two
of them) whose sales differ most from all the others becomes a rule, its sales are set aside, and the next one is looked for.
With few sales a rule is a hint, not a fact: every rule says how many sales it rests on.
"""
import collections, math, re, statistics, time

LEAST = 3        # sales or listings a rule needs
DIFFERENT = 0.2  # how far from the rest (as a ratio) a group must be
AGREE = 2 / 3    # the part of its sales that must differ in the same direction
STALE = 7 * 86400  # a listing this old counts as not sold
MOST = 8


def template(mod):
    """A modifier without its numbers: "+32(30-35) to maximum Life" -> "+# to maximum life"."""
    return re.sub(r"-?\d+(?:\.\d+)?", "#", re.sub(r"\(-?[\d.]+--?[\d.]+\)", "", mod)).lower().strip()


def band(price):
    return "under 10 ex" if price < 10 else "10 to 100 ex" if price < 100 else "over 100 ex"


def conditions(row):
    """What is true of a ledger row: {(kind, value)}."""
    found = {("class", row.get("class")), ("rarity", row.get("rarity"))}
    if row.get("guess"):
        found.add(("price", band(row["guess"])))
    if row.get("corrupted"):
        found.add(("corrupted", "yes"))
    found.update(("mod", template(m)) for m in row.get("mods", ()))
    return {c for c in found if c[1]}


def words(when):
    say = {"class": "%s", "rarity": "%s items", "price": "estimated %s", "corrupted": "corrupted", "mod": "with \"%s\""}
    return ", ".join(say[kind] % value if "%s" in say[kind] else say[kind] for kind, value in sorted(when))


def _groups(rows):
    """{condition or pair of conditions: rows}"""
    found = collections.defaultdict(list)
    for row in rows:
        true = sorted(conditions(row))
        for n, first in enumerate(true):
            found[(first,)].append(row)
            for second in true[n + 1:]:
                if first[0] != second[0] or first[0] == "mod":
                    found[(first, second)].append(row)
    return found


def _greedy(rows, judge):
    """judge(group, rest) -> (score, rule) or None. The best one is taken and its rows are set aside, again and again."""
    left, rules = list(rows), []
    while len(left) >= LEAST and len(rules) < MOST:
        best = None
        for when, group in sorted(_groups(left).items()):  # sorted: the simpler condition wins a tie
            if len(group) < LEAST:
                continue
            inside = {id(r) for r in group}
            scored = judge(group, [r for r in rows if id(r) not in inside])
            if scored and (best is None or (scored[0], -len(when)) > (best[0], -len(best[1]))):
                best = scored[0], when, scored[1], inside
        if best is None:
            break
        rules.append(dict(best[2], when=list(best[1])))
        left = [r for r in left if id(r) not in best[3]]
    return rules


def price_rules(rows):
    """[{"when", "kind": "price", "factor", "sales"}]: factor = what they brought, as a share of the estimate."""
    sold = [r for r in rows if r["state"] == "sold" and r.get("guess") and r.get("got")]
    ratio = lambda row: math.log(row["got"] / row["guess"])

    def judge(group, rest):
        usual = statistics.median(map(ratio, rest)) if rest else 0.0
        middle = statistics.median(map(ratio, group))
        away = middle - usual
        # a rule has to correct the estimate: a group that sells for what it says is not worth telling
        if abs(math.exp(middle) - 1) < DIFFERENT or abs(math.exp(away) - 1) < DIFFERENT or sum((ratio(r) - usual) * away > 0 for r in group) < AGREE * len(group):
            return None
        return abs(away) * math.sqrt(len(group)), {"kind": "price", "factor": math.exp(middle), "sales": len(group)}

    return _greedy(sold, judge)


def unsold_rules(rows, now=None):
    """[{"when", "kind": "unsold", "unsold", "of"}]: groups that mostly stay unsold, more often than the rest."""
    now = now or time.time()
    failed = lambda r: r["state"] == "withdrawn" or r["state"] == "listed" and now - r["since"] > STALE
    # what the program took for taken back says nothing about the price: it may have been moved or worn
    decided = [r for r in rows if (r["state"] == "sold" or failed(r)) and not r.get("auto")]

    def judge(group, rest):
        share = sum(map(failed, group)) / len(group)
        usual = sum(map(failed, rest)) / len(rest) if rest else 0.0
        if share < 0.75 or share - usual < 0.25:
            return None
        return (share - usual) * math.sqrt(len(group)), {"kind": "unsold", "unsold": sum(map(failed, group)), "of": len(group)}

    return _greedy(decided, judge)


def infer(rows, now=None):
    return price_rules(rows) + unsold_rules(rows, now)


def say(rule):
    if rule["kind"] == "price":
        return "%s: sold for %.0f%% of the estimate (%d sales)" % (words(rule["when"]), rule["factor"] * 100, rule["sales"])
    return "%s: %d of %d did not sell" % (words(rule["when"]), rule["unsold"], rule["of"])


def matching(rules, row):
    """The rules that hold for a row; of the price rules only the first, which is the strongest."""
    true = conditions(row)
    found = [r for r in rules if set(map(tuple, r["when"])) <= true]
    price = [r for r in found if r["kind"] == "price"][:1]
    return price + [r for r in found if r["kind"] == "unsold"]
