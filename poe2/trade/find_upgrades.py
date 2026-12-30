"""Find upgrades for one or more equipment slots on the official trade site and rank them with Path of Building.

Usage: python -m poe2.trade.find_upgrades SLOT... [--budgets 20,150,1000] [--build NAME] [--level N] [--replay] [--fresh] [--no-wait] [--login | --no-login]
       [--base "Kamasan Tiara"] [--require "3% increased Attack Speed"]... [--min-es N] [--min-ev N]
SLOT: any kind of item (helmet, ring, crossbow, focus, charm, "life flask"...: poe2/trade/kinds.py) or the name of a base ("Breach Ring").
Several slots end with a summary of
where the exalted do most; two take about 5 minutes because requests are paced.
PoB first measures what each modifier is worth on this character; the site is then searched for the best of them, and
every listing found is equipped in PoB. An upgrade must keep resistances, attribute requirements, spirit, movement speed and
enough charm slots; empty armour sockets are also tried with a Greater resistance rune. Listings under 30 minutes
old are reused instead of searching again.
--require takes a modifier as written on an item; its number is the least accepted. After a rate limit the search
waits and goes on by itself, unless --no-wait. --login sends the searches with the login made in PoB (default:
"trade_login" in config.json): the site then accepts one search by total value instead of several by single modifiers. data/upgrades_report.html lists the results with short links.
Read-only: it only searches; buying is up to the player. Raw listings are kept in the database (core/store.py) as upgrades_SLOT.
"""
import argparse, os, re, sys, time
import xml.etree.ElementTree as ET

from poe2.core import builds, config, pob_engine, store
from poe2.trade import finish, flasks, report, uniques, worth
from poe2.trade.kinds import ATTACKS, ARMOUR, FLASKS, KINDS, facts, resolve
from poe2.trade.listings import drawbacks, item_link, mods, pob_text, query_link, search, summary
from poe2.trade.market import Market, MarketError, RateLimited, ROOT
from poe2.trade.searches import overlooked, plain_queries, queries, rare_only, restrict, weapon_queries, weighted_query
from poe2.core.measure import CAP, boss, cautions, combined, gains, measure, problems, text_file

COMMON = ["+80 to maximum Life", "+30% to Fire Resistance", "+30% to Cold Resistance", "+30% to Lightning Resistance",
          "+15% to Chaos Resistance", "+20 to Dexterity", "+20 to Strength", "+20 to Intelligence"]
ATTACK = ["Adds 8 to 14 Physical Damage to Attacks", "Adds 2 to 40 Lightning Damage to Attacks",
          "Adds 12 to 20 Cold Damage to Attacks", "Adds 14 to 22 Fire Damage to Attacks"]
CRIT = ["30% increased Critical Hit Chance", "30% increased Critical Damage Bonus"]
DEFENCES = ["+100 to Evasion Rating", "60% increased Evasion Rating"]
# modifiers worth weighing, with a usual roll
MODS = {
    "helmet": COMMON + DEFENCES + ["30% increased Critical Hit Chance", "+200 to Accuracy Rating"],
    "body": COMMON + DEFENCES + ["+40 to Spirit"],
    "gloves": COMMON + DEFENCES + ATTACK + ["10% increased Attack Speed", "30% increased Critical Damage Bonus",
                                          "+200 to Accuracy Rating"],
    "boots": COMMON + DEFENCES + ["30% increased Movement Speed"],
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
              "15% increased Critical Damage Bonus", "2% increased maximum Life", "15% increased Evasion Rating",
              "Companions deal 15% increased Damage", "15% increased Damage with Hits against Rare and Unique Enemies"],
}
REUSE_MINUTES = 30
PATIENCE = 3600  # seconds the command line may wait for rate limits, in total
OPTIONS = ("base", "require", "min_es", "min_ev")
PAIRED = 24  # rings tried two at a time: 276 pairs
RUNES = {"Greater Desert Rune": "+18% to Fire Resistance", "Greater Glacial Rune": "+18% to Cold Resistance",
         "Greater Storm Rune": "+18% to Lightning Resistance"}


class Unusable(ValueError):
    """The build cannot use this kind of item, so its listings cannot be measured."""


