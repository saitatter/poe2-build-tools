"""Which items look valuable, without a search: the price models of StashSage (https://github.com/rheinze08/StashSage, MIT).

Usage: python -m poe2.items.estimates --install     get the models of your league, or newer ones (about 550 MB on the disk)
       python -m poe2.items.estimates items.txt     what the models say about these items

The models learned from what sellers ask, sold or not. On 49 rares (2026-12-29) they said about 20 times what the cheapest similar
listings ask, so the number is never shown as a price. They did order items better than the rules in triage.py: the dearer half held
18 of the 23 items worth 5 exalted or more, instead of 14. For weapons they did not help: imported ones have no damage in their text.
Everything is in data/stashsage, with a Python environment of its own; delete the folder to go back to the order without it.
"""
import argparse, hashlib, io, json, os, re, shutil, subprocess, sys, time, urllib.error, urllib.request, zipfile

from poe2.core import cli, config, program as programs
from poe2.items.items import read_items

HOME = os.path.join(config.ROOT, "data", "stashsage")
SOURCE, MODELS, ENV, READY = (os.path.join(HOME, name) for name in ("source", "models", "env", "ready.json"))
WORKER = os.path.join(os.path.dirname(os.path.abspath(__file__)), "estimates_worker.py")
COMMIT = "d7585b5d1855606868c34b13eceef88e38ffb871"  # the code that was read and tried; the models come from the newest release
RELEASE = "https://api.github.com/repos/rheinze08/StashSage/releases/latest"
CODE = "https://codeload.github.com/rheinze08/StashSage/zip/" + COMMIT
PACKAGES = ["numpy==2.2.6", "pandas==2.3.3", "scipy==1.15.3", "scikit-learn==1.6.1", "xgboost==3.0.5", "requests==2.32.5"]
PYTHONS = ("3.13", "3.12", "3.11")
PER_PRICE = 20.0  # what the models say, divided by this, is about what similar items are listed from
CHEAP = 30.0      # of the 11 rares below this, one was worth 5 exalted and none more
CLASSES = {"Rings", "Amulets", "Belts", "Quivers", "Jewels", "Body Armours", "Boots", "Gloves", "Helmets", "Shields", "Bucklers", "Foci"}


class EstimateError(ValueError):
    pass


def ready(league):
    """What is installed for this league, or None."""
    try:
        with open(READY, encoding="utf-8") as f:
            kept = json.load(f)
    except (OSError, ValueError):
        return None
    return kept if kept["league"] == league and kept["commit"] == COMMIT else None


def program():
    return os.path.join(ENV, *(("Scripts", "python.exe") if os.name == "nt" else ("bin", "python")))


def fits(item):
    """item: from items.parse"""
    return item["class"] in CLASSES and item["rarity"] in ("Rare", "Magic") and not item["unidentified"] and bool(item["mods"])


def ask(texts, seconds=120):
    """What the models say about each text, or None where they say nothing."""
    # the code keeps settings of its own; they stay in the folder too
    own = dict(os.environ, **{name: HOME for name in ("APPDATA", "LOCALAPPDATA", "USERPROFILE", "HOME")})
    try:
        done = subprocess.run([program(), "-I", WORKER, SOURCE, MODELS], input=json.dumps(texts).encode("utf-8"), stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE, timeout=seconds, env=own, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    except (OSError, subprocess.TimeoutExpired) as error:
        raise EstimateError(str(error)) from error
    answers = [line for line in done.stdout.decode("utf-8", "replace").splitlines() if line.startswith("RESULT ")]
    if done.returncode or not answers:
        raise EstimateError((done.stderr.decode("utf-8", "replace").strip().splitlines() or ["no answer"])[-1])
    found = json.loads(answers[-1][7:])
    if len(found) != len(texts):
        raise EstimateError("%d answers for %d items" % (len(found), len(texts)))
    return found


def of(items, league):
    """({number of the item: what the models say}, None or why there is nothing). Items they are not good for are left out."""
    wanted = [n for n, item in enumerate(items) if fits(item)]
    if not wanted or not ready(league):
        return {}, None
    try:
        found = ask([items[n]["text"] for n in wanted])
    except EstimateError as error:
        return {}, "the price models did not answer: %s" % error
    return {n: price for n, price in zip(wanted, found) if price is not None and price > 0}, None


# -- getting them
def _download(url):
    try:
        with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "poe2-price-helper"}), timeout=60) as reply:
            return reply.read()
    except OSError as error:  # HTTPError is one too
        raise EstimateError("cannot download %s: %s" % (url, error)) from error


