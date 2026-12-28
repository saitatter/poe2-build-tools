"""The searches sent to the trade site for one kind of item, from what its modifiers are worth."""
import copy, math, re

from poe2.trade.kinds import ARMOUR, ATTACKS, KINDS

MAX_MODS = 5
# The site gives a query 200 points when logged in: 54 for a weighted group, 4 per modifier, about 14 for the
# other filters used here (numbers from PoB's TradeQueryGenerator). Without a login even 3 modifiers are too many.
WEIGHTED_MODS = 33
RES = "pseudo.pseudo_total_elemental_resistance"
SPIRIT = "explicit.stat_3981240776"
MOVE = "explicit.stat_2250533757"


def weighted_query(name, full, worn, needs, level, budget):
    """One search for the highest total value, the way PoB's own trade search does it. The sum of single modifiers is
    lower than what they do together, so half of the worn item's value is asked for."""
    must = required(name, needs) if needs else []
    chosen = full[:WEIGHTED_MODS - len(must)]
    return {"status": {"option": "securable"},
            "stats": [{"type": "weight", "value": {"min": round(max(0, worn) / 2, 2)},
                       "filters": [{"id": w[1], "value": {"weight": round(w[2], 4)}} for w in chosen]},
                      {"type": "and", "filters": must}],
            "filters": {"type_filters": {"filters": {"category": {"option": KINDS[name].category}}},
                        "req_filters": {"filters": {"lvl": {"max": level}}},
                        "trade_filters": {"filters": {"price": {"max": budget}}}}}


def overlooked(name, full, weighted, needs, level, budget):
    """A search for the strongest modifier missing from the common ones, if it can compete with the best common one."""
    common = {w[1] for w in weighted}
    new = next((w for w in full if w[1] not in common and "|" not in w[1]), None)  # "stat|choice": only on uniques
    if not new or not weighted or new[3] < weighted[0][3] * 0.7:
        return []
    query = weighted_query(name, full, 0, needs, level, budget)
    query["stats"] = [{"type": "and", "filters": query["stats"][1]["filters"] + [{"id": new[1]}]}]
    return [("best " + new[0], query, {"stat." + new[1]: "desc"})]


def required(name, needs):
    """Filters for what a replacement must bring so that nothing worn now stops working."""
    res = int(needs["res"]) - (18 if name in ARMOUR else 0)  # one rune can make up for this much
    must = [{"id": RES, "value": {"min": res}}] if res >= 1 else []
    for r, value in needs.get("low", {}).items():
        value = int(value) - (18 if name in ARMOUR else 0)
        if value >= 1:
            must.append({"id": "pseudo.pseudo_total_%s_resistance" % r, "value": {"min": value}})
    if needs["spirit"] and name == "body":
        must.append({"id": SPIRIT, "value": {"min": int(needs["spirit"])}})
    if needs["attribute"]:
        must.append({"id": needs["attribute"][0], "value": {"min": needs["attribute"][1]}})
    if needs["move"] >= 1:
        must.append({"id": MOVE, "value": {"min": int(needs["move"])}})
    return must


