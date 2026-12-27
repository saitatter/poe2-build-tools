"""Settings shared by all scripts, read from config.json in the project folder. Change the league or character there."""
import json, os

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
BUILDS = os.path.join(os.path.expanduser("~"), "Documents", "Path of Building (PoE2)", "Builds")

_path = os.path.join(ROOT, "config.json")
if not os.path.exists(_path):
    raise SystemExit("config.json is missing: copy config.example.json to config.json and fill it in")
with open(_path, encoding="utf-8-sig") as _file:
    _values = json.load(_file)

LEAGUE = _values["league"]
CHARACTER = _values["character"]
BUILD = _values["build"]
PLANNER = _values["planner"]
GUIDE_BUILD = _values["guide_build"]
SKILLS = _values["skills"]                # damage is averaged over these
DISABLED = _values["disabled_skills"]     # comma separated; PoB counts Barrage as if it were always active
BUDGETS = _values["budgets"]              # exalted
TRADE_LOGIN = _values.get("trade_login", False)  # true: trade searches use the login made in PoB
EHP_WEIGHT = _values["ehp_weight"]        # 0.5: 2% effective hit pool is worth 1% damage
