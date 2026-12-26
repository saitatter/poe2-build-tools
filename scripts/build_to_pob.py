"""Convert PoE2 in-game .build files (Maxroll export) into one Path of Building (PoE2) XML.

Usage: python build_to_pob.py [--builds DIR] [--gear FILE] [--out FILE] [--level N] [--planner ID|FILE]
Each .build becomes a tree spec, a skill set and an item set with the same title (a PoB loadout).
The .build export has no attribute choices, ascendancy choice or jewels, so those come from the Maxroll
planner data. Attribute nodes the planner leaves open are written as Strength: run
pob_fit_attributes.lua on the result to move some to Dex/Int until the requirements are met.
"""
import argparse, glob, json, os, re, sys, urllib.request
import xml.etree.ElementTree as ET

import config

if hasattr(sys.stdout, "reconfigure"):
    sys.stdout.reconfigure(encoding="utf-8")
ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
POB = os.path.join(os.environ["APPDATA"], "Path of Building Community (PoE2)")
TREE_VERSION = "1_0"
# Story reward nodes (PoB 0.27+ keeps quest rewards on the tree); the guide builds assume all the fixed ones.
QUEST_NODES = [34570, 46213, 14354, 55625, 17386, 49123, 48343, 49308, 9654]
JEWEL_BASES = {"JewelStr": "Ruby", "JewelDex": "Emerald", "JewelInt": "Sapphire", "JewelDiamond": "Diamond"}
JEWEL_STATS = {
    "maximum_mana_%_gained_on_kill": "Recover {}% of maximum Mana on Kill",
    "base_damage_removed_from_mana_before_life_%": "{}% of Damage is taken from Mana before Life",
    "elemental_damage_+%": "{}% increased Elemental Damage",
    "maximum_energy_shield_+%": "{}% increased maximum Energy Shield",
    "attack_damage_+%": "{}% increased Attack Damage",
    "base_projectile_speed_+%": "{}% increased Projectile Speed",
    "attack_speed_+%": "{}% increased Attack Speed",
}
# Unique jewels cannot be named from stat ids: texts read from the planner's tooltips.
UNIQUE_JEWELS = {
    frozenset({("unique_jewel_specific_skill_level_+_skill", 156), ("unique_jewel_specific_skill_level_+_level", 2)}):
        ("Prism of Belief", ["+2 to Level of all Lightning Arrow Skills", "Corrupted"]),
    frozenset({("unique_jewel_conquerors_demand_lesser_affinity_selection", 15),
               ("unique_jewel_conquerors_demand_medium_affinity_selection", 25),
               ("unique_jewel_conquerors_demand_greater_affinity_selection", 8)}):
        ("Pale Sovereign's Demand", ["Grants Lesser Assault Affinity", "Grants Moderate Anima Affinity",
                                     "Grants Greater Anima Affinity"]),
}
SLOTS = {"Weapon1": "Weapon 1", "Offhand1": "Weapon 2", "Helm1": "Helmet", "BodyArmour1": "Body Armour",
         "Gloves1": "Gloves", "Boots1": "Boots", "Amulet1": "Amulet", "Belt1": "Belt",
         "Ring1": "Ring 1", "Ring2": "Ring 2"}


def read(path):
    with open(path, encoding="utf-8-sig") as f:
        return f.read()


def load_nodes():
    """stringId -> (numeric node id, node name)."""
    text = read(os.path.join(POB, "TreeData", TREE_VERSION, "tree.lua"))
    nodes, node_id, name = {}, None, None
    for line in text.splitlines():
        m = re.match(r"\t\t\[(\d+)\]=\{", line)
        if m:
            node_id, name = int(m.group(1)), None
            continue
        m = re.match(r'\t\t\tname="(.*)",?$', line)
        if m:
            name = m.group(1)
        m = re.match(r'\t\t\tstringId="([^"]+)"', line)
        if m and node_id is not None:
            nodes[m.group(1)] = (node_id, name)
    return nodes


def load_choices():
    """node id -> option effect ids, for choice nodes (e.g. Point Blank / Far Shot)."""
    text = read(os.path.join(POB, "TreeData", TREE_VERSION, "tree.lua"))
    choices = {}
    for block in re.split(r"^\t\t(?=\[\d+\]=\{)", text, flags=re.M):
        m = re.match(r"\[(\d+)\]=\{", block)
        if m and "isMultipleChoiceVariant=true" in block:
            choices[int(m.group(1))] = [int(e) for e in re.findall(r"effectId=(\d+)", block)]
    return choices


def load_planner(source):
    """Maxroll planner data: profile name -> (passive variant, items)."""
    if os.path.exists(source):
        raw = json.loads(read(source))
    else:
        request = urllib.request.Request("https://planners.maxroll.gg/profiles/poe2/" + source,
                                         headers={"User-Agent": "build-converter"})
        with urllib.request.urlopen(request, timeout=30) as response:
            raw = json.load(response)
    data = json.loads(raw["data"]) if isinstance(raw["data"], str) else raw["data"]
    return {p["name"]: p["passives"]["variants"][0] for p in data["profiles"]}, data["items"]