def bench(engine, xml, name, base, texts):
    """({(index, slot): numbers}, {slot: (worn item, base)}): index 0 is the worn item, 1 an empty item of the base and then one
    item per modifier text."""
    blank = "Rarity: Rare\nBlank\n%s\nItem Level: 80\nImplicits: 0" % base
    results, worn = measure(engine, xml, [blank] + [blank + "\n" + text for text in texts], KINDS[name].slots)
    fits = [slot for slot in worn if (1, slot) in results]
    if not fits:
        raise Unusable("PoB cannot equip a %s in %s of this build" % (base, KINDS[name].slots))
    if KINDS[name].category.startswith("weapon") and not any(results[1, slot]["dps"][n] for slot in fits for n in range(len(config.SKILLS))):
        raise Unusable("%s do nothing with a %s" % (" and ".join(config.SKILLS), name))
    return results, worn


def measuring_base(engine, xml, name, asked=None):
    """(base to measure modifiers on, (DPS, physical DPS) of the worn weapon if it is of this kind). The worn base if there is one."""
    kind = KINDS[name]
    known = facts(engine, xml, config.SKILLS[0], item=kind.item)
    for slot, item, base, dps, physical in known["worn"]:
        if slot in kind.slots.split(",") and item == kind.item:
            return base, (float(dps), float(physical))
    if not kind.category.startswith("weapon") and name != "jewel":
        _, worn = measure(engine, xml, [], kind.slots)
        base = sorted(worn.items())[0][1][1]
        if base and kind.slots != "Weapon 2":  # the other hand may hold another kind of item
            return base, (0.0, 0.0)
    if asked:
        return asked, (0.0, 0.0)
    return known["best"][0][0], (0.0, 0.0)


def weights(engine, xml, market, name, base, full=()):
    """What modifiers are worth, measured on an otherwise empty item of the base.

    Returns [(modifier, trade stat id, score per point, score of a usual roll)], best first, and what a replacement
    must bring: {"res": total elemental resistance, "spirit": amount, "move": movement speed, "base": base}. Kinds
    without a list of common modifiers use the best of full, which full_weights() found.
    """
    common = MODS.get(name, [])
    results, worn = bench(engine, xml, name, base, common)
    slot = least_needed(results, worn)
    old, empty = results[0, slot], results[1, slot]
    needs = {"res": sum(max(0, old[r] - empty[r]) for r in ("fire", "cold", "lightning")),
             "spirit": max(0, min(0, old["spirit"]) - empty["spirit"]), "base": base, "have": {a: int(old[a]) for a in ("str", "dex", "int")},
             "move": old["move"] - empty["move"] if name == "boots" else 0}
    # a resistance already under the cap has to be brought back by the replacement, not just left alone
    needs["low"] = {r: CAP - old[r] + max(0, old[r] - empty[r])
                    for r in ("fire", "cold", "lightning") if old[r] < CAP and resists(name)}
    needs["res"] += sum(CAP - old[r] for r in needs["low"])
    # attributes the worn item provides and something else needs (e.g. Dexterity on a quiver)
    lost = [a for a in ("str", "dex", "int") if old[a] - empty[a] >= 1]
    short = int(empty["short"] - old["short"])
    needs["attribute"] = None
    if short > 0 and len(lost) == 1:
        stat = {"str": "Strength", "dex": "Dexterity", "int": "Intelligence"}[lost[0]]
        ids, _ = market.filters({"class": KINDS[name].item_class, "mods": ["+20 to " + stat]})
        needs["attribute"] = ids and (ids[0][0], short, stat)
    found = []
    for index, mod in enumerate(common, 2):
        score = gains(results[index, slot], results[1, slot])[2]
        if mod.endswith("Movement Speed"):
            score += 15  # PoB gives speed no damage or defence value
        ids, _ = market.filters({"class": KINDS[name].item_class, "mods": [mod]})
        if score > 0.05 and ids:
            found.append((mod, ids[0][0], score / ids[0][1], score))
    if not common:
        found = [w for w in full if w[1].startswith("explicit.")][:12]
    return sorted(found, key=lambda w: -w[3]), needs