def queries(name, weighted, needs, level, budgets):
    """Searches in shapes the site accepts without a login (it refuses weighted ones as too complex)."""
    must = required(name, needs)
    if name == "jewel":
        return jewel_queries(weighted, level, budgets)
    # single resistances are covered by the total above, movement speed by its own minimum
    useful = [w for w in weighted if w[1] != MOVE and not re.search("(Fire|Cold|Lightning) Resistance", w[0])]
    useful = useful[:MAX_MODS] + [w for w in useful[MAX_MODS:] if w[0].endswith("to maximum Life")]
    if not useful:
        raise ValueError("PoB sees no value in any known modifier for this slot")

    def wanted(share):
        return [{"id": i, "value": {"min": max(1, int(share * score / weight))}} for _, i, weight, score in useful]

    limits = {"lvl": {"max": level}}
    if name in ARMOUR:  # elsewhere there are no attribute requirements and the filter drops everything
        limits.update({a: {"max": v} for a, v in needs["have"].items()})

    def query(share, price, sort=None):
        filters = {"type_filters": {"filters": {"category": {"option": KINDS[name].category}}},
                   "req_filters": {"filters": limits},
                   "trade_filters": {"filters": {"price": {"max": price}}}}
        found = {"status": {"option": "securable"}, "filters": filters,
                 "stats": [{"type": "and", "filters": must + ([wanted(share)[sort]] if sort is not None else [])},
                           {"type": "count", "value": {"min": min(3, len(useful))}, "filters": wanted(share)}]}
        if needs["spirit"] and name == "amulet":
            found["type"] = needs["base"]  # its implicit spirit keeps a reservation running
        return found

    def best(place, budget):
        label = re.sub(r"^\S*\d\S*( to \d+)? (to )?", "", useful[place][0]).replace("Adds 2 to 40 ", "")
        return ("best %s up to %d ex" % (label, budget), query(0.6, budget, place), {"stat." + useful[place][1]: "desc"})

    found = [best(0, b) for b in budgets]
    if len(useful) > 1:
        found.append(best(1, budgets[-1]))  # the top modifier alone would hide items strong in the second one
    found.append(("cheapest with 3 good modifiers", query(0.5, budgets[-1]), {"price": "asc"}))
    return found


def price_steps(usual, highest):
    """The usual price limits below the highest one, the highest, and steps between them where the gap is wide: a search shows only
    its strongest results, which all cost close to its limit, so everything in a wide gap would stay unseen."""
    steps = [b for b in usual if b < highest]
    if steps:
        gap = highest / steps[-1]
        parts = max(1, math.ceil(math.log(gap) / math.log(4)))
        steps += [int(round(steps[-1] * gap ** (n / parts))) for n in range(1, parts)]
    return steps + [int(highest)]


def weapon_queries(name, full, worn, level, budgets, exists=lambda stat: stat.startswith("explicit.")):
    """Attack weapons: the site knows their own damage, so that is asked for, measured against the weapon worn now.
    full: every modifier with its worth, best first; worn: (DPS, physical DPS), zeros if another kind of weapon is worn;
    exists: whether the site has a modifier id."""
    dps, physical = worn

    def query(equipment=None, stat=None, price=None):
        stats = [{"type": "and", "filters": []}]
        if stat:  # the same modifier has another id when it is fractured or desecrated
            stats.append({"type": "count", "value": {"min": 1}, "filters": [
                {"id": source + stat[1][len("explicit"):], "value": {"min": max(1, int(stat[3] / stat[2] / 2))}}
                for source in ("explicit", "fractured", "desecrated") if exists(source + stat[1][len("explicit"):])]})
        filters = {"type_filters": {"filters": {"category": {"option": KINDS[name].category}}},
                   "req_filters": {"filters": {"lvl": {"max": level}}},
                   "trade_filters": {"filters": {"price": {"max": price or budgets[-1]}}}}
        if equipment:
            filters["equipment_filters"] = {"filters": {k: {"min": int(v)} for k, v in equipment.items()}}
        return {"status": {"option": "securable"}, "filters": filters, "stats": stats}

    cheap, by_dps = {"price": "asc"}, {"dps": "desc"}
    # damage, speed and critical chance are part of the weapon's DPS or close to it; what is left is worth its own search
    extra = [w for w in full if w[1].startswith("explicit.") and not re.search("Damage|Attack Speed|Critical|Accuracy|Leech", w[0])][:2]
    found = []
    if dps:
        found += [("dps %d+" % (dps * share), query({"dps": dps * share}), cheap) for share in (1.0, 1.25)]
    found += [("%s%s" % (w[0], ", dps %d+" % (dps * 0.8) if dps else ""), query({"dps": dps * 0.8} if dps else None, w), cheap if dps else by_dps)
              for w in extra]
    if physical > dps * 0.3:
        found.append(("physical dps %d+" % (dps * 0.8), query({"pdps": dps * 0.8}), cheap))
    return found + [("best dps up to %d ex" % b, query(price=b), by_dps) for b in budgets]


