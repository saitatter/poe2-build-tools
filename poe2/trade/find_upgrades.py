"""Find upgrades for one or more equipment slots on the official trade site and rank them with Path of Building.

Usage: python -m poe2.trade.find_upgrades SLOT... [--budgets 20,150,1000] [--build NAME] [--level N] [--replay] [--fresh] [--no-wait] [--login | --no-login]
       [--base "Kamasan Tiara"] [--require "3% increased Attack Speed"]... [--min-es N] [--min-ev N]
SLOT: helmet, body, gloves, boots, amulet, ring, belt, quiver, bow, jewel. Several slots end with a summary of
where the exalted do most; two take about 5 minutes because requests are paced.
PoB first measures what each modifier is worth on this character; the site is then searched for the best of them, and
every listing found is equipped in PoB. An upgrade must keep resistances, attribute requirements, spirit, movement speed and
enough charm slots; empty armour sockets are also tried with a Greater resistance rune. Listings under 30 minutes
old are reused instead of searching again.
--require takes a modifier as written on an item; its number is the least accepted. After a rate limit the search
waits and goes on by itself, unless --no-wait. --login sends the searches with the login made in PoB (default:
"trade_login" in config.json): the site then accepts one search by total value instead of several by single modifiers. data/upgrades_report.html lists the results with short links.
Read-only: it only searches; buying is up to the player. Raw listings are kept in data/upgrades_SLOT.json.
"""
import argparse, copy, os, re, sys, time
import xml.etree.ElementTree as ET

from poe2.core import config, pob_engine
from poe2.trade import report
from poe2.trade.listings import item_link, mods, pob_text, query_link, search
from poe2.trade.market import CATEGORIES, Market, MarketError, ROOT
from poe2.core.measure import CAP, gains, measure, problems

SLOTS = {  # name -> (item class, PoB slots, base used when nothing is worn)
    "helmet": ("Helmets", "Helmet", None), "body": ("Body Armours", "Body Armour", None),
    "gloves": ("Gloves", "Gloves", None), "boots": ("Boots", "Boots", None), "amulet": ("Amulets", "Amulet", None),
    "ring": ("Rings", "Ring 1,Ring 2", None), "belt": ("Belts", "Belt", None), "quiver": ("Quivers", "Weapon 2", None),
    "bow": ("Bows", "Weapon 1", None), "jewel": ("Jewels", "jewel", "Emerald"),
}
COMMON = ["+80 to maximum Life", "+30% to Fire Resistance", "+30% to Cold Resistance", "+30% to Lightning Resistance",
          "+15% to Chaos Resistance", "+20 to Dexterity", "+20 to Strength", "+20 to Intelligence"]
ATTACK = ["Adds 8 to 14 Physical Damage to Attacks", "Adds 2 to 40 Lightning Damage to Attacks",
          "Adds 12 to 20 Cold Damage to Attacks", "Adds 14 to 22 Fire Damage to Attacks"]
CRIT = ["30% increased Critical Hit Chance", "30% increased Critical Damage Bonus"]
ARMOUR = ["+100 to Evasion Rating", "60% increased Evasion Rating"]
# modifiers worth weighing, with a usual roll
MODS = {
    "helmet": COMMON + ARMOUR + ["30% increased Critical Hit Chance", "+200 to Accuracy Rating"],
    "body": COMMON + ARMOUR + ["+40 to Spirit"],
    "gloves": COMMON + ARMOUR + ATTACK + ["10% increased Attack Speed", "30% increased Critical Damage Bonus",
                                          "+200 to Accuracy Rating"],
    "boots": COMMON + ARMOUR + ["30% increased Movement Speed"],
    "amulet": COMMON + CRIT + ["+2 to Level of all Projectile Skills", "+40 to Spirit", "+10 to all Attributes",
                               "+12% to all Elemental Resistances", "6% increased maximum Life",
                               "30% increased Evasion Rating"],
    "ring": COMMON + ATTACK + ["+12% to all Elemental Resistances", "25% increased Lightning Damage",
                               "+200 to Accuracy Rating"],
    "belt": COMMON,
    "quiver": ATTACK + ["+2 to Level of all Projectile Skills", "12% increased Attack Speed",
                        "30% increased Critical Hit Chance for Attacks",
                        "30% increased Critical Damage Bonus for Attack Damage", "40% increased Damage with Bow Skills"],
    "jewel": ["15% increased Attack Damage", "12% increased Elemental Damage", "12% increased Lightning Damage",
              "4% increased Attack Speed", "4% increased Attack Speed with Bows", "15% increased Damage with Bows",
              "12% increased Projectile Damage", "12% increased Critical Hit Chance",
              "15% increased Critical Damage Bonus", "2% increased maximum Life", "15% increased Evasion Rating"],
}
MAX_MODS = 5
# names of the slots in PoB's own table of modifiers
POB_CATEGORIES = {"helmet": "Helmet", "body": "Chest", "gloves": "Gloves", "boots": "Boots", "amulet": "Amulet",
                  "ring": "Ring", "belt": "Belt", "quiver": "Quiver", "bow": "Bow", "jewel": "BaseJewel"}