def resists(name):
    """Whether items of this kind roll elemental resistances. A quiver or jewel cannot repair one, so it is not asked to."""
    return name in ARMOUR or name in ("ring", "amulet", "belt")


def least_needed(results, worn):
    """The slot whose item gives the least resistance: of two rings, the one that is easier to replace. Asking for what
    the other one gives would hide good replacements; PoB checks every listing in both slots anyway."""
    def given(slot):
        return sum(max(0, results[0, slot][r] - results[1, slot][r]) for r in ("fire", "cold", "lightning"))
    return min((s for s in sorted(worn) if (1, s) in results), key=given)


def full_weights(engine, xml, name, base):
    """(list like the one from weights(), for every modifier PoB knows for this slot; score of the worn item).

    The list is empty if PoB lacks its table."""
    if not os.path.exists(os.path.join(pob_engine.INSTALL, "Data", "QueryMods.lua")):
        return [], 0
    known = [line.split("\t") for line in engine.run("mods.lua", xml, {
        "category": KINDS[name].mods}).splitlines()]
    results, worn = bench(engine, xml, name, base, [text for _, _, text in known])
    slot = next(s for s in sorted(worn) if (1, s) in results)
    found = []
    for index, (stat, value, text) in enumerate(known, 2):
        if (index, slot) in results:
            score = gains(results[index, slot], results[1, slot])[2] + 15 * text.endswith("Movement Speed")
            if score > 0.05:
                found.append((text, stat, score / float(value), score))
    return sorted(found, key=lambda w: -w[3]), gains(results[0, slot], results[1, slot])[2] if (1, slot) in results else 0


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


def worn_runes(xml, name):
    """(names of the runes in the worn armour of this kind, their lines in PoB), ((), ()) when it has none."""
    if name not in ARMOUR:
        return (), ()
    lines = builds.worn(ET.fromstring(xml), [KINDS[name].slots]).get(KINDS[name].slots, "").split("\n")
    return (tuple(line[6:].strip() for line in lines if line.startswith("Rune: ") and line[6:].strip() != "None"),
            tuple(line.strip() for line in lines if "{rune}" in line))


def with_worn(item, runes):
    """PoB text with the runes of the worn item instead of its own; None if they do not fit."""
    names, effects = runes
    if not names or item.get("corrupted") or len(item.get("sockets", [])) < len(names):
        return None
    lines = pob_text(item).split("\n")
    own = [line for line in lines if "{rune}" in line]
    lines = [line for line in lines if "{rune}" not in line]
    at = next(n for n, line in enumerate(lines) if line.startswith("Implicits:"))
    lines[at] = "Implicits: %d" % (int(lines[at].split()[1]) - len(own) + len(effects))
    lines[at + 1:at + 1] = effects
    return "\n".join(lines)


def variants(item, name, runes=((), ())):
    """(runes to add or "", PoB text): empty sockets of armour are also tried with a Greater resistance rune, and with
    the runes of the worn item, which would otherwise make every listing without them look worse than it is."""
    yield "", pob_text(item)
    text = with_worn(item, runes)
    if text:
        yield "new copies of the worn runes (%s)" % ", ".join(runes[0]), text
    for rune in RUNES if name in ARMOUR else ():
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


def label(name, options=None):
    """What a search is saved and shown as: one for a single base does not replace the search of the whole slot."""
    base = (options or {}).get("base")
    return "%s (%s)" % (name, base) if base else name


def saved_file(name, options=None):
    return os.path.join(ROOT, "data", "upgrades_%s" % re.sub(r"[^a-z]+", "_", label(name, options).lower()).strip("_"))


def go_on(asked, saved):
    """The searches of these that an earlier call left over; all of them when it left none of these."""
    return [q for q in asked if q[0] in saved.get("left", [])] or asked


