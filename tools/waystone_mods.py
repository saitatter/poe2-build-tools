"""Writes rust/crates/poe2/src/waystone_mods.json, the modifiers a waystone can have, from the RePoE export of the game's data and the modifier ids of the trade site.
Usage: python tools/waystone_mods.py [mods.min.json]      run it again after a patch of the game
"""
import json, os, re, sys, urllib.request

SOURCE = "https://repoe-fork.github.io/poe2/mods.min.json"
STATS_URL = "https://www.pathofexile.com/api/trade2/data/stats"
OUT = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "rust", "crates", "poe2", "src", "waystone_mods.json")
# what a modifier adds to the waystone, which the item shows as totals at its top, and not among its modifiers
YIELD = re.compile(r"found in (this )?Area|Pack size|Magic and Rare|Rare Monsters have .*Monster Modifiers|Monsters have .*% more Effectiveness")


def fetch_stat_ids():
    req = urllib.request.Request(STATS_URL, headers={"User-Agent": "poe2-tools"})
    with urllib.request.urlopen(req, timeout=60) as answer:
        data = json.load(answer)
    stats = {}
    for group in data.get("result", []):
        for entry in group.get("entries", []):
            text = (entry.get("text") or "").lower()
            if text and text not in stats:
                stats[text] = entry.get("id")
    return stats


def words(line):
    """The line as the game shows it, without the links of its words."""
    return re.sub(r"\[(?:[^\]|]*\|)?([^\]]*)\]", r"\1", line)


def plain(line):
    """Every number or range as #."""
    return re.sub(r"\(\d+-\d+\)|\d+", "#", words(line))


def read(mods, stats):
    """stats: {line in small letters: its id on the trade site}. range: what the first number of the first line can be, over all tiers."""
    found, yields = {}, set()
    for key, mod in mods.items():
        if mod.get("domain") != "area" or mod.get("generation_type") not in ("prefix", "suffix"):
            continue
        if not any(w["weight"] > 0 and (w["tag"] == "default" or w["tag"].startswith("map_key")) for w in mod["spawn_weights"]):
            continue
        lines = [plain(line) for line in (mod.get("text") or "").split("\n") if line]
        yields.update(line for line in lines if YIELD.search(line))
        entry = found.setdefault(re.sub(r"\d+$", "", key), {"name": mod["name"], "lines": []})
        entry["lines"] += [line for line in lines if not YIELD.search(line) and line not in entry["lines"]]
        first = next((words(line) for line in (mod.get("text") or "").split("\n") if entry["lines"] and plain(line) == entry["lines"][0]), "")
        rolls = [int(n) for n in re.findall(r"\d+", re.search(r"\(\d+-\d+\)|\d+|$", first).group())] + entry.get("range", [])
        if rolls:
            entry["range"] = [min(rolls), max(rolls)]
    for entry in found.values():
        first = entry["lines"][0].lower() if entry["lines"] else ""
        entry["stat"] = stats.get(first) or stats.get(re.sub("[+-]#", "#", first))  # None: the site cannot search for it
    return {"mods": sorted((dict(entry, id=key) for key, entry in found.items() if entry["lines"]), key=lambda m: m["lines"]), "yields": sorted(yields)}


if __name__ == "__main__":
    if sys.argv[1:]:
        with open(sys.argv[1], encoding="utf-8") as f:
            data = json.load(f)
    else:
        with urllib.request.urlopen(urllib.request.Request(SOURCE, headers={"User-Agent": "poe2-tools"}), timeout=120) as answer:
            data = json.load(answer)
    made = read(data, fetch_stat_ids())
    with open(OUT, "w", encoding="utf-8", newline="\n") as f:
        json.dump(made, f, indent=1)
        f.write("\n")
    print("%d modifiers written to %s" % (len(made["mods"]), OUT))