# The site gives a query 200 points when logged in: 54 for a weighted group, 4 per modifier, about 14 for the
# other filters used here (numbers from PoB's TradeQueryGenerator). Without a login even 3 modifiers are too many.
WEIGHTED_MODS = 33
REUSE_MINUTES = 30
PATIENCE = 3600  # seconds the command line may wait for rate limits, in total
OPTIONS = ("base", "require", "min_es", "min_ev")
ARMOUR_SLOTS = ("helmet", "body", "gloves", "boots")
RUNES = {"Greater Desert Rune": "+18% to Fire Resistance", "Greater Glacial Rune": "+18% to Cold Resistance",
         "Greater Storm Rune": "+18% to Lightning Resistance"}
RES = "pseudo.pseudo_total_elemental_resistance"
SPIRIT = "explicit.stat_3981240776"
MOVE = "explicit.stat_2250533757"


def weights(engine, xml, market, name):
    """What modifiers are worth, measured on an otherwise empty item of the worn base.

    Returns [(modifier, trade stat id, score per point, score of a usual roll)], best first, and what a replacement
    must bring: {"res": total elemental resistance, "spirit": amount, "move": movement speed, "base": worn base}.
    """
    item_class, slots, default = SLOTS[name]
    _, worn = measure(engine, xml, [], slots)
    slot, (_, base) = sorted(worn.items())[0]
    base = base or default
    if not base:
        raise ValueError("nothing is worn in %s, so there is no base to measure with" % slot)
    blank = "Rarity: Rare\nBlank\n%s\nItem Level: 80\nImplicits: 0" % base
    results, _ = measure(engine, xml, [blank] + [blank + "\n" + m for m in MODS[name]], slots)
    if (1, slot) not in results:
        raise ValueError("PoB cannot equip a %s in %s" % (base, slot))
    slot = least_needed(results, worn)
    old, empty = results[0, slot], results[1, slot]
    needs = {"res": sum(max(0, old[r] - empty[r]) for r in ("fire", "cold", "lightning")),
             "spirit": max(0, min(0, old["spirit"]) - empty["spirit"]), "base": base, "have": {a: int(old[a]) for a in ("str", "dex", "int")},
             "move": old["move"] - empty["move"] if name == "boots" else 0}
    # a resistance already under the cap has to be brought back by the replacement, not just left alone
    needs["low"] = {r: CAP - old[r] + max(0, old[r] - empty[r])
                    for r in ("fire", "cold", "lightning") if old[r] < CAP}
    needs["res"] += sum(CAP - old[r] for r in needs["low"])
    # attributes the worn item provides and something else needs (e.g. Dexterity on a quiver)
    lost = [a for a in ("str", "dex", "int") if old[a] - empty[a] >= 1]
    short = int(empty["short"] - old["short"])
    needs["attribute"] = None
    if short > 0 and len(lost) == 1:
        full = {"str": "Strength", "dex": "Dexterity", "int": "Intelligence"}[lost[0]]
        ids, _ = market.filters({"class": item_class, "mods": ["+20 to " + full]})
        needs["attribute"] = ids and (ids[0][0], short, full)
    found = []
    for index, mod in enumerate(MODS[name], 2):
        score = gains(results[index, slot], results[1, slot])[2]
        if mod.endswith("Movement Speed"):
            score += 15  # PoB gives speed no damage or defence value
        ids, _ = market.filters({"class": item_class, "mods": [mod]})
        if score > 0.05 and ids:
            found.append((mod, ids[0][0], score / ids[0][1], score))
    return sorted(found, key=lambda w: -w[3]), needs


