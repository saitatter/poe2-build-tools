"""Offline tests of the guide converter (build_to_pob.py) and of searches with a login (trade_login.py): small made-up data of Path of
Building and of the planner, and an engine that sends nothing. Usage: python tests/test_convert.py"""
import contextlib, json, os, sys, tempfile
import xml.etree.ElementTree as ET

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from poe2.character import build_to_pob as converter
from poe2.core.pob_engine import PobError
from poe2.trade import site, trade_login
from poe2.trade.market import Market, MarketError, RateLimited

failures = []


def check(label, condition):
    print(("PASS " if condition else "FAIL ") + label)
    if not condition:
        failures.append(label)


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


TREE = """return {
\tnodes={
\t\t[11]={
\t\t\tname="Attribute",
\t\t\tstringId="attributes1"
\t\t},
\t\t[12]={
\t\t\tname="Point Blank",
\t\t\tisMultipleChoiceVariant=true,
\t\t\toptions={ { effectId=501 }, { effectId=502 } },
\t\t\tstringId="choice1"
\t\t},
\t\t[13]={
\t\t\tname="Sharp",
\t\t\tstringId="notable1"
\t\t}
\t}
}
"""
GEMS = """return {
\t["Metadata/Items/Gems/SkillGemArrow"] = {
\t\tname = "Lightning Arrow",
\t\tgameId = "Metadata/Items/Gem/SkillGemArrow",
\t\tvariantId = "Arrow",
\t\tgrantedEffectId = "ArrowPlayer",
\t},
\t["Metadata/Items/Gems/SupportGemMore"] = {
\t\tname = "More",
\t\tgameId = "Metadata/Items/Gems/SupportGemMore",
\t\tvariantId = "MoreSupport",
\t\tgrantedEffectId = "SupportMorePlayer",
\t},
}
"""
GUIDE = {"ascendancy": "Ranger1",
         "passives": [{"id": "attributes1"}, {"id": "choice1", "weapon_set": 2}, {"id": "notable1", "weapon_set": 1}, {"id": "gone"}],
         "skills": [{"id": "Metadata/Items/Gems/SkillGemArrow", "support_skills": ["Metadata/Items/Gem/SupportGemMore", "Metadata/Items/Gems/New"]}],
         "inventory_slots": [{"inventory_id": "Ring1", "additional_text": "<b>{Life}</b> first"}, {"inventory_id": "Flask1"}]}
VARIANT = {"attributes": {"11": 1, "12": 1}, "jewels": {"900": 5, "901": 5, "902": 6}, "history": []}
PLANNER = {"data": json.dumps({
    "profiles": [{"name": name, "passives": {"variants": [VARIANT]}} for name in ("Early", "Hybrid Endgame")],
    "items": {"5": {"base": "x/JewelDex", "rarity": "rare", "stats": {"explicit": {"attack_speed_+%": 4}}},
              "6": {"base": "x/JewelDex", "rarity": "rare", "stats": {"explicit": {"new_stat": 4}}}}})}
RING = "Item Class: Rings\nRarity: Rare\nDire Loop\nRuby Ring\n--------\n{ Implicit Modifier }\n+25(20-30)% to Fire Resistance\n--------\n+80 to maximum Life"

