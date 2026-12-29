"""Settings shared by all scripts, read from config.json in the project folder. Change the league or character there."""
import json, os, shutil, time

from poe2.core import program

ROOT = program.home()
BUILDS = os.path.join(os.path.expanduser("~"), "Documents", "Path of Building (PoE2)", "Builds")


class ConfigError(ValueError):
    """config.json cannot be used as it is."""


def read(path):
    try:
        with open(path, encoding="utf-8-sig") as f:
            values = json.load(f)
    except (OSError, ValueError) as error:
        raise ConfigError("%s cannot be read: %s. Correct it, or delete it to start with the usual settings." % (path, error)) from error
    if not isinstance(values, dict):
        raise ConfigError("%s has to hold settings between { and }. Correct it, or delete it to start with the usual settings." % path)
    return values


def write(path, values):
    """At once or not at all; Windows refuses for a moment while another program reads the file."""
    temp = "%s.%d.tmp" % (path, os.getpid())
    with open(temp, "w", encoding="utf-8") as f:
        json.dump(values, f, indent=2, ensure_ascii=False)
        f.write("\n")
    for attempt in range(40):
        try:
            return os.replace(temp, path)
        except PermissionError:
            if attempt == 39:
                os.remove(temp)
                raise
            time.sleep(0.05)


_path, _example = os.path.join(ROOT, "config.json"), os.path.join(program.FILES, "config.example.json")
if not os.path.exists(_path):
    os.makedirs(ROOT, exist_ok=True)  # the first start: the Settings page of the app fills it in, or an editor
    shutil.copyfile(_example, _path)
os.makedirs(os.path.join(ROOT, "data"), exist_ok=True)
_values = dict(read(_example), **read(_path))  # a setting that is missing, as after an update, has its usual value

LEAGUE = _values["league"]
CHARACTER = _values["character"]
BUILD = _values["build"]
PLANNER = _values["planner"]
GUIDE_BUILD = _values["guide_build"]
SKILLS = _values["skills"]                # damage is averaged over these
DISABLED = _values["disabled_skills"]     # comma separated; PoB counts Barrage as if it were always active
BUDGETS = _values["budgets"]              # exalted
POB_DIR = _values.get("pob_dir") or ""     # empty: the folder that the installer of PoB uses
TRADE_LOGIN = _values.get("trade_login", False)  # true: trade searches use the login made in PoB
EHP_WEIGHT = _values["ehp_weight"]        # 0.5: 2% effective hit pool is worth 1% damage