def collect(engine, xml, name, budgets, level, replay, fresh, market, lines, options=None):
    """(listings, link to the weighted search) for the slot: saved ones if they answer the same question and are recent, or a new search."""
    raw = saved_file(name, options)
    options = {k: v for k, v in (options or {}).items() if v}
    saved = store.load(raw)
    age = (time.time() - saved.get("time", 0)) / 60
    same = saved.get("level") == level and saved.get("budgets") == budgets and saved.get("league") == market.league
    same = same and saved.get("options", {}) == options
    if replay and not saved.get("listings"):
        raise ValueError("no saved listings for " + name)
    if replay or (same and age < REUSE_MINUTES and not fresh):
        lines.append("Saved listings%s, no new search" % (" from %d min ago" % age if saved.get("time") else ""))
        return saved["listings"], saved.get("weighted")
    going_on = bool(same and saved.get("left") and not fresh and time.time() - saved.get("began", 0) < REUSE_MINUTES * 60)
    if not going_on:
        saved = {}
    base, in_hand = measuring_base(engine, xml, name, options.get("base"))
    full, worn = full_weights(engine, xml, name, base)
    attack = name in ATTACKS  # its modifiers multiply each other, which a sum misses; the site knows the weapon's own DPS
    weighted, needs = ([], None) if attack else weights(engine, xml, market, name, base, full)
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
    failed, left = [], []
    special = [] if options else uniques.shortlist(engine, xml, name, level)
    if name == "jewel":
        special = uniques.with_megalomaniac(special, engine, xml, market)
        # PoB's table for searches lacks some modifiers, for example the damage of companions
        full = sorted(full + [w for w in weighted if w[1] not in {f[1] for f in full}], key=lambda w: -w[3])
    special = uniques.worth_it(special)
    lines += [] if options else uniques.report(special)
    link = full and query_link(market, weighted_query(name, full, worn, needs, level, budgets[-1]), {"statgroup.0": "desc"})
    own = rare_only(weapon_queries(name, full, in_hand, level, budgets, market.has_stat)) if attack else queries(name, weighted, needs, level, budgets)
    known = [] if options else uniques.queries(market, special, level, budgets[-1])
    listings, before = {}, saved.get("listings") or {}
    if market.login and full:
        asked = [("highest total value up to %d ex" % b, weighted_query(name, full, worn, needs, level, b), {"statgroup.0": "desc"})
                 for b in sorted({budgets[0], *budgets[2:], budgets[-1]})]
        if attack:
            asked = rare_only(asked[-1:] + [q for q in own if q[2] == {"dps": "desc"}])
        elif name == "jewel":  # the sum also counts modifiers that need others to do anything, so plain good jewels are asked for too
            asked += [q for q in own if q[2] == {"price": "asc"}]
        listings = search(market, go_on(restrict(asked, options, market, KINDS[name].item_class, wide=False) + known, saved), Log, failed, most=20, left=left)
        if not listings and not left and not before:
            lines.append("Nothing found with the login, searching without it")
            market.login, failed = None, []
    if not listings and not (market.login and (left or before)):
        asked = own + ([] if attack else overlooked(name, full, weighted, needs, level, budgets[-1]))
        asked = restrict(asked, options, market, KINDS[name].item_class) + known
        listings = search(market, go_on(asked, saved), Log, failed, most=10, left=left)
    worth.note(market, KINDS[name].item_class, listings.values())
    listings = dict(before, **listings)
    if left:
        lines.append("NOT FINISHED: %d searches are left (%s). What was found so far is ranked here; call again with the same arguments, without "
                     "fresh, and it goes on from there." % (len(left), ", ".join(left)))
    # an unfinished search is kept to go on with, and for --replay, but not reused as if it were complete
    store.save(raw, {"time": 0 if failed else time.time(), "began": saved.get("began") or time.time(), "left": left, "level": level, "budgets": budgets,
                       "league": market.league, "options": options, "weighted": link or None, "listings": listings})
    if not listings:
        raise MarketError("\n".join(lines + ["no listings" + (" yet" if left else "")]))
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


