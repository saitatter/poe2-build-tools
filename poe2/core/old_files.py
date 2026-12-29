"""The JSON files in which versions before the database kept what they remembered. store.py reads them once, when it makes the database.

They are moved to data/backup/json files, not deleted. Files of other names are left alone: they are not ours.
"""
import glob, json, os

AWAY = os.path.join("backup", "json files")
DOCUMENTS = ("flasks", "left_public", "listings_seen", "rate_state", "sales_history", "sales_history_last", "tab_order", "stash_job", "triage_items", "window",
             "upgrades_*", "*.prices", "tabs/*", "expedition/view", "expedition/scale", "expedition/marks *", "removed_tabs/*/*")


def _parts(kept, *names):
    """[(key, value, time)] of the parts of each league."""
    return [("%s|%s|%s" % (league, part, key), value, value["time"] if isinstance(value, dict) else 0)
            for league, all_of in kept.items() for part in names for key, value in all_of.get(part, {}).items()]


# how the files that are collections now become entries: [(key, value, time)]
COLLECTIONS = {
    "price_cache": lambda kept: [(key, value, value["time"]) for key, value in kept.items()],
    "site_cache": lambda kept: [(key, value, value["time"]) for key, value in kept.items()],
    "combos": lambda kept: _parts(kept, "prices", "learned"),
    "sales": lambda kept: [("%s|%08d" % (league, n), row, row.get("seen") or row["since"]) for league, rows in kept.items() for n, row in enumerate(rows)],
    "price_history": lambda kept: [("%s|%s" % (league, row["id"]), row, row["time"]) for league, rows in kept.items() for row in rows],
    "wealth": lambda kept: [("%017.6f|%s" % (point["time"], point["tab"]), point, point["time"]) for point in kept.get("points", [])],
    "public_items": lambda kept: [(text, item, 0) for text, item in kept.items()],
}


def find(folder):
    """[(file, name in the database)]"""
    found = []
    for pattern in tuple(COLLECTIONS) + DOCUMENTS:
        for file in sorted(glob.glob(os.path.join(glob.escape(folder), *(pattern + ".json").split("/")))):
            found.append((file, os.path.relpath(file, folder).replace(os.sep, "/")[:-len(".json")]))
    log = os.path.join(folder, "rate_log.jsonl")
    return found + ([(log, "rate_log")] if os.path.exists(log) else [])


def read(file, name):
    """(entries or None, value or None, when it was saved)"""
    saved = os.path.getmtime(file)
    with open(file, encoding="utf-8-sig") as f:
        if name == "rate_log":
            return [("%06d" % n, json.loads(line), saved) for n, line in enumerate(f) if line.strip()], None, saved
        kept = json.load(f)
    if name in COLLECTIONS:
        return [(key, value, at or saved) for key, value, at in COLLECTIONS[name](kept)], None, saved
    return None, kept, saved


def put_away(folder, files):
    for file in files:
        away = os.path.join(folder, AWAY, os.path.relpath(file, folder))
        try:
            os.makedirs(os.path.dirname(away), exist_ok=True)
            os.replace(file, away)
        except OSError:
            pass  # it is not read again, wherever it lies
