"""Talk to pob_mcp.py the way an MCP client does and check its answers.

Usage: python test_pob_mcp.py [quick] [gear] [swaps] [instills] [supports] [craft] [everything]
Without a name only the quick part runs. The others take up to a few minutes; start them in parallel.
"""
import json, os, re, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, ROOT)
from poe2.core import builds, config
server = subprocess.Popen([sys.executable, "-m", "poe2.server.pob_mcp"], cwd=ROOT, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
counter = 0
failures = []


def call(method, params=None):
    global counter
    counter += 1
    server.stdin.write(json.dumps({"jsonrpc": "2.0", "id": counter, "method": method, "params": params or {}}).encode() + b"\n")
    server.stdin.flush()
    reply = json.loads(server.stdout.readline())
    while "id" not in reply:  # a notification: Python files changed while the tests run
        reply = json.loads(server.stdout.readline())
    assert reply["id"] == counter, reply
    return reply


def tool(name, arguments, show=True):
    start = time.time()
    result = call("tools/call", {"name": name, "arguments": arguments})["result"]
    text = result["content"][0]["text"]
    print("\n##### %s %s -> %.1fs%s" % (name, {k: v for k, v in arguments.items() if k != "item"},
                                        time.time() - start, " ERROR" if result["isError"] else ""))
    if show:
        print(text)
    return text, result["isError"]


def check(label, condition):
    print(("PASS " if condition else "FAIL ") + label)
    if not condition:
        failures.append(label)


def quick(first):
    other, error = tool("stats", {"build": config.GUIDE_BUILD, "loadout": "Hybrid"}, show=False)
    check("another build and loadout", "loadout Hybrid" in other and not error)
    again, error = tool("stats", {}, show=False)
    check("same answer after loading another build", again == first)

    # the equipped bow against itself must change nothing; a bow with no mods must lose damage
    gear = open(os.path.join(HERE, "..", "data", "current_gear.txt"), encoding="utf-8-sig").read()
    parts = re.split(r"^===== (\w+) =====$", gear, flags=re.M)
    items = {k: v.strip() for k, v in zip(parts[1::2], parts[2::2])}
    text, error = tool("compare_item", {"item": items["ring1"]})
    check("ring is tried in both ring slots", "in Ring 1" in text and "in Ring 2" in text and not error)
    text, error = tool("compare_item", {"item": "Rarity: Normal\nCrude Bow", "skill": config.SKILLS[0]})
    check("a plain bow lowers DPS", not error and re.search(r"DPS .*\(-\d", text) is not None)
    text, error = tool("compare_item", {"item": "not an item"})
    check("bad item text is reported", error)
    again, _ = tool("stats", {}, show=False)
    check("item comparisons leave the build unchanged", again == first)

    done = subprocess.run([sys.executable, "-m", "poe2.core.pob_eval", os.path.join(HERE, "lua", "same_numbers.lua"), builds.build_path(),
                           "skill=" + config.SKILLS[0], "off=" + config.DISABLED, "boss=Pinnacle"], cwd=ROOT, capture_output=True, encoding="utf-8")
    print(done.stdout + done.stderr)
    check("the quick calculation gives PoB's own numbers", " compared, 0 different" in done.stdout)

    text, error = tool("stats", {"build": "does not exist"}, show=False)
    check("missing build is reported", error)
    text, error = tool("rebuild_guide", {}, show=False)
    check("rebuild refuses to overwrite by default", error and "exists" in text)
    name = "zz mcp test"
    target = os.path.join(os.path.expanduser("~"), "Documents", "Path of Building (PoE2)", "Builds", name + ".xml")
    if not os.path.exists(target):
        text, error = tool("rebuild_guide", {"name": name})
        check("guide rebuilt with no missing nodes", not error and os.path.exists(target) and len(re.findall(r" 0 missing", text)) == 4)
        if os.path.exists(target):
            os.remove(target)  # our own test output

    report = os.path.join(HERE, "..", "data", "triage_report.md")
    before = open(report, "rb").read() if os.path.exists(report) else None
    text, error = tool("triage_items", {"items": items["ring1"] + "\n=====\nRarity: Normal\nCrude Bow", "prices": False})
    check("triage without network", not error and "Item triage (2)" in text)
    check("items passed as text leave the saved report alone",
          (open(report, "rb").read() if os.path.exists(report) else None) == before)
    text, error = tool("find_upgrades", {"slot": "ring", "base": "Gemini Bow"})
    check("a base of another kind is refused", error and "is a bow" in text)
    text, error = tool("find_upgrades", {"slot": "nose"})
    check("unknown slot is reported", error and "not a base type" in text)
    text, error = tool("compare_item", {"item": "Rarity: Rare\nTest Jewel\nEmerald\n--------\nItem Level: 80\n--------\n"
                                                "15% increased Attack Damage"})
    check("jewels are compared in the tree sockets", not error and "== in Jewel" in text)
    text, error = tool("check_set", {"items": ["slot: Ring 1\n" + items["ring1"], "Rarity: Normal\nCrude Bow"]})
    check("a set is worn together", not error and "Ring 1" in text and "Weapon 1" in text and "EHP" in text)
    text, error = tool("check_set", {"items": ["Rarity: Normal\nCrude Bow", "Rarity: Normal\nCrude Bow"]})
    check("two bows cannot be a set", error and "same slot" in text)
    again, _ = tool("stats", {}, show=False)
    check("a set check leaves the build unchanged", again == first)
    text, error = tool("passive_value", {"loadout": "Hybrid"})
    check("passives are valued", not error and "per point" in text)
    text, error = tool("campaign_rewards", {})
    check("campaign rewards are listed", not error and "campaign rewards are in the build" in text)
    text, error = tool("stats", {"conditions": "conditionNonsense"}, show=False)
    check("an unknown condition is reported", error and "conditionNonsense" in text)
    text, error = tool("spirit_options", {"spirit": 30}, show=False)
    check("spirit options are listed", not error and "Attrition" in text and "Free spirit" in text)
    levels = [int(n) for n in re.findall(r"\(level (\d+)\)", text)]  # any gem: the worn ones are not listed
    check("a spirit gem is shown at a level the attributes allow", levels != [] and min(levels) < 20)
    text, error = tool("augment_value", {"slot": "body"}, show=False)
    check("augments are measured", not error and "Body Armour sockets" in text and "EHP" in text)
    text, error = tool("simulate_set", {"loadout": "Hybrid", "items": ["Rarity: Normal\nCrude Bow"]}, show=False)
    check("a guide stage is simulated with own gear", not error and "Simulated: Hybrid" in text and "Crude Bow" in text)
    text, error = tool("best_supports", {"skill": "Herald of Thunder"}, show=False)
    check("a skill without DPS is not ranked", not error and "no DPS" in text and "nan" not in text)
    again, _ = tool("stats", {}, show=False)
    check("the new tools leave the build unchanged", again == first)
    server.stdin.write(b"not json\n")
    server.stdin.flush()
    check("bad input does not stop the server", json.loads(server.stdout.readline())["error"]["code"] == -32700)
    check("still answering", call("ping")["result"] == {})


def gear(first):
    engine_text = subprocess.run([sys.executable, "-m", "poe2.core.pob_eval", "stats.lua", builds.build_path(), "off="], cwd=ROOT,
                                 capture_output=True, encoding="utf-8").stdout
    needs = lambda t: re.findall(r"(?:Str|Dex|Int) \d+/(\d+)", t)
    check("a disabled skill keeps its attribute requirements", needs(engine_text) == needs(first) != [])
    text, error = tool("augment_value", {"slot": "weapon"}, show=False)
    worn_runes = set(re.findall(r"[A-Z][\w' ]+'s Rune[\w ]*", first))
    offered = [line for line in text.splitlines() if re.match(r"\s+[+-]", line)]
    check("a unique rune that is worn is not offered again", not error and offered and not any(r in line for r in worn_runes for line in offered))
    kept = open(builds.WORKING, "rb").read() if os.path.exists(builds.WORKING) else None
    text, error = tool("wear_items", {"items": ["Rarity: Normal\nCrude Bow"]}, show=False)
    check("a working copy wears the item", not error and "Crude Bow, instead of" in text and "Weapon 1: Crude Bow" in text)
    text, error = tool("stats", {"build": "working"}, show=False)
    check("the working copy is a build for the other tools", not error and "working.xml" in text and text != first)
    os.remove(builds.WORKING)  # our own test output
    if kept is not None:
        with open(builds.WORKING, "wb") as f:
            f.write(kept)
    text, error = tool("fix_requirements", {}, show=False)
    check("requirements of the worn items are checked", not error and "Worn items" in text and "Dexterity" in text)
    text, error = tool("fix_requirements", {"item": "Rarity: Normal\nGemini Bow", "slot": "Weapon 1"}, show=False)
    check("requirements of an item are checked", not error and "Gemini Bow in Weapon 1" in text)
    text, error = tool("price_item", {"item": "not an item"}, show=False)
    check("only an item can be priced", error and "Ctrl+Alt+C" in text)
    text, error = tool("gem_quality", {}, show=False)
    check("gem quality is measured", not error and "Quality PoB can measure" in text)
    text, error = tool("corrupt_value", {"item": "Rarity: Rare\nX\nGemini Bow\n--------\nItem Level: 80\n--------\n100% increased Physical Damage"}, show=False)
    check("corruption outcomes are measured", not error and "increased Attack Speed" in text and "All outcomes together" in text)
    text, error = tool("corrupt_value", {"item": "Rarity: Rare\nX\nGemini Bow\n--------\nItem Level: 80\n--------\nCorrupted"}, show=False)
    check("a corrupted item cannot be corrupted", error and "corrupted already" in text)

    calls = {"skills": "Damage to ONE target", "weak_spots": "Why this character dies", "polish": "each measured alone", "condition_value": "conditionEnemyShocked", "affinity_value": "Pale Sovereign's Demand",
             "timeless_value": "an average jewel", "weapon_set_value": "Passives for one weapon set"}
    for name, wanted in calls.items():
        text, error = tool(name, {}, show=False)
        check(name + " answers", not error and wanted in text)


def swaps(first):
    text, error = tool("passive_swaps", {"points": 3}, show=False)
    check("passive swaps are searched", not error and "Plan for 3 points" in text and "Swaps without new points" in text)


def instills(first):
    text, error = tool("instill_value", {"max_price": 20}, show=False)
    check("instills are ranked", not error and "Best up to 20 ex" in text)


def craft(first):
    bow = "Rarity: Rare\nTest Bow\nGemini Bow\n--------\nItem Level: 82\n--------\n%s"
    text, error = tool("craft_odds", {"item": bow % "Adds 8 to 207 Lightning Damage (fractured)\n140% increased Physical Damage",
                                      "spare_attributes": 200})
    # whether a plan reaches the goal depends on the bow worn now, so both answers are right
    check("crafting odds are given", not error and "fractured, stays" in text and "Chaos Orb" in text and "when to stop" in text
          and ("reach the goal" in text or "none reaches the goal" in text))
    text, error = tool("craft_odds", {"item": bow % "140% increased Physical Damage\n--------\nCorrupted"})
    check("a corrupted item is refused", error and "corrupted" in text)
    belt = "Item Class: Belts\nRarity: Rare\nTest Strap\nHeavy Belt\n--------\nItem Level: 82\n--------\n+150 to maximum Life\n+42% to Fire Resistance"
    text, error = tool("sell_plan", {"item": belt, "price": 5, "refresh": 0})
    check("a sale is planned with saved prices", not error and "Free places: 2 prefix, 2 suffix" in text and "list at ~5 ex" in text)
    text, error = tool("sell_plan", {"item": belt + "\n--------\nCorrupted", "price": 5, "refresh": 0})
    check("a corrupted item cannot be improved for sale", error and "price_item" in text)
    text, error = tool("sell_plan", {"item": belt.replace("Belts", "Foci").replace("Heavy Belt", "Tasalian Focus"), "price": 5, "refresh": 0})
    check("an item the build cannot wear can still be sold", not error and "Foci" in text)
    blank = "Item Class: Belts\nRarity: Normal\nExceptional Utility Belt\n--------\nItem Level: 82"
    text, error = tool("sell_plan", {"item": blank, "price": 5, "refresh": 0})
    check("a blank Exceptional item is planned too", not error and "Free places: 3 prefix, 3 suffix" in text and "list at ~5 ex" in text)
    text, error = tool("sales", {})
    check("the sales are listed", not error and "Open listings" in text and "of an asking price as income" in text)
    text, error = tool("craft_odds", {"item": "Rarity: Normal\nGemini Bow\n--------\nItem Level: 82", "goal": -50})
    check("a Normal item is made Rare first", not error and "every plan first makes it Rare" in text)
    text, error = tool("best_set", {"budget": 100, "slots": ["nose"]})
    check("best_set names unknown slots", error and "unknown slot nose" in text)


def everything(first):
    text, error = tool("try_changes", {"changes": ["item: Rarity: Normal\nRuby Ring @ Ring 2", "quality: Helmet", "off: " + config.SKILLS[-1]]})
    check("changes of different kinds are measured together", not error and "Ring 2, instead of" in text and "All of it" in text)
    text, error = tool("try_changes", {"changes": ["rune: Nope @ Weapon 1"]})
    check("a wrong name is reported in plain words", error and "PoB knows no augment called Nope" in text and ".lua" not in text)
    text, error = tool("what_next", {"budget": 100})
    check("everything is ranked in one list", not error and "best first" in text and "PoB counts nothing for" in text)
    check("bones and reforging of the worn items are in it", "Bones and reforging on the worn items" in text and "not judged" not in text)
    check("a jewel socket nearby, if any, comes with a jewel", "jewel socket #" not in text or "middle rolls of: " in text)


def supports(first):
    text, error = tool("best_supports", {"skill": "Bow Shot", "sockets": 5})
    check("a skill that takes no jeweller's orb says so", not error and "Jeweller's Orbs do not work" in text)  # the sockets: test_engine.py
    text, error = tool("best_supports", {"skill": "Lightning Arrow", "sockets": 5}, show=False)
    check("supports search", "BEST 5 sockets" in text and not error and "Jeweller's Orbs do not work" not in text)


PARTS = {"quick": quick, "gear": gear, "swaps": swaps, "instills": instills, "supports": supports, "craft": craft, "everything": everything}
wanted = sys.argv[1:] or ["quick"]
unknown = [name for name in wanted if name not in PARTS]
if unknown:
    sys.exit("unknown part %s: use %s" % (", ".join(unknown), ", ".join(PARTS)))

check("initialize", call("initialize", {"protocolVersion": "2025-06-18"})["result"]["serverInfo"]["name"] == "pob")
server.stdin.write(b'{"jsonrpc":"2.0","method":"notifications/initialized"}\n')
check("every tool is listed", len(call("tools/list")["result"]["tools"]) == 41)
check("unknown method", call("nope")["error"]["code"] == -32601)

text, error = tool("list_builds", {})
check("builds listed", config.BUILD in text and not error)

first, error = tool("stats", {})
check("character stats are reported", re.search(r"Life \d{3,}", first) and "Spirit " in first and not error)
for name in wanted:
    PARTS[name](first)
again, _ = tool("stats", {}, show=False)
check("the build is unchanged at the end", again == first)

server.stdin.close()
server.wait(timeout=30)
print("\n%d failure(s)" % len(failures))
sys.exit(1 if failures else 0)
