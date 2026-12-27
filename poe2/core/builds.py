"""Saved Path of Building files: finding, reading and combining them."""
import os
import xml.etree.ElementTree as ET

from poe2.core import config
from poe2.core.pob_engine import load_build


WORKING = os.path.join(config.ROOT, "data", "working.xml")  # written by character/wear.py


def build_path(name=None):
    name = name or config.BUILD
    if name == "working":
        if not os.path.isfile(WORKING):
            raise ValueError("there is no working copy: make one with wear_items")
        return WORKING
    for path in (name, os.path.join(config.BUILDS, name), os.path.join(config.BUILDS, name + ".xml")):
        if os.path.isabs(path) and os.path.isfile(path):
            return path
    raise ValueError("build not found: %s (see list_builds)" % name)


def load(name=None):
    return load_build(build_path(name))


def active(root, section, child, attribute):
    """The active child of <Items>, <Skills>, <Tree>... (the first one if the file does not say)."""
    parent = root.find(section)
    found = parent.findall(child)
    return next((c for c in found if c.get("id") == parent.get(attribute)), found[0])


def worn(root, slots=None):
    """{slot: item text} of the active item set."""
    texts = {i.get("id"): (i.text or "").strip() for i in root.find("Items").findall("Item")}
    return {s.get("name"): texts[s.get("itemId")] for s in active(root, "Items", "ItemSet", "activeItemSet").findall("Slot")
            if texts.get(s.get("itemId")) and (slots is None or s.get("name") in slots)}


def dress(target_xml, source_xml, loadout):
    """target_xml with the equipment, charms, flasks and settings of source_xml in the item set of a loadout. Jewels
    stay as they are, because their sockets belong to the tree."""
    target, source = ET.fromstring(target_xml), ET.fromstring(source_xml)
    items = target.find("Items")
    chosen = [s for s in items.findall("ItemSet") if s.get("title", "Default") == loadout]
    if not chosen:
        raise ValueError("no loadout %s: use one of %s" % (loadout, ", ".join(
            s.get("title", "Default") for s in items.findall("ItemSet"))))
    slots = {s.get("name"): s for s in chosen[0].findall("Slot")}
    number = max([int(i.get("id")) for i in items.findall("Item")] or [0])
    for name in slots:
        if not name.startswith("Jewel"):
            slots[name].set("itemId", "0")
    for name, text in worn(source).items():
        if name.startswith("Jewel"):
            continue
        number += 1
        item = ET.Element("Item", {"id": str(number)})
        item.text = "\n" + text + "\n"
        items.insert(0, item)
        slot = slots[name] if name in slots else ET.SubElement(chosen[0], "Slot", {"name": name})
        slot.set("itemId", str(number))
    settings, old = source.find("Config"), target.find("Config")
    if settings is not None:
        if old is not None:
            target.remove(old)
        target.append(settings)
    return ET.tostring(target, encoding="utf-8")