def final_nodes(variant):
    """Node ids of a planner variant after replaying its allocation history."""
    nodes = []
    for step in variant["history"]:
        if isinstance(step, int):
            nodes.append(step)
            continue
        nodes += step.get("add", [])
        for node in step.get("remove", []):
            if node in nodes:
                nodes.remove(node)
    return nodes


def jewel_to_pob(item):
    """Planner jewel -> PoB raw item text, or None if it cannot be translated."""
    stats = item.get("stats", {}).get("explicit", {})
    base = JEWEL_BASES.get(item["base"].split("/")[-1])
    if item.get("rarity") == "unique":
        known = UNIQUE_JEWELS.get(frozenset(stats.items()))
        return known and "\n".join(["Rarity: Unique", known[0], base] + known[1])
    if not base or any(k not in JEWEL_STATS for k in stats):
        return None
    return "\n".join(["Rarity: Rare", "Guide Jewel", base] + [JEWEL_STATS[k].format(v) for k, v in stats.items()])


def load_gems():
    text = read(os.path.join(POB, "Data", "Gems.lua"))
    gems = {}
    for block in re.split(r'\n\t\["', text):
        fields = dict(re.findall(r'\n\t\t(name|gameId|variantId|grantedEffectId) = "([^"]*)"', block))
        if "gameId" in fields:
            gems.setdefault(fields["gameId"], fields)
    return gems


def plain(markup):
    """Drop the in-game text markup, keep the words."""
    text = re.sub(r"<[^>]*>", "", markup or "")
    return text.replace("{", "").replace("}", "").replace("\r", "")


def game_item_to_pob(block):
    """Game Ctrl+C text (normal or advanced) -> PoB raw item text."""
    out, implicit, unique = [], False, "Rarity: Unique" in block
    for line in block.strip().splitlines():
        line = line.rstrip()
        if line.startswith("{"):
            implicit = "Implicit" in line
            continue
        if line == "--------":
            implicit = False
        if unique and out and out[-1] == "--------" and line.startswith("Fanatics"):
            break
        line = re.sub(r"(?<=\d)\([\d.]+-[\d.]+\)", "", line)
        if implicit and line != "--------":
            line += " (implicit)"
        out.append(line)
    return "\n".join(out)


