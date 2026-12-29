"""The stash tabs for an agent, without the window: what is in them, prices, imports and marks. The MCP tool "stash".

Everything is read from the files the window uses, and an open window shows by itself what is changed here. Slow work (pricing,
importing) runs in the background: start it, then ask for the status. Nothing is sent to the game.
"""
import time

from poe2.items import stash_jobs, stash_run, stash_tab, triage
from poe2.items.stash_tab import listed_price, money, unsure

FAR = 1.5, 0.7  # listed for this many times the estimate: too much, too little
SHOW = {
    "all": lambda i: True,
    "waiting": lambda i: i.get("state", "done") != "done",
    "unlisted": lambda i: i["verdict"] in ("SELL", "CRAFT") and listed_price(i) is None and not i.get("mark"),
    "listed": lambda i: listed_price(i) is not None,
    "overpriced": lambda i: bool(i["worth"] and listed_price(i) and listed_price(i) > FAR[0] * i["worth"]),
    "underpriced": lambda i: bool(i["worth"] and listed_price(i) and listed_price(i) < FAR[1] * i["worth"]),
    "uncertain": unsure,
    "marked": lambda i: bool(i.get("mark")),
}
SHOW.update({verdict.lower(): lambda i, verdict=verdict: i["verdict"] == verdict for verdict in triage.ORDER})
LEFT = ("salvaged", "disenchanted", "removed")
STATES = ("listed", "sold", "withdrawn", "undo") + LEFT + ("back",)


class Tab:
    def __init__(self, name, path, prices):
        self.name, self.path = name, path
        self.items, self.rates, self.notes = stash_tab.load(path, prices or triage.DETAILS)


def read(base, name=None):
    """The tabs, or the one of this name, with the marks and what the sales say about each item."""
    found = stash_jobs.tabs(base)
    if name and name not in found:
        raise ValueError("no tab \"%s\"; there are: %s" % (name, ", ".join(found)))
    tabs = [Tab(n, *files) for n, files in found.items()]
    rates = next((t.rates for t in tabs if t.rates.get("divine")), {})
    tabs = [t for t in tabs if name in (None, t.name)]
    for tab in tabs:
        tab.rates = tab.rates or rates
        stash_jobs.learn(tab.items, tab.rates)
    return tabs


def ref(tab, item):
    """The name of one item for the other actions: "public 19@0,10"."""
    return "%s@%d,%d" % ((tab.name,) + tuple(item["cell"][:2]))


def one(base, wanted, name=None):
    """(tab, item) for a ref, or for words that only one item has."""
    if not wanted:
        raise ValueError("name the item: its ref from action=items, or words of its name")
    tabs = read(base, name)
    found = [(t, i) for t in tabs for i in t.items if ref(t, i) == wanted.strip()]
    if not found:
        found = [(t, i) for t in tabs for i in t.items if wanted.strip().lower() in i["title"].lower()] or [
            (t, i) for t in tabs for i in t.items if stash_tab.matches(i, wanted)]
    if len(found) != 1:
        raise ValueError("%s items match \"%s\"%s" % (len(found) or "no", wanted, ": " + "; ".join("%s %s" % (ref(t, i), i["title"]) for t, i in found[:10])))
    return found[0]


def summary(base):
    lines = ["tab | items | not priced | to sell, asking together | listed | oldest price"]
    for tab in read(base):
        asked = [(i["price"] or {}).get("at") for i in tab.items]
        oldest = min((at for at in asked if at), default=None)
        lines.append(" | ".join((tab.name, str(len(tab.items)), str(stash_run.waiting(tab.items)), money(stash_tab.selling(tab.items), tab.rates),
                                 str(sum(map(SHOW["listed"], tab.items))), stash_tab.age(time.time() - oldest) if oldest else "-")))
    return "\n".join(lines + ["Prices are what sellers ask, not sales.", status()])


