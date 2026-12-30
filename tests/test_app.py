"""Offline tests of the app, with windows that are never on the screen; needs PyQt6, numpy, scipy and Pillow. Usage: python test_app.py"""
import json, os, re, subprocess, sys, tempfile, time, traceback, types
from unittest import mock

from PIL import Image

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from poe2.core import config, store
from poe2.items import expedition as e, expedition_counter, expedition_walls, public_tabs, stash_hand, stash_icons, stash_jobs as jobs, stash_paint, stash_tab
from poe2.items.expedition_marks import Marks
from poe2.items.items import read_items
from poe2.items import waystone as stash_waystone
from poe2.trade import sales

failures, problems = [], []


def check(label, condition):
    print(("PASS " if condition else "FAIL ") + label)
    if not condition:
        failures.append(label)


class Quiet:
    """The parts of the market that need no search."""
    league = "Test"

    def filters(self, item):
        return [("explicit.stat_life", 30.0) for mod in item["mods"] if "Life" in mod], []


RING = "Item Class: Rings\nRarity: Rare\nDire Loop\nRuby Ring\n--------\nItem Level: 80\n--------\n+30(20-40) to maximum Life"
BOW = "Item Class: Bows\nRarity: Magic\nLong Bow\n--------\nItem Level: 81\n--------\nUnidentified (Tier 3)"
RATES = {"divine": 300.0, "chaos": 15.0}
KNOWN = {"text": RING, "title": "Dire Loop, Ruby Ring", "class": "Rings", "rarity": "Rare", "ilvl": 80, "corrupted": False, "unidentified": False,
         "verdict": "CRAFT", "why": "~30 ex", "worth": 30.0, "price": {"low": 5.0, "typical": 30.0, "matches": 9, "how": "x"}, "listed": 90.0,
         "closest": [], "craft": {"says": "+20 ex for ~10 ex", "why": None, "net": 20.0, "cost": 10.0, "better": 0.4, "worse": 0.1, "hits": [],
                                  "steps": [{"name": "Exalted Orb", "cost": 1.0, "stop": None}]}}

from PyQt6.QtGui import QFont, QFontMetricsF
from PyQt6.QtCore import QEvent, QPoint, QRect, QPointF, Qt
from PyQt6.QtGui import QGuiApplication, QKeySequence, QMouseEvent
from PyQt6.QtWidgets import QTabBar, QPushButton

from poe2.app import card, overlay, pages, plate, price_panel, session, stash as page_module, stash_menu, stash_work, upkeep, waystones, window as w
from poe2.app.expedition import ExpeditionPage
from poe2.items.expedition_follow import Follow as map_marks_follow
from poe2.core import program

app = w.make_app()


def unseen(*error):
    """Kept for the last check, and printed at once: a mistake in this file ends it before that check."""
    problems.append("".join(traceback.format_exception(*error)))
    print("error in the app:", problems[-1], flush=True)


sys.excepthook = unseen


def until(condition, seconds=15):
    end = time.time() + seconds
    while time.time() < end and not condition():
        app.processEvents()
        time.sleep(0.005)
    return bool(condition())


def mouse(kind, view, x, y, button=Qt.MouseButton.LeftButton, held=Qt.KeyboardModifier.NoModifier):
    """An event at this place, counted in screen pixels."""
    ratio = view.devicePixelRatioF()
    spot = QPointF(x / ratio, y / ratio)
    return QMouseEvent(kind, spot, QPointF(view.mapToGlobal(spot.toPoint())), button, button, held)