def best_pairs(engine, xml, name, results, owners, texts, budgets):
    """[(price, score, damage per skill, EHP %, (index, index))]: for each budget the best two items worn together that break nothing.
    One may bring back what the other loses, which no list of single items shows."""
    slots = KINDS[name].slots.split(",")
    old, promise = results[0, slots[0]], {}
    for (index, _), new in results.items():
        if index:
            lost = sum(max(0, old[r] - new[r]) for r in ("fire", "cold", "lightning"))
            promise[index] = max(promise.get(index, -1e9), gains(new, old)[2] - 0.2 * lost)
    top = sorted(promise, key=lambda i: -promise[i])[:PAIRED]
    asked = ["%d-%d" % (a, b) for n, a in enumerate(top) for b in top[n + 1:] if owners[a - 1][0]["id"] != owners[b - 1][0]["id"]]
    if not asked:
        return []
    with text_file(texts) as path:
        runs = [[line.split("\t") for line in engine.run("pairs.lua", xml, boss(
            skill, items=path, slots=KINDS[name].slots, pairs=",".join(asked))).splitlines()] for skill in config.SKILLS]
    rows = []
    for lines in zip(*runs):
        a, b = int(lines[0][0]), int(lines[0][1])
        new = combined(lines, 2)
        dps, ehp, score = gains(new, old)
        if min(dps) > -3 and ehp > -5 and not problems(new, old):
            rows.append((owners[a - 1][1] + owners[b - 1][1], score, dps, ehp, (a, b)))
    found = []
    for budget in budgets:
        best = max((r for r in rows if r[0] <= budget), key=lambda r: r[1], default=None)
        if best and (not found or best[1] >= found[-1][1] + 2):
            found.append(best)
    return found


def unranked(market, name, budgets, level, options, why):
    """Listings of a kind the build cannot use, as the site sorts them."""
    lines, failed = ["NOT RANKED: %s. These are plain listings; to rank them give a build that uses one (build=)." % why], []

    class Log:
        write = staticmethod(lambda text: text.strip() and lines.append(text.strip()))
        flush = staticmethod(lambda: None)
    asked = restrict(plain_queries(name, level, budgets), options, market, KINDS[name].item_class, wide=False)
    listings = search(market, asked, Log, failed, most=10)
    if not listings:
        raise MarketError("\n".join(lines + ["no listings"]))
    store.save(saved_file(name, options), {"time": 0, "listings": listings})
    for entry in listings.values():
        if entry["listing"].get("price"):
            lines += [summary(entry), "      " + item_link(market, entry)]
    return "\n".join(lines)


def final_form(engine, xml, market, name, results, owners, budget):
    """The comparison of finish.py, for the kinds of items that can be improved after buying. Rings: in the slot that gains more."""
    if name in ("jewel", "quiver", "belt") or not owners:
        return []
    old = {slot for index, slot in results if not index}
    slot = max(sorted(old), key=lambda s: max((gains(new, results[0, s])[2] for (index, place), new in results.items() if index and place == s), default=-1e9))
    try:
        known = market.ninja()
        wanted = finish.notables(engine, xml, known) if name == "amulet" else None
        return finish.report(engine, xml, market, slot, results, owners, known, budget, wanted)
    except (MarketError, pob_engine.PobError) as error:  # the list above is still good without it
        return ["\nThe final form of the items could not be compared: %s" % error]


def wanted_kind(engine, xml, name, options):
    """(kind of item, options with the base): what is asked for by a slot, by a base, or by both."""
    if options and options.get("base"):
        kind, base = resolve(engine, xml, config.SKILLS[0], options["base"])
        if name and name != kind and resolve(engine, xml, config.SKILLS[0], name)[0] != kind:
            raise ValueError("%s is a %s, not a %s" % (base, kind, name))
        name, options = kind, dict(options, base=base)
    else:
        name, base = resolve(engine, xml, config.SKILLS[0], name) if name and name not in KINDS else (name, None)
        if not name:
            raise ValueError("give a slot or a base")
        options = dict(options or {}, **({"base": base} if base else {}))
    if (options.get("min_es") or options.get("min_ev")) and name not in ARMOUR:
        raise ValueError("energy shield and evasion can only be asked for on armour")
    return name, options


def to_measure(xml, name, listings, market):
    """([(listing, price, runes)], [item text], listings with a price): each listing as it is, and with runes in its sockets."""
    owners, texts, checked, mine = [], [], 0, worn_runes(xml, name)
    for entry in listings.values():
        price = entry["listing"].get("price")
        rate = price and market.rate(price["currency"])
        if rate:
            checked += 1
            for runes, text in variants(entry["item"], name, mine):
                owners.append((entry, price["amount"] * rate, runes))
                texts.append(text)
    return owners, texts, checked