def least_needed(results, worn):
    """The slot whose item gives the least resistance: of two rings, the one that is easier to replace. Asking for what
    the other one gives would hide good replacements; PoB checks every listing in both slots anyway."""
    def given(slot):
        return sum(max(0, results[0, slot][r] - results[1, slot][r]) for r in ("fire", "cold", "lightning"))
    return min((s for s in sorted(worn) if (1, s) in results), key=given)


def full_weights(engine, xml, name):
    """(list like the one from weights(), for every modifier PoB knows for this slot; score of the worn item).

    The list is empty if PoB lacks its table."""
    if not os.path.exists(os.path.join(pob_engine.INSTALL, "Data", "QueryMods.lua")):
        return [], 0
    known = [line.split("\t") for line in engine.run("mods.lua", xml, {
        "category": POB_CATEGORIES[name]}).splitlines()]
    _, slots, default = SLOTS[name]
    _, worn = measure(engine, xml, [], slots)
    slot, (_, base) = sorted(worn.items())[0]
    blank = "Rarity: Rare\nBlank\n%s\nItem Level: 80\nImplicits: 0" % (base or default)
    results, _ = measure(engine, xml, [blank] + [blank + "\n" + text for _, _, text in known], slots)
    found = []
    for index, (stat, value, text) in enumerate(known, 2):
        if (index, slot) in results:
            score = gains(results[index, slot], results[1, slot])[2] + 15 * text.endswith("Movement Speed")
            if score > 0.05:
                found.append((text, stat, score / float(value), score))
    return sorted(found, key=lambda w: -w[3]), gains(results[0, slot], results[1, slot])[2] if (1, slot) in results else 0


def weighted_query(name, full, worn, needs, level, budget):
    """One search for the highest total value, the way PoB's own trade search does it. The sum of single modifiers is
    lower than what they do together, so half of the worn item's value is asked for."""
    must = required(name, needs) if needs else []
    chosen = full[:WEIGHTED_MODS - len(must)]
    return {"status": {"option": "securable"},
            "stats": [{"type": "weight", "value": {"min": round(max(0, worn) / 2, 2)},
                       "filters": [{"id": w[1], "value": {"weight": round(w[2], 4)}} for w in chosen]},
                      {"type": "and", "filters": must}],
            "filters": {"type_filters": {"filters": {"category": {"option": CATEGORIES[SLOTS[name][0]]}}},
                        "req_filters": {"filters": {"lvl": {"max": level}}},
                        "trade_filters": {"filters": {"price": {"max": budget}}}}}


def overlooked(name, full, weighted, needs, level, budget):
    """A search for the strongest modifier missing from MODS, if it can compete with the best common one."""
    common = {w[1] for w in weighted}
    new = next((w for w in full if w[1] not in common), None)
    if not new or not weighted or new[3] < weighted[0][3] * 0.7:
        return []
    query = weighted_query(name, full, 0, needs, level, budget)
    query["stats"] = [{"type": "and", "filters": query["stats"][1]["filters"] + [{"id": new[1]}]}]
    return [("best " + new[0], query, {"stat." + new[1]: "desc"})]