with tempfile.TemporaryDirectory() as folder:
    # the real sales, settings, clipboard and report of the user are not touched
    sales.FILE, jobs.CONFIG, jobs.OPTIONS, jobs.BOARD = (os.path.join(folder, n) for n in ("sales.json", "config.json", "window.json", "board.json"))
    copied = []
    page_module.QGuiApplication = types.SimpleNamespace(clipboard=lambda: types.SimpleNamespace(setText=copied.append))
    config.write(jobs.CONFIG, {"league": "A", "character": "B", "build": "C", "skills": ["x"], "budgets": [20], "ehp_weight": 0.5, "kept": 1})
    scan, prices = os.path.join(folder, "open.txt"), os.path.join(folder, "prices.json")
    with open(scan, "w", encoding="utf-8") as f:
        f.write("===== tab 2,0 1x1 =====\n%s\n===== tab 2,1 1x1 =====\n%s\n===== tab 0,2 4x2 =====\n%s\n" % (RING, RING, BOW))
    store.save(prices, {"items": [KNOWN], "rates": RATES, "left": 3})
    os.utime(scan, (time.time() - 60,) * 2)
    os.makedirs(os.path.join(folder, "icons"))
    for word in stash_icons.ORBS:
        Image.new("RGBA", (32, 32), (0, 255, 255, 255)).save(os.path.join(folder, "icons", word + ".png"))

    session.STATE, session.FOLDER, session.LAST = (os.path.join(folder, n) for n in ("history_state.json", "session", "history_last.json"))
    planner = ExpeditionPage(folder, 3, None, reach=110, radius=38, values=e.parse_values(None), measured=True)
    window = w.Window(scan, None, prices, planner)
    window.setAttribute(Qt.WidgetAttribute.WA_DontShowOnScreen)
    window.resize(1300, 800)
    window.show()
    page = window.stash
    check("the window opens on the stash", until(lambda: page.canvas.scale) and window.page == "stash" and len(page.items) == 3 and not problems)
    unexplained = [b.text() for b in window.findChildren(QPushButton) if not (b.toolTip() and b.statusTip())]
    check("every button says what it does", not unexplained)
    from PyQt6.QtGui import QPixmap
    drawn, shown = plate.Plate(), {"title": "Woe Mitts, Runeforged Bracers", "rarity": "Rare", "class": "Gloves", "ilvl": 60}
    asked = []

    def found(name):
        asked.append(name)
        return None if name == "runicitemsheaderrareleft" else QPixmap(8, 8)
    with mock.patch.object(plate, "picture", found):
        check("without a runic frame the one of the rarity is used", len(plate.header("Rare", True)) == 3 and asked[-1] == "itemsheaderrareright")
    for n, pictures in enumerate((lambda name: None, lambda name: QPixmap(8, 8))):
        with mock.patch.object(plate, "picture", pictures):
            drawn.show_item(shown, [("mod", "+5 to Life"), ("desecrated", "+9 to Strength"), ("flavour", "Words")], ("Rare", True, "desecrated"), 1.0, 400)
            check("the card is drawn %s the pictures of Path of Building" % ("with" if n else "without"), not drawn.grab().isNull() and "Words" in drawn.text())
    check("no letters are joined that the font of the game has no sign for", plate.whole("Suffix of Life") == "Suf\u200cf\u200cix of Life")
    metrics = QFontMetricsF(QFont("Segoe UI"))
    line = plate.spans("Adds 5(4-6) to 9(8-11) \ue000Critical Hit\ue001 Damage", plate.BLUE)
    broken = plate.wrap(line, metrics, metrics.horizontalAdvance("Adds 5(4-6) to 9(8-11) Crit"))
    check("a long line is broken between words, with its colours and links", len(broken) == 2 and [t for t, _, linked in broken[1] if linked] == ["Critical", " ", "Hit"]
          and "".join(plate.plain(part) for part in broken) == "Adds 5(4-6) to 9(8-11)Critical Hit Damage" and ("(4-6)", plate.RANGE, False) in broken[0])
    room = QRect(0, 50, 1000, 700)
    for name, anchor, high, wanted in (("above", QRect(500, 600, 50, 50), 300, (304, 294)), ("below", QRect(500, 100, 50, 50), 300, (304, 155)),
                                       ("at the right", QRect(100, 300, 50, 200), 600, (155, 99)), ("inside the page", QRect(0, 700, 50, 50), 300, (0, 394))):
        put = card.spot(anchor, 440, high, room)
        check("the card goes " + name, (put.x(), put.y()) == wanted and put.height() == high and room.contains(put) and not put.intersects(anchor))
    tight = card.spot(QRect(330, 300, 50, 50), 440, 650, QRect(0, 50, 700, 700))
    check("a card too tall for any side leaves the item free", not tight.intersects(QRect(330, 300, 50, 50)) and tight.height() < 650)
    check("the app draws the icons itself", (0, 255, 255) in {c[:3] for _, c in stash_paint.paint(
        page.picture, page.grid, page.items, page.rates, (900, 900), icons=page.orbs())[0].getcolors(10 ** 6)})

    box = stash_paint.box_of(page.items[0], page.grid, page.canvas.scale, page.canvas.at)
    spot = box[0] + 5, box[1] + 5
    page.canvas.mouseMoveEvent(mouse(QEvent.Type.MouseMove, page.canvas, *spot))
    said = lambda: page.card.text()
    check("hovering shows the item", "Dire Loop" in said() and not page.tools["plan"].isEnabled())
    check("beside the item, and the mouse goes through it", page.card.isVisibleTo(page) and not page.card.kept
          and not page.card.geometry().intersects(page.where(page.over)))
    page.look(None)
    check("it goes with the mouse", not page.card.isVisibleTo(page))
    page.context(page.items[0], page.mapToGlobal(page.rect().center()))
    page.menu.close()
    check("a right click opens the menu without the card", page.pinned is page.items[0] and not page.card.isVisibleTo(page))
    page.canvas.mousePressEvent(mouse(QEvent.Type.MouseButtonPress, page.canvas, *spot))
    page.look(None)
    check("a click keeps it and offers a plan", "Dire Loop" in said() and page.tools["plan"].isEnabled())
    check("prices in the panel have the icon, not the name", "orb" not in said() and "img" in page.words.toHtml() and not stash_paint.PRICE.search(said()))
    page.choose("Sell")
    page.pinned = None
    page.canvas.mouseMoveEvent(mouse(QEvent.Type.MouseMove, page.canvas, *spot))
    check("items of another group are not pointed at", page.over is None and not problems)
    page.choose("All")

    # the right click menu
    words = lambda menu: [a.text() for a in menu.actions() if a.text()]
    press = lambda menu, text: next(a for a in menu.actions() if a.text().startswith(text)).trigger()
    page.keep(page.items[0])
    menu = stash_menu.menu_for(page, page.items[0])
    heads = [a.defaultWidget().text() for a in menu.actions() if hasattr(a, "defaultWidget")][1:]
    check("the menu of an item is in groups, each line explained", heads == ["PRICE", "SALE", "TAKE OFF THE TAB"]
          and all(a.statusTip() for a in menu.actions() if a.text()) and "Salvaged" in words(menu) and "Undo what was recorded" not in words(menu))
    before = [i["title"] for i in page.items]
    press(menu, "Salvaged")
    check("a salvaged item leaves the tab, also for pricing", len(page.items) == 2 and len(read_items(scan)) == 2 and [how for _, how, _ in stash_tab.gone(scan)] == ["salvaged"])
    press(stash_menu.menu_for(page, page.items[0]), "Sold for")
    page.dialog.done_()
    check("an item sold from the menu leaves it too", len(page.items) == 1 and not problems)
    press(stash_menu.menu_for(page, None), "Bring back")
    press(stash_menu.menu_for(page, None), "Bring back")
    check("both can be brought back, a sale with its mark", [i["title"] for i in page.items] == before and not stash_tab.gone(scan)
          and not sales.Ledger(jobs.LocalMarket(page.rates)).rows and not problems)
    press(stash_menu.menu_for(page, None), "Use learned prices")
    check("a pricing option is switched in the menu of an empty place", jobs.options()["reuse_history"] is False)

    # recording, notes, the list
    page.keep(page.items[0])
    page.tools["sold"].click()
    check("the price is suggested as a number and an orb", (page.dialog.amount.text(), page.dialog.orbs.currentText()) == ("2", "chaos"))
    page.dialog.done_()
    check("an item can be marked as sold", page.pinned["mark"]["got"] == 30 and "Marked sold for 2" in said())
    page.tools["undo"].click()
    check("and the mark can be taken back", page.pinned["mark"] is None and not page.tools["undo"].isEnabled())
    page.tools["note"].click()
    check("the note is copied for the game", copied[-1:] == ["~price 2 chaos"])
    page.find.setText("ruby ring")
    shown = sum(map(page.shown, page.items))
    page.find.setText("copied nothing")
    check("the search keeps what has the words", shown == 2 and not any(map(page.shown, page.items)))
    page.let_go()
    check("Escape empties the search first, then lets go of the item", page.find.text() == "" and page.pinned and (page.let_go() or page.pinned is None))
    page.toggle_list()
    first = page.rows.topLevelItem(0)
    check("the list has every item, the dearest first, with the icon of the orb", page.rows.topLevelItemCount() == 3 and first.text(0) == "2?"
          and not first.icon(0).isNull() and first.text(2) == "Dire Loop, Ruby Ring" and page.views.currentWidget() is page.rows)
    page.rows.setCurrentItem(first)
    check("a line that is chosen is shown in the panel", page.pinned and "Dire Loop" in said())
    page.toggle_list()
    page.keep(page.items[0])  # at 2,0; the others are at 2,1 and 0,2
    page.step((0, 1))
    right = page.pinned["cell"][:2]
    page.step((0, -1))
    check("the arrows go to the next item", tuple(right) == (2, 1) and tuple(page.pinned["cell"][:2]) == (2, 0))

    opened = []
    kept_market, kept_open = stash_work.Market, stash_work.webbrowser.open
    stash_work.Market, stash_work.webbrowser.open = Quiet, opened.append
    page.tools["page"].click()
    page.tools["mods"].click()
    picked = page.dialog.chosen()
    page.dialog.close()
    stash_work.Market, stash_work.webbrowser.open = kept_market, kept_open
    check("the trade page and the modifiers to choose need no search", opened and "trade2/search/poe2/" in opened[0] and picked == [("+30 to maximum Life", 24)] and not problems)

    # tabs
    page.open_tab(jobs.new_tab(page.base, "Rings"))
    check("a new tab starts empty, the tabs are side by side", page.tab == "Rings" and page.items == [] and page.names() == [jobs.ALL, "Tab 1", "Rings"]
          and page.strip.tabData(page.strip.currentIndex()) == "Rings")
    page.strip.setCurrentIndex(1)
    check("a click on a tab opens it", page.tab == "Tab 1" and len(page.items) == 3)
    shop = stash_work.Market("Test")
    shop.divine, shop.rate = lambda: 300.0, lambda currency: {"chaos": 15.0, "exalted": 1.0}.get(currency)
    art = os.path.join(folder, "art.png")
    Image.new("RGBA", (64, 64), (255, 0, 255, 255)).save(art)
    entry = {"listing": {"price": {"type": "~b/o", "amount": 2, "currency": "chaos"}, "stash": {"name": "19", "x": 10, "y": 0}},
             "item": {"name": "Phoenix Fingers", "typeLine": "Grim Gloves", "baseType": "Grim Gloves", "rarity": "Rare", "ilvl": 66, "w": 2, "h": 2,
                      "frameType": 2, "properties": [], "explicitMods": [{"description": "+66 to maximum Life", "mods": [
                          {"name": "Robust", "tier": "P5", "level": 24, "magnitudes": [{"min": "60", "max": "69"}]}]}], "icon": "https://web.poecdn.com/x.png"}}
    asked = []
    for _ in range(2):
        public_tabs.save(shop, page.base, [entry], {"Grim Gloves": "Gloves"}, get=lambda address: asked.append(address) or open(art, "rb").read())
    page.fill_tabs()
    page.open_tab("public 19")
    check("a public tab opens with places, listed prices and pictures fetched once", len(asked) == 1 and tuple(page.items[0]["cell"]) == (0, 10, 2, 2)
          and stash_tab.listed_price(page.items[0]) == 30 and (255, 0, 255) in {c for _, c in page.picture.getcolors(10 ** 6)})
    page.keep(page.items[0])
    seen = page.card.text()
    check("the panel shows the item with tier and range", "Prefix" in seen and "T5" in seen and "+66(60-69) to maximum Life" in seen)
    page.let_go()
    page.open_tab(jobs.ALL)
    there = next(i for i in page.items if i["home"][0] == "public 19")
    check("all tabs are one list, each item with its tab", page.rows.topLevelItemCount() == 4 and not page.shape.isEnabled() and not page.rows.isColumnHidden(3))
    page.gone(there, "removed")
    check("an item taken off in the list leaves its own tab", len(page.items) == 3 and stash_tab.gone(there["home"][1]))
    page.bring_back()
    page.show_in_tab(next(i for i in page.items if i["home"][0] == "public 19"))
    check("and is shown in its tab", page.tab == "public 19" and page.pinned["title"] == there["title"] and page.views.currentWidget() is page.canvas)
    page.open_tab("Tab 1")
    page.next_tab(1)
    after = page.tab
    page.next_tab(-1)
    check("Ctrl+Tab goes through the tabs", after == page.names()[2] and page.tab == "Tab 1" and not problems)

    # collecting and pricing what is copied
    overlay.game, overlay.picture, overlay.copy = lambda: None, lambda box: Image.new("RGB", box[2:]), lambda: False  # never the real keys
    overlay.key_pressed = overlay.key_held = lambda: False

    def pressed_in_game():
        """Alt+E over an item, which the game copies."""
        page.work.sight = time.time(), Image.new("RGB", (495, 900))
        copies[0] += 1
    kept, copies = (stash_hand.clipboard, stash_hand.clipboard_change, stash_hand.cursor), [0]
    stash_hand.clipboard_change, stash_hand.cursor = lambda: copies[0], lambda: (0, 0)
    stash_hand.clipboard = lambda: RING.replace("Dire", "Copied")
    jobs.remember(price_after_collecting=False)
    page.open_tab("Rings")
    page.work.collect()
    copies[0] = 1
    check("the window collects what is copied", until(lambda: page.work.hand.items) and page.actions["collect"].text() == "Done collecting")
    page.work.collect()
    check("and shows it", until(lambda: [i["title"] for i in page.items] == ["Copied Loop, Ruby Ring"]))
    page.open_tab("Tab 1")
    offer = {"amount": 45, "currency": "exalted", "ilvl": 80, "seller": "Some<b>one#1", "listed": "2026-12-01T10:00:00Z"}
    result = dict(KNOWN, text=RING.replace("Dire", "Lone"), title="Lone Loop, Ruby Ring", worth=45.0, price={"typical": 45.0, "at": time.time() - 7200, "offers": [offer]}, state="done")
    real, commands = jobs.subprocess.Popen, []

    def acting(script):
        """Jobs that run this script instead."""
        jobs.subprocess.Popen = lambda command, **more: commands.append(command) or real([sys.executable, "-u", "-c", script], **more)

    answers = 'import json; print("PROGRESS " + json.dumps({"phase": "result", "item": json.loads(%r)}), flush=True)' % json.dumps(result)
    acting(answers)
    stash_hand.clipboard = lambda: result["text"]
    page.work.panel.setAttribute(Qt.WidgetAttribute.WA_DontShowOnScreen)
    page.work.glance = lambda text: (None, False)
    page.work.choices_of = lambda text: [("+30 to maximum Life", 24.0, True)]
    overlay.front, overlay.pressed = lambda: (7, False), lambda: False  # the game is in front
    page.work.price_check()
    copies[0] += 1
    page.work.listen()
    check("what the user copies is left alone", not commands and page.work.copied == copies[0] and not page.work.single)
    pressed_in_game()
    panel, was = page.work.panel, (page.current(), page.opened)
    check("an item copied in the game is priced over the game only, the page stays as it was", until(lambda: result["text"] in page.work.answers and not page.work.single)
          and (page.current(), page.opened) == was and "--details" not in commands[0])
    page.work.price_one({"text": RING}, fresh=False, over=True)
    check("also when it is in the open tab", until(lambda: not page.work.single) and (page.current(), page.opened) == was)
    check("its price is also shown over the game", panel.isVisible() and "Lone Loop" in panel.text() and "font-size:22px" in panel.value.text() and "maximum Life" in panel.text())
    check("with the listings, the seller's name as plain words", "45" in panel.listings.text() and "Some&lt;b&gt;one#1" in panel.listings.text())
    before = len(problems)
    check("the panel can be drawn with a price in it", not panel.grab().isNull() and len(problems) == before)
    several = [{"amount": a, "currency": c, "ilvl": i, "seller": s, "listed": "2026-12-%02dT10:00:00Z" % day} for a, c, i, s, day in
               ((1, "divine", 70, "Bea", 3), (40, "exalted", 82, "adam", 9), (3, "chaos", 75, "Cid", 1))]
    panel.offers, panel.rates = several, {"divine": 300.0, "chaos": 15.0}
    sellers = lambda: re.findall("Bea|adam|Cid", panel.listings.text())
    seen = []
    for column in ("price", "price", "ilvl", "ilvl", "listed", "seller"):
        panel.listings.linkActivated.emit(column)
        seen.append("".join(s[0] for s in sellers()))
    check("a click on a heading sorts the listings, a second one turns them round", seen == ["BCa", "aCB", "aCB", "BCa", "aBC", "aBC"])
    check("the order is kept for the next start", jobs.options()["offers_by"] == ["seller", False] and price_panel.PricePanel(None, None).by == "seller")
    panel.sort_by("price")
    line = panel.rows[0][1]
    panel.toggle(line)
    unticked = panel.chosen()
    panel.toggle(line)
    check("a click on a modifier ticks and unticks it", unticked == [] and panel.chosen() == [("+30 to maximum Life", 24.0)])
    check("and it says what to ask, in whole orbs", "List it for 3 chaos" in panel.value.toolTip() and "Copy 3" in panel.copy.words and panel.note == "~price 3 chaos")
    page.work.show_over(dict(result, rates={"divine": 45.0}))
    check("a price is said in orbs at the rates of its search, not those of the tab", ">1.0" in panel.value.text() and "div" in panel.value.text().split(">1.0")[1][:200] and panel.note == "~price 1 divine")
    page.work.show_over(result)
    before = len(commands)
    pressed_in_game()
    page.work.listen()
    check("the same item again shows the answer without a search", len(commands) == before and not page.work.single and "font-size:22px" in panel.value.text() and "--kept" in commands[-1])
    searched = []
    page.work.price_one = lambda item, chosen=None, over=False: searched.append(chosen)
    panel.lower(1.0)
    panel.run(panel.search)
    del page.work.price_one
    check("the ticked modifiers and lowest rolls are searched again", searched == [[("+30 to maximum Life", 30.0)]])
    check("the range is said in one orb", price_panel.between(12.0, 120.0, 45.0, {"chaos": 15.0}) == "0.8 to 8 chaos" and price_panel.between(3.0, None, 3.0, {}) == "3 ex")
    beside, inside = panel.frameGeometry().bottomRight() + QPoint(40, 40), panel.frameGeometry().center()
    with mock.patch.object(price_panel, "QCursor") as pointer:
        def look(place, down, window=7, ours=False):
            """Opens the panel over the game, looks around once, and says whether it is still there."""
            overlay.front, overlay.pressed = lambda: (7, False), lambda: False
            panel.open()
            pointer.pos.return_value = place
            overlay.front, overlay.pressed = lambda: (window, ours), lambda: down
            panel.look_around()
            return panel.isVisible()
        check("a click in the panel keeps it, one beside it closes it", look(inside, True) and look(beside, False) and not look(beside, True))
        check("so does another window in front, the app too, but not the panel itself", not look(inside, False, 8) and not look(inside, False, 9, True) and look(inside, False, int(panel.winId())))
        panel.open()
        panel.down = True
        pointer.pos.return_value, overlay.pressed, overlay.front = beside, lambda: True, lambda: (7, False)
        panel.look_around()
        check("a button that is still held from inside, as when dragging, does not close it", panel.isVisible())
        panel.hide()
        check("a closed panel does not look at the mouse", not panel.eyes.isActive())
    # what is known at once, before a search and instead of one
    count, asked = len(commands), []
    page.work.price_one = lambda item, chosen=None, fresh=True, over=False: asked.append(item["text"])
    page.work.glance = lambda text: (dict(result, text=text), False)
    page.work.price_copied(RING.replace("Dire", "Early"))
    check("an old price is shown while the search goes on", "\u2248 " in panel.value.text() and "Searching" in panel.value.text() and panel.go.clock.isActive() and len(asked) == 1)
    page.work.watched = None
    page.work.glance = lambda text: (dict(result, text=text), True)
    page.work.price_copied(RING.replace("Dire", "Known"))
    check("one that is good enough needs none", "\u2248 " not in panel.value.text() and "font-size:22px" in panel.value.text() and len(asked) == 1 and not panel.go.clock.isActive())
    page.work.glance = lambda text: (None, False)
    del page.work.price_one
    # the choices of a remnant
    row = lambda name, count, low, high, top=200: {"name": name, "count": count, "low": low, "high": high, "top": top, "edge": 400}
    event = {"phase": "choices", "rows": [row("Orb of <b>", 2, 0.6, 0.6), row("Uncut Spirit Gem (Level 17-19)", 1, 11.0, 70.0, 260), row("Bauble", None, 0.046, 0.046, 320), row("New", 1, None, None, 380)],
             "rates": {"divine": 300.0, "chaos": 15.0}}
    acting('''import json, sys
for line in sys.stdin:
    if line.strip():
        print("PROGRESS " + json.dumps(dict(json.loads(%r), picture=line.strip())), flush=True)
''' % json.dumps(event))
    work, list_panel = page.work, page.work.choices
    list_panel.setAttribute(Qt.WidgetAttribute.WA_DontShowOnScreen)
    overlay.front, overlay.pressed, looks = lambda: (7, False), lambda: False, []
    overlay.picture = lambda box: looks.append(box) or Image.new("RGB", box[2:])
    overlay.game, overlay.key_pressed = lambda: None, lambda: True
    sends = []
    overlay.copy = lambda: sends.append(1) or True
    panel.hide()
    work.ears.stop()
    work.look()
    work.look()
    check("Alt+E in another program does nothing", not looks and not sends and not work.wanted)
    overlay.game, overlay.key_pressed = lambda: (0, 0, 1600, 900), lambda: False
    work.look()
    check("nor does the game without Alt+E", not looks and not sends)
    work.price_copied(result["text"])
    overlay.key_pressed = overlay.key_held = lambda: True
    work.listen()
    work.listen()
    check("a panel in the way is closed, and the keys have to be let go", not panel.isVisible() and not looks and not sends)
    overlay.key_pressed = overlay.key_held = lambda: False
    for _ in range(3):
        work.listen()
    check("one press is one picture of the side with the list, and one Ctrl+C", looks == [(0, 0, 495, 900)] and len(sends) == 1)
    copies[0] += 1
    stash_hand.clipboard = lambda: result["text"]
    work.listen()
    check("a ring is priced and the picture forgotten", panel.isVisible() and work.sight is None and work.reading is None)
    overlay.key_pressed = lambda: True
    work.look()
    overlay.key_pressed, work.wanted = lambda: False, work.wanted - 60
    work.look()
    check("keys held for long were meant for something else", len(sends) == 1 and not work.wanted)
    overlay.key_pressed = lambda: True
    work.look()
    overlay.key_pressed = lambda: False
    work.listen()
    picture = work.reading
    with Image.open(picture) as part:
        check("the list is looked for at once, not only after the game had time to answer", len(sends) == 2 and part.size == (495, 900)
              and work.sight is not None and "--serve" in commands[-1])
    started = len(commands)
    work.sight -= 1
    work.listen()
    work.ears.start(100)
    check("the reading ends", until(lambda: not work.reading))
    check("and the prices are shown beside the rows of the list, instead of a panel", list_panel.isVisible() and not panel.isVisible())
    until(lambda: work.follow_look_up() or not work.looking)
    started = len(commands)
    work.read_choices(Image.new("RGB", (495, 900)))
    check("the next list is read by the same program", until(lambda: not work.reading) and len(commands) == started and not work.pictures)
    shown = list_panel.text()
    check("with their prices", "11 to 70" in shown and "0.05" in shown and "each" in shown and "no price" in shown)
    check("the picture is not kept", not os.path.exists(picture))
    tags = list_panel.tags()
    check("each beside its row, right of the list", [y for _, y, _, _ in tags] == [208, 268, 328, 388] and all(x == 443 for x, _, _, _ in tags))
    check("the best one lit, and it can be drawn", [best for *_, best in tags] == [False, True, False, False] and not list_panel.grab().isNull() and not problems)
    list_panel.move_to(-150)
    check("they move with the list, and what left it is not shown", [y for _, y, _, _ in list_panel.tags()] == [178, 238])
    list_panel.move_to(0, True)
    check("nothing is shown while it cannot be told where the rows are", list_panel.tags() == [])
    list_panel.show_reading()
    check("a spinner before anything is read", "<img" in list_panel.text() and list_panel.turn.isActive())
    list_panel.show_choices([row("New", 1, None, None), row("Bauble", 1, 2.0, 2.0, 260)], {}, loading=True)
    check("a row whose price is still read has a spinner", list_panel.text().count("<img") >= 2 and "no price" not in list_panel.text())
    list_panel.show_nothing("no list")
    check("without a list it says so for a moment", list_panel.isVisible() and "no list" in list_panel.text() and list_panel.going.isActive() and not list_panel.turn.isActive())
    import numpy
    from poe2.app import price_tags
    lines = numpy.random.RandomState(1).rand(712, 126).astype("float32") * 255
    check("how far a list was scrolled is read from two pictures of it",
          [price_tags.moved(lines[100:600], lines[100 - by:600 - by], 1440)[0] for by in (0, 1, 63, -40)] == [0, 1, 63, -40]
          and price_tags.moved(lines[:500], lines[:500][::-1], 1440)[1] > 14)
    acting('import json; print("PROGRESS " + json.dumps({"phase": "found", "name": "Skill: Repulsion", "value": 7.0, "icon": None}), flush=True)')
    work.found, work.looking = {}, None
    work.show_list([row("Skill: Repulsion", 1, None, None)], {}, False)
    check("a gem has a spinner while its price is asked for", work.looking and "image/png" in list_panel.text() and "--look-up" in commands[-1])

    def gathered():
        work.follow_look_up()
        return not work.looking
    check("and then its price", until(gathered) and list_panel.rows[0]["low"] == 7.0 and "no price" not in list_panel.text() and not list_panel.turn.isActive())
    acting("pass")
    asked = len(commands)
    work.show_list([row("Skill: Silent", 1, None, None)], {}, False)
    check("what gets no answer is not asked again and again", until(gathered) and len(commands) == asked + 1 and "no price" in list_panel.text())
    game, shot = overlay.game, overlay.picture
    rng = numpy.random.RandomState(2)
    words = Image.fromarray(rng.randint(0, 255, (800, 320), "uint8")).convert("RGB")
    scrolled = [0]
    overlay.game = lambda: (0, 0, 1600, 900)
    overlay.picture = lambda box: words.crop((0, 100 + scrolled[0], box[2], 100 + scrolled[0] + box[3]))
    list_panel.show_choices([row("Bauble", 1, 2.0, 2.0, 300)], {})
    work.follows, work.seen, work.looked, work.reading, work.drift, work.since, work.stale = True, None, 0, "held", 0, 0, False
    work.follow_list()
    scrolled[0], work.looked = 30, 0
    work.follow_list()
    check("the prices follow the list at once, before it is read again", list_panel.shift == -30 and work.stale)
    work.reading, work.looked = None, 0
    work.follow_list()
    check("then it is read again", work.reading and work.follows)
    check("and the rows are those of the new picture", until(lambda: not work.reading) and list_panel.rows[0]["name"] == "Orb of <b>" and list_panel.shift == 0)
    overlay.game = lambda: None
    work.looked = 0
    work.follow_list()
    check("with another window in front they go away", not list_panel.isVisible() and not work.follows)
    overlay.game, overlay.picture = game, shot
    list_panel.hide()
    acting(answers)
    panel.show_item("Item Class: Stackable Currency\nRarity: Currency\nRegal Orb\n--------\nStack Size: 11/20\n--------\nUpgrades a Magic item to a Rare item", [])
    panel.show_price({"worth": 11.0, "price": None}, {})
    check("an orb has only its price: no choices, and the item over the whole width", panel.choice.isHidden() and panel.go.isHidden() and panel.plate.width() == panel.width() - 24
          and "11 \u00d7 " in panel.value.text())
    page.work.price_one({"text": result["text"]}, fresh=False)
    check("a price asked in the app is shown there", until(lambda: page.checked and not page.work.single) and page.current()["title"] == "Lone Loop, Ruby Ring"
          and "Searched 2 hours ago" in said())
    page.work.show_over(result)
    panel.hide()
    page.work.hand = types.SimpleNamespace(finish=lambda: False, items=[])
    page.work.checking, page.work.again = False, True
    page.work.collected()
    check("price checking goes on after collecting", page.work.checking and page.work.ears.isActive())
    page.work.price_check()
    check("the button switches price checking off", not page.work.checking and not panel.isVisible())
    stash_hand.clipboard, stash_hand.clipboard_change, stash_hand.cursor = kept
    page.checked = None

    # a job reports progress and the window follows it
    acting('import json, time; print("PROGRESS " + json.dumps({"phase": "pricing", "done": 1, "total": 3, "searches": 2, "item": "x"}), flush=True); time.sleep(30)')
    page.work.price()
    jobs.subprocess.Popen = real
    check("progress and the time left are shown, on every page", until(lambda: "1 of 3 done" in page.bar.words) and "about 2:00 left" in page.bar.words
          and page.bar.share == window.working.share > 0.3 and not page.actions["price"].isEnabled() and page.actions["stop"].isEnabled())
    page.work.stop()
    check("pricing can be stopped, and others see it", page.work.job is None and page.actions["price"].isEnabled() and "stopped in the window" in jobs.last_board()["says"])
    order = page.names()
    page.strip.moveTab(1, 2)
    check("a dragged tab stays where it was put", page.names() == [jobs.ALL, order[2], order[1]] + order[3:] == [jobs.ALL] + list(jobs.tabs(page.base)))
    page.strip.moveTab(0, 2)
    check("the list of all tabs stays the first", page.names()[0] == jobs.ALL and page.names()[1:] == list(jobs.tabs(page.base)))
    page.open_tab("Tab 1")
    had, others = [i["title"] for i in page.items], [n for n in page.names() if n not in (jobs.ALL, "Tab 1")]
    working = jobs.Board("a test", "price", ["Tab 1"])
    page.work.outside = jobs.running()
    page.remove_tab("Tab 1")
    working.end(False, "ended")
    page.work.outside = None
    check("a tab that is being priced is not taken away", "Tab 1" in page.names())
    next(page.strip.tabButton(n, QTabBar.ButtonPosition.RightSide) for n in range(page.strip.count()) if page.strip.tabData(n) == "Tab 1").click()
    check("the x takes a tab away, the first one too", page.names() == [jobs.ALL] + others and page.tab == others[0] and not os.path.exists(page.base))
    again = page_module.StashPage(page.base, None, page.files[1])
    check("it stays away when the app starts again", again.names() == [jobs.ALL] + others and again.tab == others[0])
    again.close_jobs()
    page.tab_menu(None).actions()[1].trigger()
    check("and comes back with its items", page.tab == "Tab 1" and [i["title"] for i in page.items] == had and jobs.removed_tab(page.base) is None and not problems)
    jobs.arrange(page.base, order)
    page.fill_tabs()

    beside = jobs.Board("an agent", "price", ["Tab 1", "Rings"])
    beside.post(done=1, total=4, words="1 of 4 done")
    page.work.follow()
    check("a job of an agent is shown, and no second one starts", "an agent: pricing 2 tabs together" in page.bar.words and page.work.start("price", ["x"]) is False
          and not any(page.actions[n].isEnabled() for n in ("price", "all", "collect")))
    page.open_tab("Rings")
    page.open_tab("Tab 1")
    page.work.stop()
    check("the tabs can be looked at meanwhile, and Stop asks it to end", page.tab == "Tab 1" and beside.asked_to_stop())
    beside.end(True, "stopped at Tab 1")
    page.work.follow()
    # the public tabs are kept up to date by the app
    care, hour, started = page.work.upkeep, 3600, []
    clock = {"now": 100 * hour, "imported": 97 * hour, "searched": 99 * hour, "account": "Me#1", "new": {"public 1": 2}}

    def begin(kind, names=(), by="", base="", auto=False):
        started.append((kind, list(names), auto))
        jobs.Board(by, kind, names or ["public tabs"])

    def over(failed=False):
        jobs.store.save(jobs.BOARD, dict(jobs.last_board(), running=False, failed=failed))
        page.work.follow()

    care.warm = lambda: None
    care.now, care.later = lambda: clock["now"], 0  # a Stop above made it wait
    with mock.patch.multiple(jobs, last_import=lambda path: clock["imported"], last_search=lambda: clock["searched"], settings=lambda: {"account": clock["account"]}), \
            mock.patch.multiple(upkeep.stash_run, start=begin, new_items=lambda path: clock["new"]):
        clock["searched"] = clock["now"] - 60
        care.due()
        clock.update(searched=99 * hour, account="")
        care.due()
        clock["account"] = "Me#1"
        jobs.remember(auto_import=False)
        care.due()
        check("no import on its own right after a search, without an account or when switched off", started == [])
        jobs.remember(auto_import=True)
        care.due()
        check("after two hours the public tabs are imported", started == [("import", [], True)] and care.runs() and "Automatic update" in page.bar.words)
        care.due()
        check("only once at a time", len(started) == 1)
        clock["imported"] = clock["now"]
        over()
        check("then the new items are priced", started[1:] == [("price", ["public 1"], True)])
        with mock.patch.object(stash_work.stash_jobs, "Job", lambda kind, command: types.SimpleNamespace(events=lambda: [], over=False, stop=lambda: None)):
            page.work.price_one({"text": RING})
        check("a price check of the user makes it stop", store.load(jobs.BOARD + ".stop").get("id") == jobs.last_board()["id"])
        page.work.single = None
        over(failed=True)
        clock["now"] += 300
        care.due()
        check("and wait until it is quiet", len(started) == 2)
        clock["now"] += 301
        care.due()
        check("then it goes on", started[2:] == [("price", ["public 1"], True)])
        page.work.stop()
        over(failed=True)
        clock["now"] += hour
        care.due()
        check("after Stop it leaves the site alone for two hours", len(started) == 3)
        clock.update(now=clock["now"] + 4 * hour, new={"public 1": 270})
        care.due()
        over()
        check("a stash that was never priced is left to the user", started[3:] == [("import", [], True)])
        clock["imported"] = clock["now"] - 3 * hour
        care.due()
        over(failed=True)
        care.due()
        check("a failed import is not tried again at once", len(started) == 5)
        # closed in the middle, and opened again
        def cut_off(**state):
            del started[:]
            care.taken_up, care.later = False, 0
            jobs.store.save(jobs.BOARD, dict(jobs.last_board(), **dict(dict(running=False, beat=0), **state)))
            page.work.outside = None
            care.begin()
            begun = list(started)
            over()
            return begun
        with mock.patch.object(upkeep.stash_run, "new_items", lambda path, public=True: {"public 1": 2, "Rings": 1}):
            check("without a job that was cut off nothing starts", cut_off() == [])
            jobs.Board(upkeep.BY, "price", ["public 1", "gone"])
            page.work.follow()
            care.leave()
            check("pricing goes on where the app was closed, only what has no price yet", cut_off() == [("price", ["public 1"], True)])
            check("only once", cut_off() == [])
            page.work.job, page.work.board = types.SimpleNamespace(kind="price"), jobs.Board("the stash window", "price", ["Rings"])
            care.leave()
            page.work.job = None
            check("also what the user had started", cut_off() == [("price", ["Rings"], True)])
            check("and what a crash cut off", cut_off(running=True, beat=clock["now"] - hour, by="Price all tabs", kind="price", steps=["Rings"]) == [("price", ["Rings"], True)])
            check("but not after days", cut_off(running=True, beat=clock["now"] - 48 * hour, kind="price", steps=["Rings"]) == [])
        care.clock.stop()
    beside.end(True, "stopped at Tab 1")
    page.work.outside = dict(beside.state)
    page.work.follow()
    check("its end is told", "stopped at Tab 1" in page.bar.words and page.actions["price"].isEnabled() and not problems)
    check("the command for Claude Code names the server", pages.assistant().startswith("claude mcp add --scope user pob --env PYTHONPATH=")
          and pages.assistant().endswith("-m poe2.server.pob_mcp"))
    with mock.patch.object(w.pob_engine, "installed", lambda: False):
        window.go("sales")
        check("without Path of Building every page says so", not window.without.isHidden())
    with mock.patch.object(w.pob_engine, "installed", lambda: True):
        window.go("stash")
        check("and no more once it is there", window.without.isHidden())
    window.look_for_version(lambda: {"version": "9.0.0", "page": "https://github.com/x"})
    check("a new version is said, and the line can be put away", until(lambda: window.news.count() == 1 and window.news.itemAt(0).widget().isVisibleTo(window))
          and not (window.news.itemAt(0).widget().findChildren(QPushButton)[1].click() or window.news.itemAt(0).widget().isVisibleTo(window)))
    jobs.remember(check_version=False)
    window.look_for_version(lambda: problems.append("asked"))
    time.sleep(0.1)
    check("nothing is asked when the settings say so", not problems)
    jobs.remember(check_version=True)
    check("programs get a Python with a console, the window one without", os.path.basename(program.python()).lower() != "pythonw.exe"
          and (os.name != "nt" or os.path.basename(program.python(window=True)).lower() == "pythonw.exe"))

    # the other pages
    store.save(stash_tab.left_file(page.base), {"items": [{"title": "Sold Loop, Ruby Ring", "text": RING.replace("Dire", "Sold"), "tab": "public 19", "asked": 30.0, "time": 0}]})
    window.menu["todo"].click()
    todo = window.pages["todo"]
    lines = len(todo.lines)
    todo.lines[0].buttons["sold"].click()
    todo.dialog.done_()
    row = sales.Ledger(jobs.LocalMarket(page.rates)).find(RING.replace("Dire", "Sold"))
    check("what is gone is confirmed as sold on the to do page", window.page == "todo" and row and row["state"] == "sold" and row["got"] == 30 and len(todo.lines) == lines - 1)
    listing = next(line for line in todo.lines if "done" in line.buttons)
    listing.buttons["note"].click()
    listing.buttons["done"].click()
    check("a price is copied and marked as listed there, and the line goes", copied[-1].startswith("~price ") and len(todo.lines) < lines - 1
          and any(i["mark"] and i["mark"]["state"] == "listed" for i in page.items) and not problems)
    jobs.snapshot(page.wealth_file, "Tab 1", 20.0)
    window.go("wealth")
    window.go("sales")
    app.processEvents()
    check("wealth and sales have what was recorded", len(window.pages["wealth"].chart.sold) == 1 and "Sold Loop" in window.pages["sales"].words.toPlainText() + str(row))
    # sales that the trade site lists; nothing is sent
    reader, clock = window.pages["sales"].session, [1000000.0]
    reader.now = lambda: clock[0]
    asks = []
    kept_ask, reader.ask = reader.ask, lambda: asks.append(clock[0])
    reader.due()
    check("without a login nothing is asked", not asks and window.pages["sales"].login.isVisibleTo(window) and not window.pages["sales"].again.isVisibleTo(window))
    window.pages["sales"].tabs.rates.setdefault("divine", 300.0)
    entry_ = {"item_id": "a1", "time": "2026-12-29T10:00:00Z", "price": {"amount": 3, "currency": "divine"}, "item": dict(entry["item"], league=sales.Ledger(jobs.LocalMarket({})).market.league)}
    reader.take({"status": 200, "body": json.dumps({"result": [entry_]})})
    bought = [r for r in sales.Ledger(jobs.LocalMarket(page.rates)).rows if r.get("sale")]
    check("a sale of the site is recorded with its price", len(bought) == 1 and bought[0]["got"] == 900 and "1 new sale" in reader.words and reader.logged_in()
          and window.pages["sales"].again.isVisibleTo(window))
    reader.take({"status": 200, "body": json.dumps({"result": [entry_]})})
    reader.keep(login=False)
    window.pages["sales"].controls()
    kept_record, pages.sold.record = pages.sold.record, lambda *_: 1 / 0
    try:
        reader.take({"status": 200, "body": json.dumps({"result": []})})
        app.processEvents()
    finally:
        pages.sold.record = kept_record
    check("the page shows the login even when recording fails", window.pages["sales"].login.isHidden() and "ZeroDivisionError" in "".join(problems))
    problems.clear()
    reader.take({"status": 200, "body": json.dumps({"result": [entry_]})})
    check("the same answer again changes nothing", "no new sales" in reader.words and len([r for r in sales.Ledger(jobs.LocalMarket(page.rates)).rows if r.get("sale")]) == 1)
    reader.due()
    reader.keep(asked=[clock[0]])
    reader.due()
    clock[0] += 1801
    reader.due()
    check("it is read every half hour", len(asks) == 2)
    reader.keep(asked=[clock[0] - n for n in range(8, 0, -1)])
    check("and at most 8 times in 3 hours", 10700 < reader.wait() <= 10800)
    reader.keep(asked=[])
    reader.take({"status": 429, "wait": "600", "body": ""})
    check("a lock of the site is waited out", reader.wait() == 600 and "locked" in reader.words)
    reader.take({"status": 403, "wait": None, "body": "<html>checking"})
    still = reader.logged_in()
    reader.take({"status": 401, "wait": None, "body": "{}"})
    check("only a refusal of the login asks for a new one", still and not reader.logged_in())
    check("a login does not lead to other sites", session.allowed("www.pathofexile.com") and session.allowed("steamcommunity.com")
          and not session.allowed("pathofexile.com.evil.net") and not session.allowed("evilpathofexile.com"))
    reader.ask = kept_ask
    window.go("settings")
    settings = window.pages["settings"]
    for key, value in (("league", "Next"), ("skills", "Lightning Arrow, Bow Shot"), ("max_cost", "50")):
        settings.fields[key].setText(value)
    settings.save()
    written = jobs.settings()
    check("the settings are saved in their types and other keys stay", settings.said.text() == "Saved." and written["league"] == "Next" and written["budgets"] == [20]
          and written["skills"] == ["Lightning Arrow", "Bow Shot"] and written["kept"] == 1 and jobs.options()["max_cost"] == 50)
    acting('print("Price models are ready")')
    settings.estimates.click()
    check("the price models are fetched as a job, and its end is told", until(lambda: page.work.job is None) and "Price models are ready" in page.bar.words)
    jobs.subprocess.Popen = real
    settings.fields["max_cost"].setText("many")
    settings.save()
    check("a wrong number is refused", "not a number" in settings.said.text() and jobs.options()["max_cost"] == 50 and not problems)

    settings.fields["max_cost"].setText("50")
    settings.fields["price_key"].setKeySequence(QKeySequence("Ctrl+D"))
    settings.save()
    check("another price check key can be chosen", jobs.options()["price_key"] == "Ctrl+D" and [0x11, ord("D")] == overlay.KEYS and page.actions["check"].text().endswith("Ctrl+D"))
    settings.fields["price_key"].setKeySequence(QKeySequence("Ctrl+C"))
    settings.save()
    check("but not the one the app sends itself", "price check key" in settings.said.text() and jobs.options()["price_key"] == "Ctrl+D" and [0x11, ord("D")] == overlay.KEYS)
    refused = 0
    for text in ("", "E", "Shift", "Alt+C", "Meta+E", "Alt+F4", "F13", "Ctrl+Ctrl+D"):
        try:
            jobs.hotkey(text)
        except ValueError:
            refused += 1
    check("nor one that would fire while typing", refused == 8 and jobs.hotkey("F5") == ("F5", [0x74]) and jobs.hotkey("Shift+Alt+1") == ("Alt+Shift+1", [0x12, 0x10, 0x31])
          and jobs.hotkey("Shift+E") == ("Shift+E", [0x10, 0x45]) and jobs.hotkey("Shift+!") == jobs.hotkey("!") == ("Shift+1", [0x10, 0x31]))
    settings.fields["price_key"].setKeySequence(QKeySequence("Alt+E"))
    settings.save()

    window.go("waystones")
    stones = window.pages["waystones"]
    words = stones.result.toPlainText
    check("nothing is chosen at first", words() == "" and len(stones.known["mods"]) == 32)
    stones.fields["tier_from"].setValue(14)
    stones.fields["pack_size"].setText("25")
    stones.picks["avoid"]["MapPlayerEnfeeble"][0].click()
    line, roll = stones.picks["want"]["MapMonsterDamageAsFire"]
    roll.setText("15")
    roll.textEdited.emit("15")
    stones.fields["uncorrupted"].setChecked(True)
    made = words()
    check("the choices become the words of the search", line.isChecked() and made == stash_waystone.search({"tier": (14, 16), "pack_size": 25, "corrupted": "no", "want": {"MapMonsterDamageAsFire": 15}, "avoid": {"MapPlayerEnfeeble": 0}}))
    stones.copy()
    check("they are copied to paste", QGuiApplication.clipboard().text() == made)
    stones.fields["tier_to"].setValue(3)
    check("the lowest tier goes along below the highest", stones.fields["tier_from"].value() == 3)
    stones.fields["tier_to"].setValue(16)
    stones.fields["tier_from"].setValue(14)
    stones.named = lambda *_: "Juiced"
    stones.add_profile()
    stones.reset()
    stones.fields["auto"].setChecked(True)
    stones.fields["delirious"].setChecked(True)
    check("a profile has choices of its own, copied on every change when asked", words() == "delir" == QGuiApplication.clipboard().text())
    window.go("stash")
    window.go("waystones")
    check("the open profile is kept", stones.names.currentText() == "Juiced" and words() == "delir")
    stones.open_profile("Default")
    check("and so is the other", words() == made)
    opened = []
    with mock.patch.object(waystones.webbrowser, "open", opened.append):
        stones.open_trade()
    check("the trade site is opened with the same search", len(opened) == 1 and "map.waystone" in opened[0] and "map_tier" in opened[0] and stones.said.text() == "")
    before = window.menu["waystones"].icon().cacheKey()
    Image.new("RGBA", (40, 40), (200, 90, 20, 255)).save(os.path.join(page.icon_folder, "page_waystones.png"))
    window.show_pictures()
    check("the menu shows the picture of the game once it is there", window.menu["waystones"].icon().cacheKey() != before)

    # the Expedition page
    made, window.expedition, started, was = window.expedition, None, w.STARTED, window.page
    w.STARTED = 0
    window.go("expedition")
    check("after an update beside the open app a page of the new version is not mixed in", window.expedition is None and window.page == was and "open it again" in window.statusBar().currentMessage())
    w.STARTED = time.time() + 5
    check("without one it is opened", not w.updated())
    window.expedition, w.STARTED = made, started
    unknown = False
    try:
        w.icon("no such icon")
    except KeyError:
        unknown = True
    check("an unknown icon is an error and does not end the program", unknown)
    window.go("expedition")
    app.processEvents()
    planner.show_map(Image.new("RGB", (600, 400)), None, os.path.join(folder, "marks.json"))
    planner.ready(Marks([("remnant", 100, 200), ("currency", 500, 200)], (300, 200)), False)

    def click(x, y, button=Qt.MouseButton.LeftButton, held=Qt.KeyboardModifier.NoModifier):
        place = planner.on_canvas(x, y)
        planner.canvas.mousePressEvent(mouse(QEvent.Type.MouseButtonPress, planner.canvas, *place, button, held))
        planner.canvas.mouseReleaseEvent(mouse(QEvent.Type.MouseButtonRelease, planner.canvas, *place, button, held))

    done = lambda: "Uncovers" in planner.status and "better one" not in planner.status
    click(100, 200)
    planner.start()
    check("the plan takes a marked remnant", until(done, 30) and "important: 1 of 1" in planner.status and os.path.exists(planner.output))
    check("the marks are saved and the bar is empty again", store.exists(planner.saved) and planner.bar.share == 0)
    click(500, 200, Qt.MouseButton.RightButton)
    check("a right click means never blast it", planner.marks.forbid == [(500, 200)])
    planner.marks.start = None
    planner.start()
    check("a plan without a detonator says what is missing", "Shift+click" in planner.status)
    click(300, 200, held=Qt.KeyboardModifier.ShiftModifier)
    check("marking the detonator starts the plan by itself", planner.status.startswith("Planning") and until(done, 30) and planner.chain and not problems)

    # the plan over the map in the game
    from poe2.app import map_marks
    shift, looks, sizes = [(40, -30)], [0], []
    rng = __import__("numpy").random.RandomState(3)
    ground = Image.fromarray(rng.randint(0, 90, (1440, 2560, 3), "uint8"))
    signs = [Image.fromarray(rng.randint(0, 255, (21, 21, 3), "uint8")) for _ in range(9)]
    spots = [(900 + 90 * (n % 3) + 7 * n, 500 + 80 * (n // 3)) for n in range(9)]

    def game_screen(moved, shown=True):
        looks[0] += 1
        out = ground.copy()
        for sign, (x, y) in zip(signs, spots if shown else []):
            out.paste(sign, (x - 10 + moved[0], y - 10 + moved[1]))
        return out
    showing = [True]
    overlay.game, overlay.leave_out = lambda: (0, 0, 2560, 1440), lambda window: True
    overlay.picture = lambda box: sizes.append(box[2:]) or game_screen(shift[0], showing[0]).crop((box[0], box[1], box[0] + box[2], box[1] + box[3]))
    planner.show_map(game_screen((0, 0)), Marks([("currency", x, y) for x, y in spots], (900, 480)), os.path.join(folder, "over"))
    planner.start()
    until(done, 30)
    real_marks = map_marks.MapMarks
    planner.over = real_marks()
    planner.over.setAttribute(Qt.WidgetAttribute.WA_DontShowOnScreen)
    planner.show_on_game()
    over = planner.over
    check("the plan is drawn over the game where the map is now", until(lambda: over.isVisible() and over.drawn and over.drawn[1] == (40, -30)) and len(over.places) == len(planner.chain) + 1)
    often = map_marks.VIEW, map_marks.LATER, map_marks.COUNT
    # what the thread looks for every few seconds beside following takes larger pictures, and a slow machine gets one here
    map_marks.VIEW = map_marks.LATER = map_marks.COUNT = 1e9
    del sizes[:]
    shift[0] = (52, -21)
    check("and follows the map", until(lambda: over.drawn[1] == (52, -21)))
    check("with a small part of the screen, not all of it", sizes and max(w * h for w, h in sizes) < 2560 * 1440 / 10)
    map_marks.VIEW, map_marks.LATER, map_marks.COUNT = often
    at = over.on_game((1000, 500))
    check("at the right place of the window", abs(at.x() * over.devicePixelRatioF() - 1052) < 1 and abs(at.y() * over.devicePixelRatioF() - 479) < 1 and not over.grab().isNull() and not problems)
    flags = over.windowFlags()
    check("clicks go through to the game", bool(flags & Qt.WindowType.WindowTransparentForInput) and bool(flags & Qt.WindowType.WindowDoesNotAcceptFocus))
    showing[0] = False
    check("without the map nothing is drawn", until(lambda: not over.isVisible()) and "not on the screen" in planner.status)
    showing[0], shift[0] = True, (-300, 200)
    check("a map that moved far is found again", until(lambda: over.isVisible() and over.drawn[1] == (-300, 200), 15))
    # explosives placed in the game: only those near the character are on its map
    art = Image.fromarray(rng.randint(0, 255, (8, 8, 3), "uint8")).resize((34, 34)).convert("RGBA")
    looked_for, map_marks.explosives, map_marks.COUNT = map_marks.explosives, lambda: [art], 0.1
    planner.chain = planner.chain or [(900, 520, []), (950, 560, [])]
    first, second = planner.chain[0][:2], (1010, 640)
    beside = planner.marks.start[0] + 8, planner.marks.start[1] + 6
    lying, bare = [first, beside], overlay.picture

    def with_explosives(box):
        out = bare(box)
        for x, y in lying:
            out.paste(art.convert("RGB"), (round(x) - 17 + shift[0][0] - box[0], round(y) - 17 + shift[0][1] - box[1]))
        return out
    overlay.picture = with_explosives
    until(lambda: over.isVisible() and over.drawn[1] == shift[0])
    shift[0] = (1280 - round(first[0]), 700 - round(first[1]))
    planned = len(planner.chain)
    check("a placed explosive is seen in the game", until(lambda: len(planner.marks.placed) == 1, 15) and max(abs(a - b) for a, b in zip(planner.marks.placed[0], first)) <= 2)
    check("the plan goes on after it", until(lambda: over.first == 2 and (len(planner.chain) < planned or done()), 30) and "1 of" in planner.status)
    check("what looks like one at the detonator is not counted", len(planner.marks.placed) == 1)
    check("placed ones are drawn with their number, from the detonator on", len(over.places) == 2 + len(planner.chain) and over.places[0] == planner.marks.start and not over.grab().isNull())
    lying.append(second)
    check("one placed elsewhere is taken into the plan", until(lambda: len(planner.marks.placed) == 2 and over.first == 3, 30) and not problems)
    # the counter of the game tells of explosives that were never seen
    counters, shown = Image.open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "expedition_counter.png")), [4]

    def with_counter(box):
        out = with_explosives(box)
        x, y, wide, high = expedition_counter.place(2560)
        out.paste(counters.crop((0, 36 * shown[0], wide, 36 * shown[0] + high)), (x - box[0], y - box[1]))
        return out
    overlay.picture = with_counter
    planner.count.setValue(18)
    check("explosives that were placed unseen are counted by the number in the game", until(lambda: over.first == 5 and len(planner.chain) <= 14 and "not seen yet" in planner.status, 30)
          and planner.marks.unseen == 2 and not over.grab().isNull() and not problems)
    shown[0] = 0
    check("with none placed the number of explosives is filled in", until(lambda: planner.count.value() == 15 and not planner.marks.placed and over.first == 1, 30))
    overlay.picture = with_explosives
    check("they are found again when the counter is not on the screen", until(lambda: len(planner.marks.placed) == 2 and over.first == 3, 30))
    # the character hides a new explosive at first: the number falls before it is seen
    watch = map_marks.Watch(planner.watch.follow, False, start=(0, 0), left=(15, False))
    watch.shift, hidden = (0, 0), planner.marks.start
    lying[:], shift[0], shown[0] = [], (0, 0), 4
    overlay.picture = with_counter
    near_him = (1290, 710)
    for _ in range(4):
        watch.count((0, 0, 2560, 1440))
    lying.append(near_him)
    for _ in range(3):
        watch.count((0, 0, 2560, 1440))
    told = [n for n in list(watch.news.queue) if n[0] == "placed"]
    check("an explosive that is seen late is still the one that was placed last", told[0][1:] == ([], (14, True), []) and len(told[-1][3]) == 1 and told[-1][3] == told[-1][1])
    overlay.picture = with_explosives
    lying[:] = [first, second]
    # more pictures of the map, and what the game allows
    from concurrent.futures import ThreadPoolExecutor
    pool, planner.pool = planner.pool, ThreadPoolExecutor(2)
    planner.sight = expedition_walls.Sight(expedition_walls.evidence(game_screen((0, 0))))
    planner.look_at_walls(game_screen((20, 10)), (20, 10))
    check("the walls are read again from what the map shows later", until(lambda: not planner.looking, 20) and planner.sight.times.max() == 2 and planner.lines is not None and not problems)
    planner.pool = pool
    planner.walls.setChecked(False)
    planner.walls.setChecked(True)
    usual = planner.reach = planner.usual  # the explosives above lay far apart
    store.save(os.path.join(planner.folder, "reach"), {})
    planner.learn_reach(usual * 1.2)
    check("a longer wire than thought is used at once", planner.reach == usual * 1.2 and planner.learned_reach() == usual)
    planner.saved = os.path.join(folder, "another map")
    planner.learn_reach(usual * 1.1)
    planner.learn_reach(usual * 5)
    check("and on the next maps the least of what the last ones allowed", abs(planner.learned_reach() - usual * 1.1) < 0.1)
    planner.reach = usual
    until(done, 30)
    shift[0] = (-300, 200)
    lying[:] = []
    until(lambda: over.isVisible() and over.drawn[1] == (-300, 200), 15)
    time.sleep(0.8)
    app.processEvents()
    check("explosives far from the character are remembered though the game no longer shows them", len(planner.marks.placed) == 2)
    overlay.picture, map_marks.COUNT, map_marks.explosives = bare, 1.5, looked_for
    until(lambda: over.isVisible(), 15)
    planner.mark(1, 1, 30, False, False)
    check("a plan that no longer fits the marks is not drawn", until(lambda: not over.isVisible()) and planner.over_on)
    planner.start()
    check("the new one is", until(lambda: over.isVisible(), 30))
    showing[0] = False
    until(lambda: not over.isVisible())
    planner.tell_over("Reading")
    check("what is going on is said over the game, also without the map", until(lambda: over.isVisible() and over.drawn[1] is None) and not over.grab().isNull() and not problems)
    planner.show_on_game()
    seen = looks[0]
    time.sleep(0.6)
    check("the same button ends it, and no more pictures are taken", not over.isVisible() and not planner.over_on and looks[0] <= seen + 1)
    read = map_marks.e.read
    map_marks.e.read = lambda frame: [("currency", x, y, 1.0) for x, y in spots] + [("detonator", 900, 480, 1.0)]
    finder, map_marks.Finder = map_marks.Finder, lambda: types.SimpleNamespace(sees=lambda frame: False)
    blind, reads = map_marks.Watch(None, True), []
    map_marks.e.read, reading = lambda frame: reads.append(1) or [], map_marks.e.read
    blind.look()
    check("without a detonator on the screen the icons are not read", not reads and blind.news.empty())
    map_marks.Finder = lambda: types.SimpleNamespace(sees=lambda frame: True)
    blind = map_marks.Watch(None, True)
    for _ in range(9):
        blind.searched = 0
        blind.look()
    check("a map that cannot be planned is read ever more rarely", len(reads) == 4)
    map_marks.e.read = reading
    late = map_marks.Watch(None, True)
    late.look()
    check("a map without a plan is sent to be planned, once", late.news.get_nowait()[0] == "new" and (setattr(late, "searched", 0), late.look(), late.news.empty())[2])
    kept_plan = map_marks.Watch(map_marks_follow(game_screen((0, 0)), spots), False, False)
    showing[0], kept_plan.missing = False, time.time() - 100
    kept_plan.look()
    check("a plan with marks made by hand is never replaced by itself", kept_plan.news.empty())
    map_marks.e.read, map_marks.Finder = read, finder
    overlay.game = lambda: None

    # one window, and how it was left
    name = "poe2-tools-test-%d" % os.getpid()
    check("without a window there is nothing to call", not w.show_open("sales", None, name))
    server = w.listen(window, name)
    window.setWindowState = window.raise_ = window.activateWindow = lambda *_: None  # nothing comes on the screen
    second = subprocess.Popen([sys.executable, "-c", "import sys; from poe2.app import window as w; w.make_app(); sys.exit(not w.show_open('sales', None, %r))" % name],
                              cwd=os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
    check("a second start shows its page in the open window", until(lambda: window.page == "sales") and second.wait(10) == 0)
    window.fold(True)
    page.open_tab("public 19")
    window.close()
    again = w.Window(scan, None, prices, planner)
    again.setAttribute(Qt.WidgetAttribute.WA_DontShowOnScreen)
    again.restore()
    check("the window remembers its tab and menu, beside the settings", again.stash.tab == "public 19" and again.narrow and jobs.options()["max_cost"] == 50)
    check("a place on a screen that is gone is not used", not w.on_screen(90000, 50, 1000, 700) and w.on_screen(40, 40, 1000, 700))
    again.stash.close_jobs()
    server.close()

check("nothing failed unseen", not problems)
print("%d failure(s)" % len(failures))
sys.stdout.flush()
sys.exit(1 if failures else 0)