def judge(name, results, owners):
    """(good, flawed, refused): upgrades that break nothing, those that do, each (price, -score, index, slot, damage, EHP, numbers, broken),
    and the best version of what is not offered as (score, price, listing, slot, why)."""
    offers, refused = {}, {}  # (listing, slot) -> its best version; what was left out and why
    for (index, slot), new in results.items():
        if not index:
            continue
        entry, price, runes = owners[index - 1]
        dps, ehp, score = gains(new, results[0, slot])
        low = [r for r in ("fire", "cold", "lightning") if results[0, slot][r] < CAP]
        fixes = low and all(new[r] >= CAP for r in low)
        if fixes or (score >= 2 and min(dps) > -3 and ehp > -5):
            broken = problems(new, results[0, slot])
            broken += ["%s res still %d" % (r, new[r]) for r in low if new[r] < CAP and resists(name)] + drawbacks(entry["item"])
            # keeping everything intact comes first, then not needing runes unless they add something
            order = (not broken, score - (0.5 if runes else 0))
            key = entry["id"], slot
            if key not in offers or order > offers[key][0]:
                offers[key] = order, (price, -score, index, slot, dps, ehp, new, broken)
        else:
            why = ["score only %+.1f" % score] if score < 2 else []
            why += ["damage %+.1f%%" % min(dps)] if min(dps) <= -3 else []
            why += ["EHP %+.1f%%" % ehp] if ehp <= -5 else []
            row = (score, price, entry, slot, why + problems(new, results[0, slot]))
            if entry["id"] not in refused or score > refused[entry["id"]][0]:
                refused[entry["id"]] = row
    return [row for _, row in offers.values() if not row[-1]], [row for _, row in offers.values() if row[-1]], refused


def offer_words(market, row, owner, old, worn):
    """The lines about one offer. old: the numbers with the worn item; worn: its name."""
    price, _, _, slot, dps, ehp, new, broken = row
    entry, _, runes = owner
    item, listing = entry["item"], entry["listing"]
    lines = ["\n== %g %s (~%.0f ex): %s, %s | %s, instead of %s" % (
        listing["price"]["amount"], listing["price"]["currency"], price, item.get("name") or "-", item["typeLine"], slot, worn)]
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
    lines += ["  CAREFUL: " + text for text in cautions(new, old)]
    if runes:
        lines.append("  counted with %s in its sockets (not in the price; runes already there are destroyed)" % runes)
    for field in ("enchantMods", "runeMods", "implicitMods", "fracturedMods", "explicitMods", "craftedMods", "desecratedMods"):
        lines += ["    %s%s" % ("(%s) " % field[:-4] if field != "explicitMods" else "", m) for m in mods(item, field)]
    lines.append("    sockets %d%s | seller %s" % (len(item.get("sockets", [])), ", corrupted" if item.get("corrupted") else "",
                                                   listing.get("account", {}).get("name")))
    lines.append("    " + item_link(market, entry))
    return lines


def offer_row(market, row, owner, worn):
    """The same offer for the page with the results."""
    price, _, _, slot, dps, ehp, _, broken = row
    entry, _, runes = owner
    item, cost = entry["item"], entry["listing"]["price"]
    return {"slot": slot, "old": worn, "name": item.get("name") or item["typeLine"], "base": item["typeLine"],
            "price": "%g %s" % (cost["amount"], cost["currency"]), "ex": price, "dps": dps, "ehp": ehp, "runes": runes,
            "broken": ", ".join(broken), "link": item_link(market, entry),
            "mods": [m for f in ("implicitMods", "fracturedMods", "explicitMods", "desecratedMods") for m in mods(item, f)]}