def required(name, needs):
    """Filters for what a replacement must bring so that nothing worn now stops working."""
    res = int(needs["res"]) - (18 if name in ARMOUR_SLOTS else 0)  # one rune can make up for this much
    must = [{"id": RES, "value": {"min": res}}] if res >= 1 else []
    for r, value in needs.get("low", {}).items():
        value = int(value) - (18 if name in ARMOUR_SLOTS else 0)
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
    if name == "bow":  # the site can filter on the bow's own DPS
        from poe2.trade import find_bows
        return find_bows.queries(level, budgets)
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
    if name in ARMOUR_SLOTS:  # elsewhere there are no attribute requirements and the filter drops everything
        limits.update({a: {"max": v} for a, v in needs["have"].items()})

    def query(share, price, sort=None):
        filters = {"type_filters": {"filters": {"category": {"option": CATEGORIES[SLOTS[name][0]]}}},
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


def jewel_queries(weighted, level, budgets):
    """Jewels have few modifiers and narrow rolls: ask for three useful ones of any size and let PoB rank them."""
    useful = [w for w in weighted if w[3] >= 0.8] or weighted
    if not useful:
        raise ValueError("PoB sees no value in any known modifier for this slot")

    def query(price, first=()):
        return {"status": {"option": "securable"},
                "stats": [{"type": "and", "filters": [{"id": i} for i in first]},
                          {"type": "count", "value": {"min": min(3, len(useful))}, "filters": [{"id": w[1]} for w in useful]}],
                "filters": {"type_filters": {"filters": {"category": {"option": CATEGORIES["Jewels"]}}},
                            "req_filters": {"filters": {"lvl": {"max": level}}},
                            "trade_filters": {"filters": {"price": {"max": price}}}}}

    top = useful[0]
    found = [("3 good modifiers up to %d ex" % b, query(b), {"price": "desc"}) for b in budgets]
    found += [("best %s up to %d ex" % (re.sub(r"^\S*\d\S* ", "", top[0]), b), query(b, [top[1]]), {"stat." + top[1]: "desc"})
              for b in budgets[:2]]
    return found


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


def with_rune(item, rune):
    """(number of runes, PoB text) with every empty socket holding this rune; (0, None) if it has none."""
    empty = len(item.get("sockets", [])) - len(item.get("socketedItems", []))
    if empty <= 0 or item.get("corrupted"):
        return 0, None
    lines = pob_text(item).split("\n")
    at = next(n for n, line in enumerate(lines) if line.startswith("Implicits:"))
    lines[at] = "Implicits: %d" % (int(lines[at].split()[1]) + empty)
    lines[at + 1:at + 1] = ["{enchant}{rune}" + RUNES[rune]] * empty
    return empty, "\n".join(lines)


def variants(item, name):
    """(runes to add or "", PoB text): empty sockets of armour are also tried with a Greater resistance rune."""
    yield "", pob_text(item)
    for rune in RUNES if name in ARMOUR_SLOTS else ():
        count, text = with_rune(item, rune)
        if count:
            yield "%d x %s" % (count, rune), text


def steps(rows):
    """Cheapest first, keeping only items clearly better than every cheaper one, in score or in damage alone.

    Rows start with price, -score, index, slot, damage per skill. Each PoB slot has its own list, and an item
    shown for one ring or jewel slot is not shown for the other: it can only be worn once.
    """
    slots = sorted({r[3] for r in rows}, key=lambda s: min(r[1] for r in rows if r[3] == s))  # biggest gain first
    found, taken = [], set()
    for slot in slots:
        score = damage = -1000
        kept = []
        for row in sorted((r for r in rows if r[3] == slot and r[2] not in taken), key=lambda r: r[:3]):
            if not kept or -row[1] >= score + 2 or (sum(row[4]) / len(row[4]) >= damage + 2 and -row[1] >= score):
                kept.append(row)
                score, damage = max(score, -row[1]), max(damage, sum(row[4]) / len(row[4]))
        kept = kept[-5:] if len(slots) == 1 else kept[-3:]
        taken |= {r[2] for r in kept}
        found += kept
    return found


def rare_only(asked):
    """Without uniques: many copies of the same one otherwise fill the first results of a search by bow DPS."""
    for _, query, _ in asked:
        query["filters"].setdefault("type_filters", {"filters": {}})["filters"]["rarity"] = {"option": "nonunique"}
    return asked


def collect(engine, xml, name, budgets, level, replay, fresh, market, lines, options=None):
    """(listings, link to the weighted search) for the slot: saved ones if they answer the same question and are recent, or a new search."""
    raw = os.path.join(ROOT, "data", "upgrades_%s.json" % name)
    options = {k: v for k, v in (options or {}).items() if v}
    saved = market._load(raw)
    age = (time.time() - saved.get("time", 0)) / 60
    same = saved.get("level") == level and saved.get("budgets") == budgets and saved.get("league") == market.league
    same = same and saved.get("options", {}) == options
    if replay and not saved.get("listings"):
        raise ValueError("no saved listings for " + name)
    if replay or (same and age < REUSE_MINUTES and not fresh):
        lines.append("Saved listings%s, no new search" % (" from %d min ago" % age if saved.get("time") else ""))
        return saved["listings"], saved.get("weighted")
    weighted, needs = ([], None) if name == "bow" else weights(engine, xml, market, name)
    if weighted:
        lines.append("Worth most here (score for a usual roll): " + ", ".join(
            "%s = %.1f" % (m, score) for m, _, _, score in weighted))
        lines.append("A replacement has to bring: %d%% elemental resistance, %d spirit%s" % (
            needs["res"], needs["spirit"], ", %d %s" % needs["attribute"][1:] if needs["attribute"] else ""))

    class Log:
        @staticmethod
        def write(text):
            if text.strip():
                lines.append(text.strip())
                print(text.strip(), file=sys.stderr, flush=True)  # progress while the search runs
        flush = staticmethod(lambda: None)
    failed = []
    full, worn = full_weights(engine, xml, name)
    link = full and query_link(market, weighted_query(name, full, worn, needs, level, budgets[-1]), {"statgroup.0": "desc"})
    listings = {}
    if market.login and full:
        asked = [("highest total value up to %d ex" % b, weighted_query(name, full, worn, needs, level, b), {"statgroup.0": "desc"})
                 for b in sorted({budgets[0], budgets[-1]})]
        if name == "bow":  # its modifiers multiply each other, which a sum misses; the site knows the bow's own DPS
            asked = asked[-1:] + [q for q in queries(name, weighted, needs, level, budgets) if q[2] == {"dps": "desc"}]
            rare_only(asked)
        listings = search(market, restrict(asked, options, market, SLOTS[name][0], wide=False), Log, failed, most=20)
        if not listings:
            lines.append("Nothing found with the login, searching without it")
            market.login, failed = None, []
    asked = queries(name, weighted, needs, level, budgets) + overlooked(name, full, weighted, needs, level, budgets[-1])
    asked = restrict(rare_only(asked) if name == "bow" else asked, options, market, SLOTS[name][0])
    if not listings:
        listings = search(market, asked, Log, failed, most=10)
    if not listings:
        raise MarketError("\n".join(lines + ["no listings"]))
    # an unfinished search is kept for --replay but not reused as if it were complete
    market._save(raw, {"time": 0 if failed else time.time(), "level": level, "budgets": budgets,
                       "league": market.league, "options": options, "weighted": link or None, "listings": listings})
    return listings, link or None


def one_kind(entries):
    """A warning when copies of one item fill the search, because better ones may be hidden behind them."""
    names = [e["item"].get("name") if e["item"].get("rarity") == "Unique" else e["item"].get("baseType") or e["item"]["typeLine"] for e in entries]
    most = max(set(names), key=names.count) if names else None
    if len(names) >= 10 and names.count(most) > len(names) / 2:
        return ["WARNING: %d of %d listings are %s. The search may hide other items: narrow it with base or require." % (
            names.count(most), len(names), most)]
    return []


def left_out(rows, flawed, shown, owners, market):
    """The strongest listings that are not offered, and why. rows: (score, price, listing, slot, reasons)."""
    others = [(-r[1], r[0], owners[r[2] - 1][0], r[3], r[-1]) for r in flawed if owners[r[2] - 1][0]["id"] not in shown]
    others += [r for r in rows if r[2]["id"] not in shown]
    best, lines = {}, []
    for row in sorted(others, key=lambda r: -r[0]):
        best.setdefault(row[2]["id"], row)
    for score, price, entry, slot, why in list(best.values())[:3]:
        lines.append("  score %+.1f | ~%.0f ex | %s, %s in %s | %s | %s" % (score, price, entry["item"].get("name") or "-",
                     entry["item"]["typeLine"], slot, ", ".join(why) or "another one is better for the price", item_link(market, entry)))
    return ["\nStrongest listings not offered, and why:"] + lines if lines else []


def rank(engine, xml, name, budgets=None, level=None, replay=False, fresh=False, market=None, options=None):
    """(report, [(price, score, slot, item name)] of the results shown that break nothing)."""
    if name not in SLOTS:
        raise ValueError("unknown slot %s: use one of %s" % (name, ", ".join(SLOTS)))
    if options and (options.get("min_es") or options.get("min_ev")) and name not in ARMOUR_SLOTS:
        raise ValueError("energy shield and evasion can only be asked for on armour")
    market = market or Market()
    budgets = sorted(budgets or config.BUDGETS)
    level = level or int(ET.fromstring(xml).find("Build").get("level"))
    lines = []
    listings, weighted = collect(engine, xml, name, budgets, level, replay, fresh, market, lines, options)
    owners, texts, checked = [], [], 0
    for entry in listings.values():
        price = entry["listing"].get("price")
        rate = price and market._rate(price["currency"])
        if rate:
            checked += 1
            for runes, text in variants(entry["item"], name):
                owners.append((entry, price["amount"] * rate, runes))
                texts.append(text)
    results, worn = measure(engine, xml, texts, SLOTS[name][1])
    options, refused = {}, {}  # (listing, slot) -> its best version; what was left out and why
    for (index, slot), new in results.items():
        if not index:
            continue
        entry, price, runes = owners[index - 1]
        dps, ehp, score = gains(new, results[0, slot])
        low = [r for r in ("fire", "cold", "lightning") if results[0, slot][r] < CAP]
        fixes = low and all(new[r] >= CAP for r in low)
        if fixes or (score >= 2 and min(dps) > -3 and ehp > -5):
            broken = problems(new, results[0, slot])
            broken += ["%s res still %d" % (r, new[r]) for r in low if new[r] < CAP]
            # keeping everything intact comes first, then not needing runes unless they add something
            order = (not broken, score - (0.5 if runes else 0))
            key = entry["id"], slot
            if key not in options or order > options[key][0]:
                options[key] = order, (price, -score, index, slot, dps, ehp, new, broken)
        else:
            why = ["score only %+.1f" % score] if score < 2 else []
            why += ["damage %+.1f%%" % min(dps)] if min(dps) <= -3 else []
            why += ["EHP %+.1f%%" % ehp] if ehp <= -5 else []
            row = (score, price, entry, slot, why + problems(new, results[0, slot]))
            if entry["id"] not in refused or score > refused[entry["id"]][0]:
                refused[entry["id"]] = row
    good = [row for _, row in options.values() if not row[-1]]
    flawed = [row for _, row in options.values() if row[-1]]
    whole = {owners[r[2] - 1][0]["id"] for r in good}
    lines.append("Worn: " + "; ".join("%s: %s" % (s, w[0]) for s, w in worn.items()))
    lines.append("%d listings checked for level %d, %d upgrades, %d more that break something" % (
        checked, level, len(whole), len({owners[r[2] - 1][0]["id"] for r in flawed} - whole)))

    lines += one_kind(listings.values())
    chosen = steps(good)
    best = [(r[0], -r[1], r[3], owners[r[2] - 1][0]["item"].get("name") or "-") for r in chosen]
    if not chosen and flawed:
        lines.append("Nothing keeps resistances, attributes, spirit, speed and charms. Closest, only with other changes:")
        chosen = steps(flawed)[-2:]
    rows = []
    for price, score, index, slot, dps, ehp, new, broken in chosen:
        entry, _, runes = owners[index - 1]
        old, item, listing = results[0, slot], entry["item"], entry["listing"]
        lines.append("\n== %g %s (~%.0f ex): %s, %s | %s, instead of %s" % (
            listing["price"]["amount"], listing["price"]["currency"], price, item.get("name") or "-", item["typeLine"],
            slot, worn[slot][0]))
        lines.append("  %s, EHP %+.1f%% | res %d/%d/%d chaos %d (%+d), life %+d%s%s%s" % (
            ", ".join("%s %+.1f%%" % p for p in zip(config.SKILLS, dps)), ehp, new["fire"], new["cold"],
            new["lightning"], new["chaos"], new["chaos"] - old["chaos"], new["life"] - old["life"],
            ", move speed %+d%%" % (new["move"] - old["move"]) if abs(new["move"] - old["move"]) >= 1 else "",
            ", charm slots %d -> %d" % (old["charmslots"], new["charmslots"])
            if new["charmslots"] != old["charmslots"] else "",
            " | BREAKS: " + ", ".join(broken) if broken else ""))
        if new.get("equip") and not new["short"]:
            lines.append("  %d attribute points short while putting it on, if its own attributes do not count then (players report "
                         "this): fix_requirements finds a way" % new["equip"])
        if runes:
            lines.append("  counted with %s added to the empty sockets (not in the price)" % runes)
        for field in ("enchantMods", "runeMods", "implicitMods", "fracturedMods", "explicitMods", "craftedMods",
                      "desecratedMods"):
            lines += ["    %s%s" % ("(%s) " % field[:-4] if field != "explicitMods" else "", m)
                      for m in mods(item, field)]
        lines.append("    sockets %d%s | seller %s" % (len(item.get("sockets", [])),
                                                       ", corrupted" if item.get("corrupted") else "",
                                                       listing.get("account", {}).get("name")))
        lines.append("    " + item_link(market, entry))
        rows.append({"slot": slot, "old": worn[slot][0], "name": item.get("name") or item["typeLine"], "base": item["typeLine"],
                     "price": "%g %s" % (listing["price"]["amount"], listing["price"]["currency"]), "ex": price,
                     "dps": dps, "ehp": ehp, "runes": runes, "broken": ", ".join(broken),
                     "link": item_link(market, entry), "mods": [m for f in ("implicitMods", "fracturedMods", "explicitMods",
                                                                            "desecratedMods") for m in mods(item, f)]})
    lines += left_out(refused.values(), flawed, {owners[r[2] - 1][0]["id"] for r in chosen}, owners, market)
    lines.append("\nPoB numbers against a Pinnacle boss with %s off; use them to compare, not as real damage." % (
        config.DISABLED or "nothing"))
    lines.append("Page with short links: " + report.update(name, config.BUILD, rows, config.SKILLS, weighted))
    return "\n".join(lines), best


def find(engine, xml, *args, login=False, **kwargs):
    from poe2.trade.trade_login import Login
    market = Market()
    market.login = Login(engine, xml) if login else None
    return rank(engine, xml, *args, market=market, **kwargs)[0]


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("slots", nargs="+", choices=list(SLOTS), metavar="SLOT")
    parser.add_argument("--build", default=config.BUILD)
    parser.add_argument("--budgets", help="exalted, comma separated")
    parser.add_argument("--level", type=int, help="highest required level, default the character's level")
    parser.add_argument("--replay", action="store_true", help="rank the listings saved last time")
    parser.add_argument("--fresh", action="store_true", help="search again even if the saved listings are recent")
    parser.add_argument("--login", action="store_true", default=config.TRADE_LOGIN, help="search with the login made in PoB")
    parser.add_argument("--no-login", dest="login", action="store_false")
    parser.add_argument("--no-wait", action="store_true", help="stop at a rate limit instead of waiting for it")
    parser.add_argument("--base", help="only this base type")
    parser.add_argument("--require", action="append", metavar="MOD", help="a modifier the item must have, with its least value")
    parser.add_argument("--min-es", type=int, help="least energy shield on the item")
    parser.add_argument("--min-ev", type=int, help="least evasion on the item")
    args = parser.parse_args()
    from poe2.core.pob_engine import Engine, PobError
    from poe2.core import builds, cli
    failed, best = False, []
    try:
        xml = builds.load(args.build)
        budgets = [int(b) for b in args.budgets.split(",")] if args.budgets else None
        engine, market = Engine(), Market()
        market.patience = 0 if args.no_wait else PATIENCE
        if args.login:
            from poe2.trade.trade_login import Login
            market.login = Login(engine, xml)
        for name in args.slots:
            text, found = rank(engine, xml, name, budgets, args.level, args.replay, args.fresh, market,
                               {k: getattr(args, k) for k in OPTIONS})
            best += found
            sys.stdout.buffer.write(("######## %s\n%s\n\n" % (name, text)).encode("utf-8"))
            sys.stdout.flush()
    except (ValueError, OSError, MarketError, PobError) as error:
        sys.stdout.buffer.write((str(error) + "\n").encode("utf-8"))
        failed = True
    if len(args.slots) > 1 and best:
        lines = ["######## summary: score = damage %% + %g x EHP %%" % config.EHP_WEIGHT]
        lines += ["%5.1f  ~%5.0f ex  %-12s %s" % (score, price, slot, item)
                  for price, score, slot, item in sorted(best, key=lambda b: -b[1])]
        sys.stdout.buffer.write(("\n".join(lines) + "\n").encode("utf-8"))
    cli.leave(failed)


if __name__ == "__main__":
    main()
