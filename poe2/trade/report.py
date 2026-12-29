"""An HTML page with the upgrades found per slot and short links, because trade links are too long for a terminal.

find_upgrades.py updates it after every slot: data/upgrades_report.html (the rows are kept in the database).
"""
import html, os, time

from poe2.core import store
from poe2.trade.market import ROOT

ROWS = os.path.join(ROOT, "data", "upgrades_report")
SEARCHED = os.path.join(ROOT, "data", "search_report.html")
PAGE = os.path.join(ROOT, "data", "upgrades_report.html")
STYLE = """:root{color-scheme:light dark}body{font:15px system-ui,sans-serif;margin:2rem auto;max-width:70rem;padding:0 1rem}
table{border-collapse:collapse;width:100%}th,td{text-align:left;vertical-align:top;padding:.4rem .6rem;border-bottom:1px solid #8886}
td.n{text-align:right;white-space:nowrap}small{opacity:.75}"""


def page(slots, skills):
    esc = lambda value: html.escape(str(value), quote=True)
    out = ["<!DOCTYPE html><html lang=en><meta charset=utf-8><title>PoE2 upgrades</title><style>%s</style>" % STYLE,
           "<h1>Upgrades found</h1><p>Every item is measured alone. Before buying several, check them together "
           "with check_set.</p>"]
    for name, kept in sorted(slots.items(), key=lambda s: -s[1]["time"]):
        out.append("<h2>%s</h2><p><small>searched %s, build %s</small></p>" % (
            esc(name), time.strftime("%Y-%m-%d %H:%M", time.localtime(kept["time"])), esc(kept["build"])))
        if kept.get("weighted"):
            out.append("<p><a href=\"%s\">Search the trade site by total value for this build</a> (every useful modifier "
                       "at once; the site only allows it when you are logged in)</p>" % esc(kept["weighted"]))
        if not kept["rows"]:
            out.append("<p>No upgrade found.</p>")
            continue
        out.append("<table><tr><th>Item</th><th>Replaces</th><th>Price</th>%s<th>EHP</th><th>Modifiers</th></tr>"
                   % "".join("<th>%s</th>" % esc(s) for s in skills))
        for row in kept["rows"]:
            notes = [n for n in (row["runes"] and "with " + row["runes"], row["broken"] and "BREAKS: " + row["broken"]) if n]
            out.append("<tr><td><a href=\"%s\">%s</a><br><small>%s</small></td><td>%s<br><small>%s</small></td>"
                       "<td class=n>%s<br><small>~%.0f ex</small></td>%s<td class=n>%+.1f%%</td><td>%s</td></tr>" % (
                           esc(row["link"]), esc(row["name"]), esc("; ".join([row["base"]] + notes)), esc(row["old"]),
                           esc(row["slot"]), esc(row["price"]), row["ex"],
                           "".join("<td class=n>%+.1f%%</td>" % d for d in row["dps"]), row["ehp"],
                           "<br>".join(map(esc, row["mods"]))))
        out.append("</table>")
    return "\n".join(out)


def listings_page(title, rows):
    """A page for search_item: (name, price, modifiers, link) per listing."""
    esc = lambda value: html.escape(str(value), quote=True)
    body = "".join("<tr><td><a href=\"%s\">%s</a></td><td class=n>%s</td><td>%s</td></tr>" % (
        esc(link), esc(name), esc(price), "<br>".join(map(esc, mods))) for name, price, mods, link in rows)
    with open(SEARCHED, "w", encoding="utf-8") as f:
        f.write("<!DOCTYPE html><html lang=en><meta charset=utf-8><title>PoE2 search</title><style>%s</style><h1>%s</h1>"
                "<p><small>searched %s</small></p><table><tr><th>Item</th><th>Price</th><th>Modifiers</th></tr>%s</table>"
                % (STYLE, esc(title), time.strftime("%Y-%m-%d %H:%M"), body))
    return SEARCHED


def update(name, build, rows, skills, weighted=None):
    with store.transaction(ROWS):
        slots = store.load(ROWS)
        slots[name] = {"time": time.time(), "build": build, "rows": rows, "weighted": weighted}
        store.save(ROWS, slots)
    with open(PAGE, "w", encoding="utf-8") as f:
        f.write(page(slots, skills))
    return PAGE