def _python():
    """The command of a Python that the packages exist for; the project itself also runs on older ones."""
    found = [[sys.executable]] if "%d.%d" % sys.version_info[:2] in PYTHONS and not programs.FROZEN else []
    found += [["py", "-" + version] for version in PYTHONS] if os.name == "nt" else [["python" + version] for version in PYTHONS]
    for command in found:
        try:
            if not subprocess.run(command + ["-c", "import tkinter, venv"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode:
                return command
        except OSError:
            continue
    raise EstimateError("the price models need Python %s beside this one: install it from python.org" % " or ".join(PYTHONS))


def wanted(release, league):
    """[(name on disk, address, sha256)] of the model files of this league in the answer of GitHub."""
    start = re.sub(r"[^a-z0-9]+", "-", league.lower()).strip("-") + "__super_models__"
    files = [(a["name"][len(start):], a["browser_download_url"], (a.get("digest") or "").replace("sha256:", "")) for a in release["assets"]
             if a["name"].startswith(start) and re.search(r"(_xgb_model\.pkl|_xgb_model\.pricing\.json|category_segment_stats\.json)$", a["name"])]
    if not any(name.endswith(".pkl") for name, _, _ in files):
        raise EstimateError("StashSage has no price models for the league %s yet" % league)
    return files


def install(league, say):
    """say(words, done, total)"""
    os.makedirs(HOME, exist_ok=True)
    say("looking for the models of " + league, 0, 0)
    release = json.loads(_download(RELEASE))
    files = wanted(release, league)
    kept = ready(league)
    if os.path.exists(READY):
        os.remove(READY)  # half an update must not be used
    if not kept:
        python = _python()
        say("getting the code that reads items", 0, 0)
        shutil.rmtree(SOURCE, ignore_errors=True)
        with zipfile.ZipFile(io.BytesIO(_download(CODE))) as packed:
            for entry in packed.infolist():
                path = entry.filename.split("/")[1:]
                if path[:1] == ["poe2trade"] and path[-1].endswith((".py", ".json")) and entry.file_size < 1e6 and ".." not in path:
                    os.makedirs(os.path.join(SOURCE, *path[:-1]), exist_ok=True)
                    with open(os.path.join(SOURCE, *path), "wb") as f:
                        f.write(packed.read(entry))
        say("setting up its Python packages, a few minutes", 0, 0)
        for command in (python + ["-m", "venv", "--clear", ENV], [program(), "-m", "pip", "install", "-q", "--disable-pip-version-check"] + PACKAGES):
            done = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
            if done.returncode:
                raise EstimateError((done.stdout.decode("utf-8", "replace").strip().splitlines() or ["no message"])[-1])
    fresh = MODELS + ".new"
    shutil.rmtree(fresh, ignore_errors=True)
    os.makedirs(fresh)
    for number, (name, address, digest) in enumerate(files):
        say("getting the price models", number, len(files))
        old = os.path.join(MODELS, name)
        data = b""
        if os.path.exists(old):
            with open(old, "rb") as f:
                data = f.read()
        if not digest or hashlib.sha256(data).hexdigest() != digest:
            data = _download(address)
        if not digest or hashlib.sha256(data).hexdigest() != digest:
            raise EstimateError("%s arrived damaged" % name)
        with open(os.path.join(fresh, os.path.basename(name)), "wb") as f:
            f.write(data)
    shutil.rmtree(MODELS, ignore_errors=True)
    os.rename(fresh, MODELS)
    say("trying them", 0, 0)
    tried = ask(["Item Class: Rings\nRarity: Rare\nTry Loop\nRuby Ring\n--------\nItem Level: 80\n--------\n+100 to maximum Life\n+30% to Cold Resistance"])
    if tried[0] is None:
        raise EstimateError("the models cannot price a plain ring: this version does not fit")
    with open(READY, "w", encoding="utf-8") as f:
        json.dump({"league": league, "commit": COMMIT, "release": release["tag_name"], "time": time.time()}, f)
    return "Price models of StashSage %s for %s are ready: pricing starts with the items that look valuable." % (release["tag_name"], league)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("file", nargs="?")
    parser.add_argument("--install", action="store_true")
    parser.add_argument("--progress", action="store_true", help="for the app")
    args = parser.parse_args()
    if not args.install and not args.file:
        parser.error("give a file with items, or --install")

    def say(words, done, total):
        print("PROGRESS " + json.dumps({"phase": words, "done": done, "total": total}) if args.progress else words, flush=True)

    def work():
        if args.install:
            return install(config.LEAGUE, say)
        texts = read_items(args.file)
        if not ready(config.LEAGUE):
            raise EstimateError("no price models for %s: run with --install first" % config.LEAGUE)
        return "\n".join("%8s  %s" % ("-" if price is None else "%.0f" % price, " ".join(text.split("\n")[2:4])) for text, price in zip(texts, ask(texts)))

    cli.run(work)


if __name__ == "__main__":
    main()
