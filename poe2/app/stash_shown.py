"""What the card of an item says on the stash page, and what can be done with the item."""
from PyQt6.QtWidgets import QMenu

from poe2.app.look import BAD, GOLD, GOOD, menu_head, with_orbs
from poe2.items import affixes
from poe2.items.stash_paint import COLOURS, MUTED, TEXT
from poe2.items.stash_tab import LEGEND, details


def legend(page):
    menu = QMenu(page)
    for style, words in LEGEND:
        menu_head(menu, words, "head" if style == "head" else None)
    return menu


def words(item, rates, kept, plan, zoom, icon_folder, orbs):
    """The text of the card: everything for a kept item, with the crafting plan that was asked for, else in short."""
    parts = [part for part in details(item, rates)[2:] if part[0] != "item"]  # without the title and the line under it
    if not kept:
        end = next((n for n, part in enumerate(parts) if part[0] == "head" and part[1] != "PRICE"), len(parts))
        parts = [part for part in parts[:end] if part[0] not in ("head", "quiet")]
    elif plan:
        parts[1:1] = [("head", "CRAFTING PLAN, ASKED NOW"), ("plain", plan)]
    looks = {"big": (COLOURS.get(item["verdict"], TEXT), 14, 600, 0), "plain": (TEXT, 13, 400, 3), "head": (GOLD, 11, 600, 14), "good": (GOOD, 13, 400, 3),
             "bad": (BAD, 13, 400, 3), "quiet": (MUTED, 13, 400, 3)}
    looks = {style: (colour, round(size * (1 + (zoom - 1) * 0.7)), weight, gap) for style, (colour, size, weight, gap) in looks.items()}
    return "".join("<p style='color:%s; font-size:%dpx; font-weight:%d; margin:%dpx 0 0 0' align='%s'>%s</p>" % (
        looks[style] + ("left" if kept else "center", with_orbs(text.strip("\n"), icon_folder, orbs))) for style, text in parts)


def rows(base, item):
    """What is written on the item, with the tiers and ranges of its modifiers, and how its frame looks."""
    sent = affixes.sent(base, item["text"])
    known = affixes.of_listing(sent) if sent else None
    found = affixes.rows(item["text"], known)
    return found, affixes.look(item, found, known)


def possible(item, busy, free):
    """{tool: whether it can be used on this item now}. busy: its price is being searched; free: whether a job can start."""
    searchable = bool(item) and not item["unidentified"]
    priced = bool(item) and (item.get("worth") is not None or bool((item.get("learned") or {}).get("price")))
    return {"page": searchable, "mods": searchable and not busy, "again": searchable and not busy, "note": priced,
            "listed": bool(item), "sold": bool(item), "withdrawn": bool(item), "undo": bool(item and item.get("mark")),
            "plan": searchable and free and not item["corrupted"] and item["rarity"] in ("Normal", "Magic", "Rare")}
