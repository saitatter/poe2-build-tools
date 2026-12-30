"""Offline tests of what is learned about the worth of modifiers. Usage: python test_worth.py"""
import os, random, sys, tempfile, time

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from poe2.core import store
from poe2.trade import combos, history, worth

kept_data = tempfile.TemporaryDirectory()
history.FILE, combos.PRICES, worth.LISTINGS, worth.MODEL = (os.path.join(kept_data.name, name) for name in ("history", "combos", "listings", "model"))
backs = []
worth.look_back = backs.append
failures = []


def check(label, condition):
    print(("PASS " if condition else "FAIL ") + label)
    if not condition:
        failures.append(label)


class Market:
    league = "Test"

    def rate(self, name):
        return {"exalted": 1.0, "divine": 300.0}.get(name)


chance = random.Random(1)
NAMES = {"+%d to Spirit": 60, "+%d to maximum Life": 100, "+%d to Dexterity": 30, "%d%% increased Cast Speed": 20, "%d%% increased Spell Damage": 80, "+%d to Accuracy Rating": 300}


def ring(both):
    """(modifiers, price): spirit makes it 16 times as expensive, cast speed and spell damage only together 32 times."""
    mods = [name % top for name, top in chance.sample(sorted(NAMES.items()), 3)]
    text = " ".join(mods)
    price = 2.0 * (16 if "Spirit" in text else 1) * (32 if both and "Cast" in text and "Spell" in text else 1)
    return mods, price * 2 ** chance.uniform(-0.5, 0.5)


def filled(both=True, count=150):
    store.put(history.FILE, {"Test|%d" % n: {"id": str(n), "class": "Rings", "shape": history.shape(mods), "time": time.time(), "price": {"typical": price}}
                             for n, (mods, price) in enumerate(ring(both) for _ in range(count))})


item = lambda *mods, **more: dict({"class": "Rings", "rarity": "Rare", "mods": list(mods)}, **more)
check("without prices there is no model", worth.model(Market()) is None and "Not enough prices" in worth.report(Market()))
filled()
made = worth.model(Market())
check("it is tested on items it did not see, and does better than the usual price", made.useful and made.test["order"] > 0.7 and made.test["order of the kind"] < 0.3)
check("pairs are used where they help", made.pairs)
spirit, plain, pair = (worth.judge(made, item(*mods)) for mods in (("+60 to Spirit", "+30 to Dexterity"), ("+300 to Accuracy Rating", "+30 to Dexterity"),
                                                                   ("20% increased Cast Speed", "80% increased Spell Damage")))
check("the modifier that is paid for is found", spirit["typical"] > 4 * plain["typical"] and spirit["parts"][0][0] == ["+# to spirit"])
check("and the pair that is only worth something together", pair["typical"] > 4 * plain["typical"] and any(len(names) == 2 for names, _ in pair["parts"]))
check("a low roll is worth less", worth.judge(made, item("+10 to Spirit", "+30 to Dexterity"))["typical"] < spirit["typical"] / 3)
check("the score is a place among the priced items", 0 <= plain["score"] < spirit["score"] - 30 <= 70 and "value score" in worth.words(spirit))
check("nothing is said about uniques and unknown modifiers", worth.judge(made, item("+60 to Spirit", rarity="Unique")) is None and worth.judge(made, item("Grants Nothing Known")) is None)
check("no weight is negative", all(w >= 0 for key, w in made.weights.items() if "\t" in key))
text = worth.report(Market(), "ring")
check("the report says how good it is and names the pair", "agreement" in text and "to spirit" in text and "more for both" in text)
before = store.load(worth.MODEL)["Test"]["time"]
filled(count=200)
check("it is not learned again on the same day", store.load(worth.MODEL)["Test"]["time"] == before and worth.model(Market()).marks == made.marks)
worth.model(Market(), time.time() + 2 * 86400)
check("but it is when there is more to learn from", store.load(worth.MODEL)["Test"]["time"] > before)

check("the listings from before are taken over once, before the first model", len(backs) == 1)

# noise teaches nothing, and the listings of an item's own search do not help it in the test
noise = [("Rings", "searched", {"m%d" % chance.randrange(9): 1.0, "n%d" % chance.randrange(9): 1.0}, chance.uniform(0, 8), str(n)) for n in range(150)]
blind = worth.examine(noise, False)["order"]
twins = [("Rings", "listing", dict(mods, **{"only %s" % of: 1.0}), price, of) for _, _, mods, price, of in noise for _ in range(3)]
marked = [(c, source, dict(mods, **{"only %s" % of: 1.0}), price, of) for c, source, mods, price, of in noise]
check("prices without a reason are not believed", blind < worth.SURE)
check("the listings found by an item's own search are left out of its test", worth.examine(marked + twins, False)["order"] < worth.SURE
      and worth.examine(marked + [row[:4] + (None,) for row in twins], False)["order"] > 0.8)

# what is kept of a listing
entry = lambda name, **more: {"id": name, "listing": {"price": {"amount": 2, "currency": "divine"}}, "item": dict({"rarity": "Rare", "explicitMods": [
    {"description": "+30% to [Resistances|Fire Resistance]"}, "+20% to Cold Resistance", "+13% to Fire and Chaos Resistances"], "implicitMods": ["+5 to Spirit"]}, **more)}
worth.note(Market(), "Rings", [entry("a"), entry("b", rarity="Unique"), entry("c", corrupted=True), None, dict(entry("d"), listing={"price": None})], "of me")
rows = store.entries(worth.LISTINGS, "Test|")
check("listings are kept with their price in exalted and whose search they came from", list(rows) == ["Test|a"] and rows["Test|a"]["price"] == 600.0 and rows["Test|a"]["of"] == "of me")
check("elemental resistances count together, chaos apart", worth.rolls_of(rows["Test|a"]["shape"]) == {"resistance": 63.0, "+#% to chaos resistance": 13.0})
check("those of the trade site in a combination say the same", worth.rolls_of([("resistance", 60.0)]) == {"resistance": 60.0})

print("%d failure(s)" % len(failures))
sys.exit(1 if failures else 0)
