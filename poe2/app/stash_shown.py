"""What the stash page shows of its items: which are lit up, the legend, and the card beside the mouse."""
import os

from PyQt6.QtCore import QPoint, QRect, QSize, Qt
from PyQt6.QtGui import QCursor
from PyQt6.QtWidgets import QMenu

from poe2.app.look import BAD, GOLD, GOOD, menu_head, with_orbs
from poe2.items import affixes
from poe2.items.items import bare
from poe2.items.stash_paint import COLOURS, MUTED, TEXT, box_of
from poe2.items.stash_tab import LEGEND, details, in_group, matches, total
from poe2.trade.market import Market


class Shown:
    # -- the picture and the card
    def choose(self, group):
        self.group = group
        for name, chip in self.chips.items():
            chip.setText("%s  %d" % (name, sum(in_group(i, name) for i in self.items)))
            chip.setChecked(name == group)
        words = " | ".join(([total(self.items, self.rates)] if self.items else []) + self.notes)
        self.sum.setText(with_orbs(words, self.icon_folder, self.orbs()))
        self.controls()
        self.redraw()
        self.tell()

    def shown(self, item):
        return in_group(item, self.group) and matches(item, self.find.text())

    def redraw(self):
        if self.as_list():
            self.fill_list()
        else:
            self.canvas.stale()

    def look(self, item):
        if item is not self.over:
            self.over = item
            self.canvas.update()
            self.tell()

    def legend(self):
        menu = self.menu = QMenu(self)
        for style, words in LEGEND:
            menu_head(menu, words, "head" if style == "head" else None)
        menu.popup(QCursor.pos())

    def tell(self):
        """Writes the card: everything about the kept or price checked item, else in short the one under the mouse."""
        kept = self.current() if self.opened or not self.pinned else None
        item = kept or self.over
        if not item:
            self.written = None
            self.words.clear()
            self.card.hide()
            return self.planning()
        parts = [part for part in details(item, self.rates)[2:] if part[0] != "item"]  # without the title and the line under it
        if not kept:
            end = next((n for n, part in enumerate(parts) if part[0] == "head" and part[1] != "PRICE"), len(parts))
            parts = [part for part in parts[:end] if part[0] not in ("head", "quiet")]
        elif item["text"] in self.plans:
            parts[1:1] = [("head", "CRAFTING PLAN, ASKED NOW"), ("plain", self.plans[item["text"]])]
        looks = {"big": (COLOURS.get(item["verdict"], TEXT), 14, 600, 0), "plain": (TEXT, 13, 400, 3), "head": (GOLD, 11, 600, 14), "good": (GOOD, 13, 400, 3),
                 "bad": (BAD, 13, 400, 3), "quiet": (MUTED, 13, 400, 3)}
        zoom = self.zoom()
        looks = {style: (colour, round(size * (1 + (zoom - 1) * 0.7)), weight, gap) for style, (colour, size, weight, gap) in looks.items()}
        text = "".join("<p style='color:%s; font-size:%dpx; font-weight:%d; margin:%dpx 0 0 0' align='%s'>%s</p>" % (
            looks[style] + ("left" if kept else "center", with_orbs(words.strip("\n"), self.icon_folder, self.orbs()))) for style, words in parts)
        if text != self.written:  # writing the same again would scroll back to the top
            self.written = text
            self.words.setHtml(text)
        self.planning()
        self.place()

    def place(self):
        """Puts the card beside its item."""
        kept = self.current() if self.opened or not self.pinned else None
        item = kept or self.over
        if item and self.written:
            top = self.bar.parentWidget().height()  # the buttons and the progress stay free
            self.card.show_at(self.where(item), bool(kept), QRect(0, top, self.width(), self.height() - top), item, *self.shown_rows(item), self.zoom())

    def where(self, item):
        """The place of an item on this page, None when it is not to be seen."""
        if not any(item is one for one in self.items):
            return None
        if not self.as_list():
            if not self.canvas.scale:
                return None
            ratio = self.canvas.devicePixelRatioF()
            left, top, right, bottom = (round(v / ratio) for v in box_of(item, self.grid, self.canvas.scale, self.canvas.at))
            return QRect(self.canvas.mapTo(self, QPoint(left, top)), QSize(right - left, bottom - top))
        for n in range(self.rows.topLevelItemCount()):
            line = self.rows.topLevelItem(n)
            if self.items[line.data(0, Qt.ItemDataRole.UserRole)] is item:
                box = self.rows.visualItemRect(line)
                inside = box.intersected(self.rows.viewport().rect())
                return QRect(self.rows.viewport().mapTo(self, inside.topLeft()), inside.size()) if not inside.isEmpty() else None
        return None

    def zoom(self):
        """How large the letters of the card are: as in the game, whose text grows with the height of the window."""
        return max(1.0, min(1.6, self.height() / 850))

    def shown_rows(self, item):
        """What is written on the item, with the tiers and ranges of its modifiers, and how its frame looks."""
        file = affixes.file_of(self.base)
        changed = os.path.getmtime(file) if os.path.exists(file) else 0
        if changed != self.tiers[0]:
            self.tiers = changed, Market._load(file)
        sent = self.tiers[1].get(bare(item["text"]))
        known = affixes.of_listing(sent) if sent else None
        rows = affixes.rows(item["text"], known)
        return rows, affixes.look(item, rows, known)

    def possible(self, item):
        """{tool: whether it can be used on this item now}"""
        searchable = bool(item) and not item["unidentified"]
        priced = bool(item) and (item.get("worth") is not None or bool((item.get("learned") or {}).get("price")))
        busy = self.single is not None or bool(self.pricing() and item is self.pinned)  # a tab that is being priced is written by that job
        return {"page": searchable, "mods": searchable and not busy, "again": searchable and not busy, "note": priced,
                "listed": bool(item), "sold": bool(item), "withdrawn": bool(item), "undo": bool(item and item.get("mark")),
                "plan": searchable and not self.job and not self.outside and not item["corrupted"] and item["rarity"] in ("Normal", "Magic", "Rare")}

    def planning(self):
        for key, possible in self.possible(self.current()).items():
            self.tools[key].setEnabled(possible)
        self.tools["plan"].setText("Planning..." if self.job and self.job.kind == "plan" else "Plan crafting" if self.current() else "Click an item first")
