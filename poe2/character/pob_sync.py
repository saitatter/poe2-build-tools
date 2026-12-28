"""Update a saved PoB build from the live character, without any window or clicking.

Usage: python -m poe2.character.pob_sync [--build "My build"] [--character Name]
       python -m poe2.character.pob_sync --diff old.xml new.xml

Passive tree, jewels, items and skills are replaced; the old file is backed up to data/backup. Path of Building's
own code does the download with the login made in its Import tab (renew it there about once a week). The token is
never printed or copied out of PoB's settings file.
"""
import argparse, contextlib, os, shutil, subprocess, tempfile, time
import xml.etree.ElementTree as ET

from poe2.core import cli, config
from poe2.core.pob_engine import Engine, PobError, load_build

ROOT = config.ROOT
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
        extra = [l.partition(": ")[2] for l in lines if l.startswith("Rune: ")]
        extra += [l.partition("}")[2] for l in lines if l.startswith("{enchant}Allocates ")]
        items[item.get("id")] = (", ".join(lines[1:3]) if named else lines[1]) + (" [%s]" % ", ".join(extra) if extra else "")
    sets = root.find("Items").findall("ItemSet")
    active = next((s for s in sets if s.get("id") == root.find("Items").get("activeItemSet")), sets[0])
    slots = {s.get("name"): items.get(s.get("itemId")) for s in active.findall("Slot") if s.get("itemId") != "0"}
    skills = sorted(" + ".join(g.get("nameSpec") for g in s.findall("Gem")) for s in root.find("Skills").iter("Skill"))
    specs = root.find("Tree").findall("Spec")
    active = int(root.find("Tree").get("activeSpec") or 1)
    nodes = specs[active - 1 if active <= len(specs) else 0].get("nodes").split(",")
    return root.find("Build").get("level"), len(nodes), slots, skills


STALE = ("\nNOTHING CHANGED since the last import. If you just changed something in the game, the server may not have it yet: change area or "
         "go to the character selection and import again. Until then use wear_items for what is missing here.")


def diff(old, new):
    (level0, nodes0, slots0, skills0), (level1, nodes1, slots1, skills1) = summary(old), summary(new)
    lines = ["level %s -> %s, passive nodes %d -> %d" % (level0, level1, nodes0, nodes1)]
    for slot in sorted(set(slots0) | set(slots1)):
        if slots0.get(slot) != slots1.get(slot):
            lines.append("%s: %s -> %s" % (slot, slots0.get(slot, "empty"), slots1.get(slot, "empty")))
    lines += ["skill removed: " + s for s in skills0 if s and s not in skills1]
    lines += ["skill added: " + s for s in skills1 if s and s not in skills0]
    return "\n".join(lines) + (STALE if summary(old) == summary(new) else "")


def effect(engine, old, new):
    """What the difference did to the damage and defence. It never stops an import."""
    from poe2.character import effects
    try:
        text = effects.report(engine, load_build(old), load_build(new))
    except (PobError, ValueError, ET.ParseError) as error:
        text = "The effect of the changes could not be measured: %s" % error
    return "\n" + text if text else ""


@contextlib.contextmanager
def login():
    """Arguments for scripts that use login.lua; keeps a renewed login, because the old one stops working."""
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
        engine = Engine()
        text = engine.run("sync.lua", load_build(path),
                            dict(args, character=character, out=updated.replace("\\", "/")))
    summary(updated)  # refuse to replace the build with something unreadable
    backup = os.path.join(ROOT, "data", "backup", "%s %s.xml" % (name, time.strftime("%Y%m%d-%H%M%S")))
    os.makedirs(os.path.dirname(backup), exist_ok=True)
    shutil.copy2(path, backup)
    shutil.copyfile(updated, path)
    shutil.rmtree(folder, ignore_errors=True)
    note = "\nPoB is open: reopen the build there before saving, or it overwrites this import." if pob_is_open() else ""
    return "%s\nsaved %s\nbackup %s\n%s%s%s" % (text.strip(), path, backup, diff(backup, path), effect(engine, backup, path), note)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--build", default=config.BUILD)
    parser.add_argument("--character", default=config.CHARACTER)
    parser.add_argument("--diff", nargs=2, metavar=("OLD", "NEW"))
    args = parser.parse_args()
    cli.run(lambda: diff(*args.diff) + effect(Engine(), *args.diff) if args.diff else sync(args.build, args.character))

if __name__ == "__main__":
    main()
