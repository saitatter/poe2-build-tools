"""What the changes between two saves of a build did to its damage and defence, and which change did it."""
import copy
import xml.etree.ElementTree as ET

from poe2.core import builds, config
from poe2.core.measure import boss, gains, numbers
from poe2.core.pob_engine import PobError

MOST = 14  # changes measured one by one


def _groups(root):
    """{(first gem, how many of that name came before): element} of the active skill set"""
    found, seen = {}, {}
    for group in builds.active(root, "Skills", "SkillSet", "activeSkillSet").findall("Skill"):
        gem = group.find("Gem")
        if gem is not None and gem.get("nameSpec"):
            name = gem.get("nameSpec")
            found[name, seen.get(name, 0)] = group
            seen[name] = seen.get(name, 0) + 1
    return found


def _gems(group):
    return None if group is None else [(g.get("nameSpec"), g.get("level"), g.get("quality"), g.get("enabled")) for g in group.findall("Gem")]


def _spec(root):
    tree = root.find("Tree")
    specs = tree.findall("Spec")
    at = int(tree.get("activeSpec") or 1)
    return specs[at - 1 if at <= len(specs) else 0]


def _add(root, text):
    """The id of a new item with this text."""
    items = root.find("Items")
    number = str(max([int(i.get("id")) for i in items.findall("Item")] or [0]) + 1)
    item = ET.Element("Item", {"id": number})
    item.text = "\n" + text + "\n"
    items.insert(0, item)
    return number


def _jewels(root):
    texts = {i.get("id"): (i.text or "").strip() for i in root.find("Items").findall("Item")}
    return {s.get("nodeId"): texts.get(s.get("itemId"), "") for s in _spec(root).iter("Socket") if s.get("itemId", "0") != "0"}


def variants(old_xml, new_xml):
    """[(what changed, the new build with that one thing as it was before)]"""
    old, new = ET.fromstring(old_xml), ET.fromstring(new_xml)
    found = []

    def variant(name, change):
        root = copy.deepcopy(new)
        change(root)
        found.append((name, ET.tostring(root, encoding="utf-8")))
    before, after = builds.worn(old), builds.worn(new)
    title = lambda text: (text.split("\n")[1].strip() if text else "nothing")
    for slot in sorted(set(before) | set(after)):
        if before.get(slot) != after.get(slot) and not slot.startswith("Jewel"):
            def put(root, slot=slot):
                chosen = builds.active(root, "Items", "ItemSet", "activeItemSet")
                place = next((s for s in chosen.findall("Slot") if s.get("name") == slot), None)
                if place is None:
                    place = ET.SubElement(chosen, "Slot", {"name": slot})
                place.set("itemId", _add(root, before[slot]) if slot in before else "0")
            variant("%s: %s -> %s" % (slot, title(before.get(slot)), title(after.get(slot))), put)
    was, now = _groups(old), _groups(new)
    for key in sorted(set(was) | set(now)):
        gone, come = _gems(was.get(key)), _gems(now.get(key))
        if gone != come:
            def back(root, key=key):
                chosen = builds.active(root, "Skills", "SkillSet", "activeSkillSet")
                mine = _groups(root).get(key)
                at = list(chosen).index(mine) if mine is not None else len(chosen)
                if mine is not None:
                    chosen.remove(mine)
                if key in was:
                    chosen.insert(at, copy.deepcopy(was[key]))
            lost, got = [g for g in gone or [] if g not in (come or [])], [g for g in come or [] if g not in (gone or [])]
            show = lambda gems: ", ".join("%s %s%s" % (n, level, "/%s%%" % quality if quality not in (None, "0") else "") for n, level, quality, _ in gems) or "nothing"
            variant("%s: %s -> %s" % (key[0], show(lost), show(got)), back)
    if _spec(old).get("nodes") != _spec(new).get("nodes") or _jewels(old) != _jewels(new):
        def tree(root):
            mine, theirs = _spec(root), copy.deepcopy(_spec(old))
            jewels = _jewels(old)
            for socket in theirs.iter("Socket"):
                if socket.get("nodeId") in jewels:
                    socket.set("itemId", _add(root, jewels[socket.get("nodeId")]))
            parent = root.find("Tree")
            at = list(parent).index(mine)
            parent.remove(mine)
            parent.insert(at, theirs)
        variant("passive tree and jewels", tree)
    return found


def measured(engine, xml):
    """The numbers of a build, "dps" as {skill: damage}; a skill that is not in the build has none."""
    row, dps = None, {}
    for skill in config.SKILLS:
        try:
            found = numbers(engine.run("numbers.lua", xml, boss(skill)).split("\t"))
        except PobError as error:
            if "skill not found" not in str(error):
                raise
            continue
        dps[skill], row = found["dps"], row or found
    return dict(row, dps=dps) if row else None


def against(new, old):
    """(damage % per skill in both builds, EHP %)"""
    shared = [s for s in new["dps"] if s in old["dps"]]
    dps, ehp, _ = gains(dict(new, dps=[new["dps"][s] for s in shared]), dict(old, dps=[old["dps"][s] for s in shared])) if shared else ([], 0, 0)
    return dict(zip(shared, dps)), ehp


def report(engine, old_xml, new_xml):
    changes = variants(old_xml, new_xml)
    if not changes:
        return ""
    old, new = measured(engine, old_xml), measured(engine, new_xml)
    if not old or not new:
        return "The skills in config.json are not in both builds, so the change was not measured."
    dps, ehp = against(new, old)
    lines = ["What the changes did (against a Pinnacle boss):"]
    lines += ["  %s: DPS %.0f -> %.0f (%+.1f%%)" % (s, old["dps"][s], new["dps"][s], d) for s, d in dps.items()]
    lines.append("  EHP %.0f -> %.0f (%+.1f%%)" % (old["ehp"], new["ehp"], ehp))
    rows = []
    for name, xml in changes[:MOST]:
        try:
            without = measured(engine, xml)
        except PobError:
            without = None
        if not without:
            rows.append((0, "  not measured: " + name))
            continue
        gain, tougher = against(new, without)
        size = sum(gain.values()) / len(gain) + config.EHP_WEIGHT * tougher if gain else 0
        parts = ["%s %+.1f%%" % pair for pair in gain.items() if abs(pair[1]) >= 0.1] + (["EHP %+.1f%%" % tougher] if abs(tougher) >= 0.1 else [])
        rows.append((size, "  %s | %s" % (", ".join(parts) or "nothing PoB can measure", name)))
    lines += ["Each change alone:"] + [text for _, text in sorted(rows, key=lambda r: r[0])]
    lines += ["  %d more changes were not measured" % (len(changes) - MOST)] if len(changes) > MOST else []
    worst = min(rows, key=lambda r: r[0])
    if worst[0] <= -2:
        lines.append("WARNING: this one made the build worse; undo it unless it was meant:%s" % worst[1].split("|", 1)[1])
    return "\n".join(lines)
