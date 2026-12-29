"""What can be done with one item of the stash page: the menu of the right mouse button, and recording sales."""
import html

from PyQt6.QtWidgets import QMenu

from poe2.app import dialogs
from poe2.app.look import icon, menu_head, with_orbs
from poe2.items import stash_icons, stash_jobs, stash_tab
from poe2.items.stash_paint import COLOURS, MUTED, RARITY, TEXT
from poe2.items.stash_tab import SAYS, money, unsure

QUICK = (("craft", "Check whether crafting first pays", "While pricing, also looks for a cheap improvement that makes an item sell for more. Slower."),
         ("price_after_collecting", "Price right after collecting", "Starts pricing as soon as you press Done collecting."),
         ("reuse_history", "Use learned prices", "Items like ones searched or sold before take that price, so the trade site is asked less."))


class Menu:
    # -- sales
    def note(self, state, item=None, leaves=False):
        item = item or self.current()
        if not item:
            return
        if state not in ("listed", "sold"):
            return self.marked(item, state)
        suggested = (item.get("mark") or {}).get("asked") or item["worth"]
        self.dialog = dialogs.price_dialog(self.window(), "%s for" % state.title(), item["title"], suggested, self.rates,
                                           lambda price: self.marked(item, state, price) and leaves and self.gone(item, "sold"))

    def marked(self, item, state, price=None, rates=None):
        try:
            stash_jobs.mark(rates or self.rates, item, state, price)
        except ValueError as error:
            self.say(str(error))
            return False
        self.reread("%s: %s" % (item["title"], "mark removed" if state == "undo" else "marked " + state))
        return True

    def gone(self, item, how):
        if stash_tab.take_out(item["home"][1], item["cell"], how):
            self.pinned = self.over = None
            self.reread("%s: %s, off the tab" % (item["title"], how))

    def bring_back(self):
        if not self.left:
            return
        _, how, cell, path = self.left[-1]
        if not stash_tab.bring_back(path):
            return
        self.reread("brought back")
        item = next((i for i in self.items if tuple(i["cell"][:2]) == cell[:2] and i["home"][1] == path), None)
        if how == "sold" and item and item.get("mark"):  # it was not sold after all
            self.marked(item, "undo")

    def reread(self, message=""):
        self.read()
        self.stamp, self.message = self.saved(), message
        self.choose(self.group)
        self.changed()

    # -- the menu of the right mouse button
    def context(self, item, place):
        if item:
            self.checked = self.over = None
            self.keep(item, opened=False)  # the menu is beside it
        self.menu_for(item).popup(place)

    def menu_for(self, item):
        """Of an item: its price, what happened to it, where it goes. Of an empty place: the tab and the pricing options."""
        menu = self.menu = QMenu(self)
        menu.setToolTipsVisible(True)

        def add(into, text, glyph, help, command, possible=True):
            action = into.addAction(icon(glyph), text)
            action.triggered.connect(lambda _=False: command())
            action.setEnabled(bool(possible))
            action.setStatusTip(help)
            action.setToolTip(help)
            return action

        if self.hand:  # the list is being written
            menu_head(menu, "Press Done collecting first", "quiet")
            return menu
        if item:
            worth = with_orbs(money(item["worth"], self.rates) + ("?" if unsure(item) else ""), self.icon_folder, self.orbs()) if item["worth"] is not None else "no price"
            menu_head(menu, "<span style='color:%s; font-size:14px; font-weight:600'>%s</span><br>%s &nbsp; <span style='color:%s'>%s</span>" % (
                RARITY.get(item["rarity"], TEXT), html.escape(item["title"]), worth, COLOURS.get(item["verdict"], MUTED), SAYS[item["verdict"]].capitalize()), None)
            can = self.possible(item)
            menu.addSeparator()
            menu_head(menu, "PRICE")
            add(menu, "Search again", "again", "Asks the trade site for the price of this item again.", lambda: self.price_one(item), can["again"])
            add(menu, "Compare by modifiers...", "filter", "Choose which modifiers a similar item must have.", self.choose_mods, can["mods"])
            add(menu, "Open on trade site", "web", "Shows similar items in your browser.", self.open_page, can["page"])
            add(menu, "Copy price note", "copy", "To paste as the price of the item in the game.", self.copy_note, can["note"])
            add(menu, "Plan crafting", "craft", "Whether a cheap improvement pays before selling.", self.ask, can["plan"])
            menu.addSeparator()
            menu_head(menu, "SALE")
            add(menu, "Listed for...", "listed", "Records the price you listed it for.", lambda: self.note("listed", item))
            add(menu, "Sold for...", "sold", "Records the sale and takes the item off the tab.", lambda: self.note("sold", item, leaves=True))
            if item.get("mark"):
                add(menu, "Withdrawn", "withdrawn", "You took it off sale without selling it.", lambda: self.note("withdrawn", item))
                add(menu, "Undo what was recorded", "undo", "Forgets the sale or listing recorded for it.", lambda: self.note("undo", item))
            menu.addSeparator()
            menu_head(menu, "TAKE OFF THE TAB")
            for text, how, help in (("Salvaged", "salvaged", "You salvaged it."), ("Disenchanted", "disenchanted", "You disenchanted it."),
                                    ("Moved or used", "removed", "It is no longer in this tab.")):
                add(menu, text, "off", help + " It leaves the list and can be brought back.", lambda how=how: self.gone(item, how))
            if self.tab == stash_jobs.ALL:
                menu.addSeparator()
                add(menu, "Show it in its tab", "show", "Opens the tab it is in.", lambda: self.show_in_tab(item))
        else:
            free = not (self.job or self.outside)
            menu_head(menu, "THIS TAB")
            add(menu, "Price this tab", "price", "Looks up every item on the trade site.", self.price, free and self.items)
            if self.tab != stash_jobs.ALL:
                add(menu, "Collect it again", "collect", "PrintScreen, then Ctrl+C on each item in the game.", self.collect, free)
                add(menu, "Show the picture" if self.listing else "Show as list", "picture" if self.listing else "list", "Switches the view.", self.toggle_list)
            menu.addSeparator()
            menu_head(menu, "PRICING OPTIONS")
            chosen = stash_jobs.options()
            for key, text, help in QUICK:
                action = menu.addAction(text)
                action.setCheckable(True)
                action.setChecked(bool(chosen[key]))
                action.setStatusTip(help)
                action.setToolTip(help)
                action.toggled.connect(lambda on, key=key: stash_jobs.remember(**{key: on}))
        if self.left:
            menu.addSeparator()
            add(menu, "Bring back the last one taken off", "back", "Undoes the last item that left the tab.", self.bring_back)
        return menu

    # -- the icons of the orbs
    def orbs(self):
        """The pictures of the orbs, looked for again while some are missing."""
        if len(self.icons) < len(stash_icons.ORBS):
            self.icons = stash_icons.load(self.icon_folder)
        return self.icons