with tempfile.TemporaryDirectory() as folder:
    at = lambda *names: os.path.join(folder, *names)
    write(at("pob", "TreeData", converter.TREE_VERSION, "tree.lua"), TREE)
    write(at("pob", "Data", "Gems.lua"), GEMS)
    write(at("planner.json"), json.dumps(PLANNER))
    write(at("gear.txt"), "===== ring1 =====\n" + RING + "\n")
    for title in ("Hybrid Endgame", "Early"):
        write(at("builds", "Guide - %s.build" % title), json.dumps(GUIDE))
    kept_pob, converter.POB, kept_args = converter.POB, at("pob"), sys.argv

    def convert():
        sys.argv = ["build_to_pob", "--builds", at("builds"), "--gear", at("gear.txt"), "--out", at("out.xml"), "--planner", at("planner.json")]
        with open(at("said.txt"), "w", encoding="utf-8") as f, contextlib.redirect_stdout(f):
            converter.main()
        with open(at("said.txt"), encoding="utf-8") as f:
            return ET.parse(at("out.xml")).getroot(), f.read()

    root, said = convert()
    specs, second = root.findall("Tree/Spec"), root.find("Tree/Spec[2]")
    check("each file is a tree, a skill set and an item set of the same name, in the order of the guide",
          [[e.get("title") for e in root.findall(path)] for path in ("Tree/Spec", "Skills/SkillSet", "Items/ItemSet")] == [["Early", "Hybrid Endgame"]] * 3)
    check("the later stage is the open one", {root.find("Tree").get("activeSpec"), root.find("Items").get("activeItemSet")} == {"2"})
    check("the quest rewards are allocated too", second.get("nodes").split(",") == ["11", "12", "13"] + list(map(str, converter.QUEST_NODES)))
    check("attribute and other choices are those of the planner", second.find("Overrides/AttributeOverride").attrib == {"strNodes": "", "dexNodes": "11", "intNodes": ""}
          and second.find("Overrides/VariantOverride").attrib == {"nodeId": "12", "effectId": "502"})
    check("passives of a weapon set stay in it", (second.find("WeaponSet1").get("nodes"), second.find("WeaponSet2").get("nodes")) == ("13", "12"))
    gems = [(g.get("nameSpec"), g.get("level"), g.get("skillId")) for g in root.findall("Skills/SkillSet[1]/Skill/Gem")]
    check("gems are found under both spellings of their folder", gems == [("Lightning Arrow", "18", "ArrowPlayer"), ("More", "1", "SupportMorePlayer")])
    items = {e.get("id"): e.text.strip() for e in root.findall("Items/Item")}
    check("a jewel used in several sockets is one item", sorted(items) == ["1", "2"] and "4% increased Attack Speed" in items["2"]
          and all([s.get("itemId") for s in spec.findall("Sockets/Socket")] == ["2", "2"] for spec in specs))
    ring = root.find("Items/ItemSet[1]/Slot[@name='Ring 1']")
    check("the worn items are in every set, with the notes of the guide", ring.get("itemId") == "1" and ring.get("note") == "Life first")
    check("rolls and implicits are written as PoB reads them", "+25% to Fire Resistance (implicit)" in items["1"] and "{" not in items["1"])
    check("what cannot be translated is named", "Unresolved: 6" in said and all(w in said for w in ("passive gone", "jewel 6", "gem Metadata/Items/Gems/New")))
    write(at("builds", "Guide - Unknown.build"), json.dumps(GUIDE))
    try:
        convert()
        stopped = ""
    except SystemExit as error:
        stopped = str(error)
    check("a stage the planner does not have is named, with those it has", "Unknown" in stopped and "Hybrid Endgame" in stopped)
    converter.POB, sys.argv = kept_pob, kept_args

    # searches with the login of Path of Building
    class Engine:
        reply, status, error, seen = b'{"result": []}', 200, None, None

        def run(self, script, xml, args):
            self.seen = script, xml, args
            if self.error:
                raise PobError(self.error)
            with open(args["out"], "wb") as f:
                f.write(self.reply)
            return "status\t%d\nheader\tx-rate-limit-rules\tAccount\nheader\tX-Rate-Limit-Account\t3:5:60\nheader\tX-Rate-Limit-Account-State\t1:5:0\nheader\tRetry-After\t90\n" % self.status

    @contextlib.contextmanager
    def login():
        yield {"settings": "S", "newsettings": "N", "norefresh": "1"}

    for name in ("RATE", "LOG", "SITE"):
        setattr(site, name, at("database", name))
    site.GAP = {}  # nothing is sent, so nothing has to wait
    kept_login, trade_login.login, engine = trade_login.login, login, Engine()
    market = Market("Test")
    market.login, market.patience = trade_login.Login(engine, b"build"), 0
    url = site.TRADE + "/search/poe2/Test"
    check("the answer of Path of Building is that of the site", market.get(url, {"query": 1}, policy="search") == {"result": []})
    script, xml, args = engine.seen
    check("the request goes out with the login and the query", script == "trade.lua" and xml == b"build" and args["url"] == url
          and json.loads(args["body"]) == {"query": 1} and args["settings"] == "S" and args["norefresh"] == "1")
    check("nothing of it is left on the disk", not os.path.exists(args["out"]))
    check("its limits are learned, however the names are written", market.rules["search"] == [(3, 5)])
    market.history = {}
    engine.status, engine.reply = 400, b'{"error": "bad query"}'
    try:
        market.get(url, {}, policy="fetch")
        said = ""
    except MarketError as error:
        said = str(error)
    check("a refusal says why", "HTTP 400" in said and "bad query" in said)
    engine.status, market.history = 200, {}
    engine.error = "the PoB login expired: open PoB"
    try:
        market.login.send(url)
        said = ""
    except MarketError as error:
        said = str(error)
    check("an expired login is said", said == "PoB login: the PoB login expired: open PoB")
    engine.error, engine.status = None, 429
    market.history = {}
    try:
        market.get(url, {}, policy="search")
        wait = 0
    except RateLimited as error:
        wait = error.wait
    check("a rate limit of the account stops everything for as long as it says", wait == 90 and Market("Test").blocked > 0)
    trade_login.login = kept_login

print("%d failure(s)" % len(failures))
sys.exit(1 if failures else 0)