def table(base, name=None, show="all", find="", min_worth=0.0, limit=40):
    if show not in SHOW:
        raise ValueError("show is one of " + ", ".join(SHOW))
    tabs = read(base, name)
    rows = [(t, i) for t in tabs for i in t.items if SHOW[show](i) and stash_tab.matches(i, find) and (not min_worth or (i["worth"] or 0) >= min_worth)]
    rows.sort(key=lambda row: -(row[1]["worth"] or 0))
    lines = ["%d of %d items%s" % (len(rows), sum(len(t.items) for t in tabs), ", the dearest %d shown" % limit if len(rows) > limit else ""),
             "ref | do | item | class | asks about (? = uncertain) | listed for | craft first"]
    for tab, item in rows[:limit]:
        mark, craft = item.get("mark") or {}, item["craft"] or {}
        listed = listed_price(item)
        lines.append(" | ".join((
            ref(tab, item), item["verdict"] or "not priced", item["title"], item["class"], money(item["worth"], tab.rates) + ("?" if unsure(item) else "") if item["worth"] is not None else "-",
            mark["state"] if mark and mark["state"] != "listed" else money(listed, tab.rates) if listed is not None else "-",
            "+" + money(craft["net"], tab.rates) if craft.get("net") is not None else "-")))
    return "\n".join(lines)


def describe(tab, item):
    """Everything the panel of the window says, with the text of the item for the other tools."""
    lines = ["%s: %s" % (ref(tab, item), item["title"])]
    for style, text in stash_tab.details(dict(item, text=""), tab.rates)[1:]:
        lines.append("\n" + text if style == "head" else text)
    value = (item.get("learned") or {}).get("price") or item["worth"]
    if value is not None:
        lines.append("\nPrice note for the game: " + stash_jobs.price_note(value, tab.rates))
    return "\n".join(lines + ["\nTEXT", item["text"]])


def mark(base, wanted, state, price=None, name=None, off=False):
    if state not in STATES:
        raise ValueError("state is one of " + ", ".join(STATES))
    if state == "back":
        path = stash_jobs.tabs(base)[read(base, name or "Tab 1")[0].name][0]
        return "the last item taken off is back" if stash_tab.bring_back(path) else "nothing was taken off this tab"
    tab, item = one(base, wanted, name)
    if off and state not in LEFT + ("sold",):
        raise ValueError("off=true is for an item that was sold")
    if state not in LEFT:
        row = stash_jobs.mark(tab.rates, item, state, price)
        value = row and (row.get("got") if state == "sold" else row.get("asked") if state == "listed" else None)
    else:
        value = None
    if off or state in LEFT:
        if not stash_tab.take_out(tab.path, item["cell"], state):
            raise ValueError("%s is not in the tab any more" % item["title"])
    return "%s: %s%s%s" % (item["title"], "mark removed" if state == "undo" else state, " for " + money(value, tab.rates) if value else "",
                           ", off the tab" if off or state in LEFT else "")


def status():
    state = stash_jobs.last_board()
    if not state:
        return "Nothing runs in the background."
    if stash_jobs.running():
        return "RUNNING, started by %s: %s" % (state["by"], stash_jobs.board_words(state))
    if state.get("running"):
        return "The last job (%s) ended without a message: it was closed or it crashed. What was priced is kept." % state["kind"]
    return "Nothing runs now. The last job (%s, %s) %s: %s" % (state["kind"], stash_tab.age(time.time() - state["beat"]), "FAILED" if state["failed"] else "ended", state["says"])


def value(action="tabs", tab=None, item=None, show="all", find="", min_worth=0.0, limit=40, state=None, price=None, off=False, base=triage.OPEN):
    if action == "tabs":
        return summary(base)
    if action == "items":
        return table(base, tab, show, find, min_worth, limit)
    if action == "item":
        return describe(*one(base, item, tab))
    if action == "mark":
        return mark(base, item, state, price, tab, off)
    if action in ("price", "import"):
        steps = stash_run.start(action, [tab] if tab and action == "price" else [], base=base)
        return "Started in the background: %s. Ask with action=status; the trade site allows few searches, so pricing takes minutes." % ", ".join(steps)
    if action == "stop":
        return "Asked it to stop; action=status says when it has." if stash_jobs.ask_to_stop() else "Nothing runs in the background."
    if action == "status":
        return status()
    raise ValueError("action is tabs, items, item, price, import, status, stop or mark")
