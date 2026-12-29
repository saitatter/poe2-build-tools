"""Which version this is, and whether a newer one was released on GitHub. Asked at most once a day; nothing about the user is sent."""
import json, os, re, time, urllib.error, urllib.request

from poe2.core import config, program, store

LATEST = "https://api.github.com/repos/saitatter/poe2-tools/releases/latest"
KEPT = os.path.join(config.ROOT, "data", "version")
HOURS = 24


def current():
    """From pyproject.toml, which every release changes; "" when it is missing."""
    try:
        with open(os.path.join(program.FILES, "pyproject.toml"), encoding="utf-8") as f:
            found = re.search(r'^version = "([^"]+)"', f.read(), re.M)
    except OSError:
        return ""
    return found.group(1) if found else ""


def numbers(version):
    """(1, 2, 3) of "v1.2.3"; () for anything else, such as a version for testers."""
    found = re.fullmatch(r"v?(\d+)\.(\d+)\.(\d+)", version or "")
    return tuple(map(int, found.groups())) if found else ()


def _ask():
    request = urllib.request.Request(LATEST, headers={"User-Agent": "poe2-tools", "Accept": "application/vnd.github+json"})
    try:
        with urllib.request.urlopen(request, timeout=15) as response:
            answer = json.loads(response.read())
    except urllib.error.HTTPError as error:
        if error.code != 404:
            raise
        answer = {}  # nothing was released yet
    return {"version": str(answer.get("tag_name") or ""), "page": str(answer.get("html_url") or "")}


def newer(ask=_ask, now=None):
    """{"version", "page"} of a released version newer than this one, else None. Without an answer it is asked again at the next start."""
    now = now or time.time()
    kept = store.load(KEPT)
    if not 0 <= now - kept.get("time", 0) < HOURS * 3600:
        try:
            kept = dict(ask(), time=now)
        except (OSError, ValueError, AttributeError):  # no network, or an answer that is none
            return None
        store.save(KEPT, kept)
    here, there = numbers(current()), numbers(kept.get("version"))
    good = kept.get("page", "").startswith("https://github.com/")  # it is opened in the browser
    return {"version": kept["version"].lstrip("v"), "page": kept["page"]} if here and there > here and good else None
