"""Update a saved PoB build from the live character, without any window or clicking.

Usage: python pob_sync.py [--build "My build"] [--character Name]
       python pob_sync.py --diff old.xml new.xml

Passive tree, jewels, items and skills are replaced; the old file is backed up to data/backup. Path of Building's
own code does the download with the login made in its Import tab (renew it there about once a week). The token is
never printed or copied out of PoB's settings file.
"""
import argparse, contextlib, os, shutil, subprocess, sys, tempfile, time
import xml.etree.ElementTree as ET

import config
from pob_engine import Engine, PobError, load_build

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
USER = os.path.join(os.path.expanduser("~"), "Documents", "Path of Building (PoE2)")


def pob_is_open():
    listed = subprocess.run(["tasklist", "/FI", "IMAGENAME eq Path of Building-PoE2.exe"], capture_output=True)
    return b"Path of Building" in listed.stdout


def summary(path):
    """level, passive node count, {slot: item}, skill setups of the active sets."""
    root = ET.parse(path).getroot()
    items = {}
    for item in root.find("Items").findall("Item"):
        lines = [l.strip() for l in (item.text or "").strip().splitlines()]
        named = lines[0].split(": ")[-1].upper() in ("RARE", "UNIQUE")
        items[item.get("id")] = ", ".join(lines[1:3]) if named else lines[1]
    sets = root.find("Items").findall("ItemSet")
    active = next((s for s in sets if s.get("id") == root.find("Items").get("activeItemSet")), sets[0])
    slots = {s.get("name"): items.get(s.get("itemId")) for s in active.findall("Slot") if s.get("itemId") != "0"}
    skills = sorted(" + ".join(g.get("nameSpec") for g in s.findall("Gem")) for s in root.find("Skills").iter("Skill"))
    specs = root.find("Tree").findall("Spec")
    active = int(root.find("Tree").get("activeSpec") or 1)
    nodes = specs[active - 1 if active <= len(specs) else 0].get("nodes").split(",")
    return root.find("Build").get("level"), len(nodes), slots, skills


def diff(old, new):
    (level0, nodes0, slots0, skills0), (level1, nodes1, slots1, skills1) = summary(old), summary(new)
    lines = ["level %s -> %s, passive nodes %d -> %d" % (level0, level1, nodes0, nodes1)]
    for slot in sorted(set(slots0) | set(slots1)):
        if slots0.get(slot) != slots1.get(slot):
            lines.append("%s: %s -> %s" % (slot, slots0.get(slot, "empty"), slots1.get(slot, "empty")))
    lines += ["skill removed: " + s for s in skills0 if s and s not in skills1]
    lines += ["skill added: " + s for s in skills1 if s and s not in skills0]
    return "\n".join(lines)


@contextlib.contextmanager
def login():
    """Arguments for scripts that use pob_login.lua; keeps a renewed login, because the old one stops working."""
    settings = os.path.join(USER, "Settings.xml")
    renewed = settings + ".new"
    try:
        yield {"settings": settings.replace("\\", "/"), "newsettings": renewed.replace("\\", "/"),
               "norefresh": "1" if pob_is_open() else "0"}
    finally:
        if os.path.exists(renewed):
            os.replace(renewed, settings)


def sync(name, character):
    path = os.path.join(USER, "Builds", name + ".xml")
    if not os.path.isfile(path):
        raise PobError("no such build: " + path)
    folder = tempfile.mkdtemp(prefix="pob_sync_")
    updated = os.path.join(folder, "build.xml")
    with login() as args:
        text = Engine().run(os.path.join(HERE, "pob_sync.lua"), load_build(path),
                            dict(args, character=character, out=updated.replace("\\", "/")))
    summary(updated)  # refuse to replace the build with something unreadable
    backup = os.path.join(ROOT, "data", "backup", "%s %s.xml" % (name, time.strftime("%Y%m%d-%H%M%S")))
    os.makedirs(os.path.dirname(backup), exist_ok=True)
    shutil.copy2(path, backup)
    shutil.copyfile(updated, path)
    shutil.rmtree(folder, ignore_errors=True)
    note = "\nPoB is open: reopen the build there before saving, or it overwrites this import." if pob_is_open() else ""
    return "%s\nsaved %s\nbackup %s\n%s%s" % (text.strip(), path, backup, diff(backup, path), note)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--build", default=config.BUILD)
    parser.add_argument("--character", default=config.CHARACTER)
    parser.add_argument("--diff", nargs=2, metavar=("OLD", "NEW"))
    args = parser.parse_args()
    failed = False
    try:
        text = diff(*args.diff) if args.diff else sync(args.build, args.character)
    except PobError as error:
        text, failed = str(error), True
    sys.stdout.buffer.write((text + "\n").encode("utf-8"))
    sys.stdout.flush()
    os._exit(1 if failed else 0)  # skip the headless Lua teardown


if __name__ == "__main__":
    main()
