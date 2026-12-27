"""A working copy of the build with items and runes put on, for gear that is bought but not yet in the import, or only planned.

Usage: python -m poe2.character.wear [ITEM...] [--augment "Greater Adept Rune @ Body Armour 1"]... [--build NAME]
ITEM: as for check_set. The copy is data/working.xml; every tool takes it as build "working". The saved build is not changed.
"""
import argparse, os

from poe2.core import builds, cli, config
from poe2.core.measure import text_file
from poe2.core.pob_engine import Engine
from poe2.trade.check_set import parse
from poe2.trade.listings import pob_text


def augment(text):
    """"Greater Adept Rune @ Body Armour 2" -> slot, socket (default 1) and name, separated by tabs."""
    name, _, place = (part.strip() for part in text.partition("@"))
    slot, _, number = place.rpartition(" ")
    if not (slot and number.isdigit()) or slot == "Ring" or place.startswith("Weapon") and place.count(" ") == 1:
        slot, number = place, "1"
    if not name or not slot:
        raise ValueError("write an augment as: Greater Adept Rune @ Body Armour 1")
    return "%s\t%s\t%s" % (slot, number, name)


def wear(engine, xml, items=(), augments=()):
    if not items and not augments:
        raise ValueError("give items or augments to put on")
    texts = []
    for item in items:
        _, slot, body, entry = parse(item)
        if entry and body == pob_text(entry["item"]):  # no rune was added by hand
            body = pob_text(entry["item"], named=True)
        texts.append("%s\n%s" % (slot, body))
    os.makedirs(os.path.dirname(builds.WORKING), exist_ok=True)
    with text_file(texts) as first, text_file([augment(a) for a in augments]) as second:
        lines = engine.run("wear.lua", xml, {"items": first if texts else None, "augments": second if augments else None,
                                             "out": builds.WORKING.replace("\\", "/")}).splitlines()
    rows = [line.split("\t") for line in lines]
    text = ["%s: %s, instead of %s" % (r[1], r[2], r[3]) if r[0] == "worn" else "%s socket %s: %s, instead of %s" % tuple(r[1:]) for r in rows]
    return "\n".join(text + ["Saved as a working copy. Pass build=\"working\" to the other tools; the saved build is unchanged."])


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("items", nargs="*", metavar="ITEM")
    parser.add_argument("--augment", action="append", default=[])
    parser.add_argument("--build", default=config.BUILD)
    args = parser.parse_args()
    items = [os.path.abspath(i) if os.path.isfile(i) else i for i in args.items]
    cli.run(lambda: wear(Engine(), builds.load(args.build), items, args.augment))


if __name__ == "__main__":
    main()