def plain_queries(name, level, budgets):
    """For what the build cannot use, so nothing says which modifiers are good: the strongest weapons, or the cheapest items."""
    if name in ATTACKS:
        return rare_only(weapon_queries(name, [], (0, 0), level, budgets))
    query = weighted_query(name, [], 0, None, level, budgets[-1])
    query["stats"] = [{"type": "and", "filters": []}]
    return [("cheapest", query, {"price": "asc"})]


def jewel_queries(weighted, level, budgets):
    """Jewels have few modifiers and narrow rolls: ask for three useful ones of any size and let PoB rank them."""
    useful = [w for w in weighted if w[3] >= 0.8] or weighted
    if not useful:
        raise ValueError("PoB sees no value in any known modifier for this slot")

    def query(price, first=()):
        return {"status": {"option": "securable"},
                "stats": [{"type": "and", "filters": [{"id": i} for i in first]},
                          {"type": "count", "value": {"min": min(3, len(useful))}, "filters": [{"id": w[1]} for w in useful]}],
                "filters": {"type_filters": {"filters": {"category": {"option": KINDS["jewel"].category}}},
                            "req_filters": {"filters": {"lvl": {"max": level}}},
                            "trade_filters": {"filters": {"price": {"max": price}}}}}

    top = useful[0]
    found = [("3 good modifiers up to %d ex" % b, query(b), {"price": "desc"}) for b in budgets]
    found += [("best %s up to %d ex" % (re.sub(r"^\S*\d\S* ", "", top[0]), b), query(b, [top[1]]), {"stat." + top[1]: "desc"})
              for b in budgets[:2]]
    return found + [("cheapest with 3 good modifiers", query(budgets[-1]), {"price": "asc"})]


def restrict(found, options, market, item_class, wide=True):
    """Narrow the searches to what the user asked for: a base, modifiers, energy shield or evasion on the item.

    wide adds searches for just that, without other good modifiers."""
    options = {k: v for k, v in (options or {}).items() if v}
    if not options:
        return found
    required = []
    for mod in options.get("require", []):
        ids, _ = market.filters({"class": item_class, "mods": [mod]})
        if not ids:
            raise ValueError("the trade site has no modifier like: " + mod)
        required.append({"id": ids[0][0], "value": {} if ids[0][1] is None else {"min": ids[0][1]}})
    armour = {key: {"min": options[name]} for key, name in (("es", "min_es"), ("ev", "min_ev")) if options.get(name)}

    def narrow(query):
        query = copy.deepcopy(query)
        next(g for g in query["stats"] if g["type"] == "and")["filters"] += required
        for group in query["stats"]:
            if group["type"] == "weight":  # every filter costs part of what the site allows
                del group["filters"][WEIGHTED_MODS - len(query["stats"][1]["filters"]) - len(armour) - bool(options.get("base")):]
        if options.get("base"):
            query["type"] = options["base"]
            limits = query["filters"].get("req_filters", {}).get("filters", {})
            for a in ("str", "dex", "int"):  # PoB reports missing attributes; the site would just show nothing
                limits.pop(a, None)
        if armour:
            query["filters"].setdefault("equipment_filters", {"filters": {}})["filters"].update(armour)
        return query

    narrowed = [(label, narrow(query), sort) for label, query, sort in found]
    if not wide:
        return narrowed
    # what was asked for may never come with three other good modifiers (hybrid armour has modifiers of its own)
    plain = copy.deepcopy(narrowed[-1][1])
    plain["stats"] = plain["stats"][:1]
    plain["filters"]["trade_filters"] = {"filters": {"price": {"max": max(
        q["filters"]["trade_filters"]["filters"]["price"]["max"] for _, q, _ in narrowed)}}}
    alone = [("cheapest with what you asked for", plain, {"price": "asc"})]
    alone += [("most " + label, plain, {key: "desc"}) for key, label in (("es", "energy shield"), ("ev", "evasion"))
              if key in armour]
    return alone + ([] if armour else narrowed)


def rare_only(asked):
    """Without uniques: many copies of the same one otherwise fill the first results of a search by bow DPS."""
    for _, query, _ in asked:
        query["filters"].setdefault("type_filters", {"filters": {}})["filters"]["rarity"] = {"option": "nonunique"}
    return asked