def pair_words(engine, xml, name, market, results, owners, texts, budgets, best):
    """Two rings that are worth more together than the best single one of the same budget."""
    single = lambda budget: max((score for price, score, _, _ in best if price <= budget), default=0)
    lines = []
    for price, score, dps, ehp, both in best_pairs(engine, xml, name, results, owners, texts, budgets):
        if score < single(price) + 2:
            continue
        lines.append("\n== two together (~%.0f ex): %s, EHP %+.1f%%" % (price, ", ".join("%s %+.1f%%" % p for p in zip(config.SKILLS, dps)), ehp))
        for slot, index in zip(KINDS[name].slots.split(","), both):
            entry, cost, _ = owners[index - 1]
            lines.append("  %s: ~%.0f ex | %s, %s | %s" % (slot, cost, entry["item"].get("name") or "-", entry["item"]["typeLine"], "; ".join(
                m for f in ("implicitMods", "fracturedMods", "explicitMods", "craftedMods", "desecratedMods") for m in mods(entry["item"], f))))
            lines.append("    " + item_link(market, entry))
    return lines


def rank(engine, xml, name, budgets=None, level=None, replay=False, fresh=False, market=None, options=None):
    """(report, [(price, score, slot, item name)] of the results shown that break nothing)."""
    name, options = wanted_kind(engine, xml, name, options)
    market = market or Market()
    budgets = sorted(budgets or config.BUDGETS)
    level = level or int(ET.fromstring(xml).find("Build").get("level"))
    if name in FLASKS:
        return flasks.report(engine, xml, market, name, budgets, level, options, saved_file(name, options), replay), []
    lines = []
    try:
        listings, weighted = collect(engine, xml, name, budgets, level, replay, fresh, market, lines, options)
    except Unusable as error:
        return unranked(market, name, budgets, level, options, error), []
    owners, texts, checked = to_measure(xml, name, listings, market)
    results, worn = measure(engine, xml, texts, KINDS[name].slots)
    good, flawed, refused = judge(name, results, owners)
    id_of = lambda row: owners[row[2] - 1][0]["id"]
    whole = set(map(id_of, good))
    lines.append("Worn: " + "; ".join("%s: %s" % (s, w[0]) for s, w in worn.items()))
    lines.append("%d listings checked for level %d, %d upgrades, %d more that break something" % (
        checked, level, len(whole), len(set(map(id_of, flawed)) - whole)))
    lines += [] if options.get("base") else one_kind(listings.values())
    chosen = steps(good)
    best = [(r[0], -r[1], r[3], owners[r[2] - 1][0]["item"].get("name") or "-") for r in chosen]
    if not chosen and flawed:
        lines.append("Nothing keeps resistances, attributes, spirit, speed and charms. Closest, only with other changes:")
        chosen = steps(flawed)[-2:]
    for row in chosen:
        lines += offer_words(market, row, owners[row[2] - 1], results[0, row[3]], worn[row[3]][0])
    if name == "ring":
        lines += pair_words(engine, xml, name, market, results, owners, texts, budgets, best)
    lines += final_form(engine, xml, market, name, results, owners, budgets[-1])
    lines += left_out(refused.values(), flawed, set(map(id_of, chosen)), owners, market)
    lines.append("\nPoB numbers against a Pinnacle boss with %s off; use them to compare, not as real damage." % (
        config.DISABLED or "nothing"))
    rows = [offer_row(market, row, owners[row[2] - 1], worn[row[3]][0]) for row in chosen]
    lines.append("Page with short links: " + report.update(label(name, options), config.BUILD, rows, config.SKILLS, weighted))
    return "\n".join(lines), best


def find(engine, xml, *args, login=False, until=None, **kwargs):
    """until: when the searches have to end; what is left then is for the next call."""
    from poe2.trade.trade_login import Login
    market = Market()
    market.until = until
    market.login = Login(engine, xml) if login else None
    return rank(engine, xml, *args, market=market, **kwargs)[0]


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("slots", nargs="+", metavar="SLOT", help="a kind of item or the name of a base")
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
            try:
                text, found = rank(engine, xml, name, budgets, args.level, args.replay, args.fresh, market,
                                   {k: getattr(args, k) for k in OPTIONS})
            except RateLimited:
                raise
            except (ValueError, MarketError, PobError) as error:  # one slot without results does not stop the others
                text, found, failed = str(error), [], True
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