def load_gear(path):
    """File with '===== slot =====' headers followed by the copied item text."""
    slot_names = {"bow": "Weapon 1", "quiver": "Weapon 2", "helmet": "Helmet", "body": "Body Armour",
                  "gloves": "Gloves", "boots": "Boots", "belt": "Belt", "amulet": "Amulet",
                  "ring1": "Ring 1", "ring2": "Ring 2"}
    parts = re.split(r"^===== (\w+) =====$", read(path), flags=re.M)
    return {slot_names[k]: game_item_to_pob(v) for k, v in zip(parts[1::2], parts[2::2]) if k in slot_names}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--builds", default=os.path.join(ROOT, "builds"))
    ap.add_argument("--gear", default=os.path.join(ROOT, "data", "current_gear.txt"))
    ap.add_argument("--out", default=os.path.join(os.path.expanduser("~"), "Documents", "Path of Building (PoE2)",
                                                   "Builds", config.GUIDE_BUILD + ".xml"))
    ap.add_argument("--level", type=int, default=100)
    ap.add_argument("--planner", default=config.PLANNER, help="Maxroll planner id, or a saved copy of its JSON")
    ap.add_argument("--active", default="Hybrid Endgame", help="variant opened by default")
    args = ap.parse_args()

    order = ["Early", "Hybrid", "Hybrid Endgame", "Mana Aspirational"]
    files = glob.glob(os.path.join(args.builds, "*.build"))
    if not files:
        sys.exit("No .build files in " + args.builds)
    title_of = lambda p: os.path.splitext(os.path.basename(p))[0].split(" - ")[-1].strip()
    files.sort(key=lambda p: order.index(title_of(p)) if title_of(p) in order else 99)
    active = next((i for i, p in enumerate(files, 1) if title_of(p) == args.active), 1)

    nodes, gems, choices = load_nodes(), load_gems(), load_choices()
    profiles, planner_items = load_planner(args.planner)
    jewel_ids = {}
    gear = load_gear(args.gear) if os.path.exists(args.gear) else {}
    missing = []

    root = ET.Element("PathOfBuilding2")
    build = ET.SubElement(root, "Build", level=str(args.level), targetVersion="0_1", className="Ranger",
                          ascendClassName="Deadeye", viewMode="TREE", mainSocketGroup="1")
    tree = ET.SubElement(root, "Tree", activeSpec=str(active))
    skills = ET.SubElement(root, "Skills", activeSkillSet=str(active), defaultGemLevel="normalMaximum",
                           defaultGemQuality="0")
    items = ET.SubElement(root, "Items", activeItemSet=str(active))
    for i, (slot, raw) in enumerate(gear.items(), 1):
        ET.SubElement(items, "Item", id=str(i)).text = "\n" + raw + "\n"
    item_ids = {slot: i for i, slot in enumerate(gear, 1)}
    notes = ["Sursa: https://maxroll.gg/poe2/planner/" + (config.PLANNER if os.path.exists(args.planner) else args.planner),
             "Itemele din fiecare set sunt cele echipate de tine; prioritatile din ghid sunt in notele sloturilor.",
             "Atribute: alegerile din planner, restul dupa cerinte. Nivelurile gemelor sunt aproximate (18).",
             "Itemele sunt ale tale, nu cele din ghid, deci DPS-ul nu e cel din Maxroll."]

    for i, path in enumerate(files, 1):
        data, title = json.loads(read(path)), title_of(path)
        ids, sets = [], {1: [], 2: []}
        attributes = {"str": [], "dex": [], "int": []}
        variant, chosen = profiles[title], []
        for p in data["passives"]:
            node = nodes.get(p["id"])
            if not node:
                missing.append(title + ": passive " + p["id"])
                continue
            ids.append(node[0])
            choice = variant["attributes"].get(str(node[0]), 0)
            if node[1] == "Attribute":
                attributes[("str", "dex", "int")[choice]].append(node[0])
            if node[0] in choices:
                chosen.append((node[0], choices[node[0]][choice]))
            if p.get("weapon_set") in (1, 2):
                sets[p["weapon_set"]].append(node[0])
        spec = ET.SubElement(tree, "Spec", title=title, treeVersion=TREE_VERSION, classInternalId="2",
                             ascendancyInternalId=data.get("ascendancy", ""),
                             nodes=",".join(map(str, ids + QUEST_NODES)))
        for n, members in sets.items():
            if members:
                ET.SubElement(spec, "WeaponSet%d" % n, nodes=",".join(map(str, members)))
        overrides = ET.SubElement(spec, "Overrides")
        for node_id, effect in chosen:
            ET.SubElement(overrides, "VariantOverride", nodeId=str(node_id), effectId=str(effect))
        ET.SubElement(overrides, "AttributeOverride",
                      **{k + "Nodes": ",".join(map(str, v)) for k, v in attributes.items()})
        sockets = ET.SubElement(spec, "Sockets")
        for socket, index in variant["jewels"].items():
            if index not in jewel_ids:
                raw = jewel_to_pob(planner_items[str(index)])
                if not raw:
                    missing.append(title + ": jewel %s" % index)
                    continue
                jewel_ids[index] = len(gear) + len(jewel_ids) + 1
                element = ET.Element("Item", id=str(jewel_ids[index]))
                element.text = "\n" + raw + "\n"
                items.insert(jewel_ids[index] - 1, element)
            ET.SubElement(sockets, "Socket", nodeId=socket, itemId=str(jewel_ids[index]))

        skill_set = ET.SubElement(skills, "SkillSet", id=str(i), title=title)
        for group in data.get("skills", []):
            node = ET.SubElement(skill_set, "Skill", enabled="true", mainActiveSkill="1")
            for n, gem in enumerate([group] + group.get("support_skills", [])):
                gem_id = gem if isinstance(gem, str) else gem["id"]
                # The game files mix "Items/Gem/" and "Items/Gems/".
                info = gems.get(gem_id) or gems.get(gem_id.replace("/Gems/", "/Gem/")) \
                    or gems.get(gem_id.replace("/Gem/", "/Gems/"))
                if not info:
                    missing.append(title + ": gem " + gem_id)
                    continue
                ET.SubElement(node, "Gem", nameSpec=info.get("name", ""), gemId=info["gameId"],
                              variantId=info.get("variantId", ""), skillId=info.get("grantedEffectId", ""),
                              level="18" if n == 0 else "1", quality="0", enabled="true",
                              enableGlobal1="true", enableGlobal2="true", count="1")

        item_set = ET.SubElement(items, "ItemSet", id=str(i), title=title, weaponSet="1")
        slot_notes = {SLOTS[s["inventory_id"]]: plain(s.get("additional_text"))
                      for s in data.get("inventory_slots", []) if s["inventory_id"] in SLOTS}
        for slot in SLOTS.values():
            attrs = {"name": slot, "itemId": str(item_ids.get(slot, 0))}
            if slot in slot_notes:
                attrs["note"] = slot_notes[slot]
            ET.SubElement(item_set, "Slot", **attrs)
        notes.append("\n=== %s ===\n" % title + "\n".join(
            "%s:\n%s\n" % (slot, text) for slot, text in slot_notes.items()))

    ET.SubElement(root, "Notes").text = "\n".join(notes)
    os.makedirs(os.path.dirname(args.out), exist_ok=True)
    ET.ElementTree(root).write(args.out, encoding="UTF-8", xml_declaration=True)
    print("Wrote", args.out)
    print("Variants:", ", ".join(map(title_of, files)), "| gear items:", len(gear), "| jewels:", len(jewel_ids))
    print("Unresolved:", len(missing))
    for m in missing[:20]:
        print("  ", m)


if __name__ == "__main__":
    main()
