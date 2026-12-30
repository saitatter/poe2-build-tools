"""Path of Building (PoE2)'s calculation engine, headless and reusable.

The installed PoB and its lua51.dll are loaded once; each run() reloads the build from XML, so calls do not
affect each other. Nothing is written to the PoB or user folders (settings go to a temporary folder) and no
update check or network call is made (except by sync.lua and trade.lua,
which downloads the character on request). The process changes its working directory to the PoB folder.
"""
import base64, contextlib, ctypes, glob, hashlib, os, re, tempfile, time, zlib

from poe2.core import config

LUA = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "lua")

# POB_DIR can point to another copy of PoB (e.g. a temporary copy with a pending update applied)
INSTALL = os.environ.get("POB_DIR") or config.POB_DIR or os.path.join(os.environ.get("APPDATA", ""), "Path of Building Community (PoE2)")

BOOTSTRAP = r'''
-- PoB is too large for LuaJIT's usual limits: the compiled code was thrown away and made again all the time, which is
-- slower than no compiler at all. With room for all of it a calculation takes a third of the time.
if jit then pcall(require("jit.opt").start, "maxtrace=8000", "maxmcode=40960", "sizemcode=256") end
arg = {}
print = function() end
io.write = function() end
local callbacks, mainObject = {}, nil
function SetCallback(n, f) callbacks[n] = f end
function GetCallback(n) return callbacks[n] end
function SetMainObject(o) mainObject = o end
local function runCallback(n, ...)
  if callbacks[n] then return callbacks[n](...) end
  if mainObject and mainObject[n] then return mainObject[n](mainObject, ...) end
end
local image = {}; image.__index = image
function NewImageHandle() return setmetatable({}, image) end
function image:Load() self.valid = true end
function image:Unload() self.valid = false end
function image:IsValid() return self.valid end
function image:SetLoadingPriority() end
function image:ImageSize() return 1, 1 end
local noop = function() end
for _, n in ipairs({"RenderInit","SetClearColor","SetDrawColor","SetDrawLayer","SetViewport","DrawImage",
  "DrawImageQuad","DrawString","SetWindowTitle","SetCursorPos","ShowCursor","Copy","Paste","MakeDir",
  "RemoveDir","SetWorkDir","LaunchSubScript","AbortSubScript","ConPrintf","ConPrintTable","ConExecute",
  "ConClear","SpawnProcess","OpenURL","SetProfiling","Restart","Exit","TakeScreenshot","NewFileSearch"}) do
  _G[n] = noop
end
function GetScreenSize() return 1920, 1080 end
function GetVirtualScreenSize() return 1920, 1080 end
function GetScreenScale() return 1 end
function GetDrawColor() return 1, 1, 1, 1 end
function DrawStringWidth() return 1 end
function DrawStringCursorIndex() return 0 end
function StripEscapes(t) return (t:gsub("%^%d", ""):gsub("%^x%x%x%x%x%x%x", "")) end
function GetAsyncCount() return 0 end
function GetCursorPos() return 0, 0 end
function IsKeyDown() return false end
function Deflate() return "" end
function Inflate() return "" end
function GetTime() return 0 end
function GetScriptPath() return "." end
function GetRuntimePath() return "" end
function GetUserPath() return SCRATCH end
function GetWorkDir() return "" end
function IsSubScriptRunning() return false end
local function path(n) if not n:match("%.lua$") then n = n .. ".lua" end return n end
function LoadModule(n, ...) return assert(loadfile(path(n)))(...) end
function PCall(f, ...)
  local r = { pcall(f, ...) }
  if r[1] then return nil, unpack(r, 2) end
  return r[2]
end
function PLoadModule(n, ...)
  local f, err = loadfile(path(n))
  if not f then return err end
  return PCall(f, ...)
end
local realRequire = require
REAL_REQUIRE = require  -- login.lua needs lcurl for PoB's own download code
function require(n) if n == "lcurl.safe" then return nil end return realRequire(n) end
package.path = "lua/?.lua;lua/?/init.lua;" .. package.path
package.cpath = "./?.dll;" .. package.cpath

local errors = {}
APP_NAME = "Path of Building (PoE2)"
launch = { devMode = false, installedMode = true, versionNumber = "headless", versionBranch = "master",
  versionPlatform = "win32", lastUpdateCheck = 0, subScripts = {}, startTime = 0 }
function launch:ShowErrMsg(fmt, ...) errors[#errors + 1] = string.format(fmt, ...) end
function launch:DownloadPage() end
function launch:CheckForUpdate() end
function launch:OnFrame() local e = PCall(self.main.OnFrame, self.main) if e then errors[#errors + 1] = e end end
SetMainObject(launch)

local err
err, launch.main = PLoadModule("Modules/Main")
assert(not err and launch.main, err)
err = PCall(launch.main.Init, launch.main)
assert(not err, err)
runCallback("OnFrame")

-- The Thaumic Draw lets the buffs of Archmage and Mana Tempest work on attacks too. PoB shows the line and leaves it out, so the
-- quiver looked bad: each modifier of these buffs gets a second copy for attacks, which counts only while the line is worn. What Archmage adds
-- to the mana cost comes with it, also for Bow Shot: its own cost is 0, which is still a cost.
for _, buff in ipairs({ { "Archmage", "archmage_all_damage_%_to_gain_as_lightning_to_grant_to_non_channelling_spells_per_100_max_mana",
      "archmage_max_mana_permyriad_to_add_to_non_channelled_spell_mana_cost" },
    { "ManaTempest", "non_skill_base_all_damage_%_to_gain_as_lightning_with_spells_from_buff" } }) do
  local skill = buff[1]
  local effect, name = data.skills[skill .. "Player"], skill == "ManaTempest" and "Mana Tempest" or skill
  local line, flag = "Benefits granted by " .. name .. " also apply to Attacks", skill .. "OnAttacks"
  local known = modLib.parseModCache[line]
  local set = effect and effect.statSets[1]
  if set and set.statMap[buff[2]] and not (known and known[1]) then  -- a PoB that learns the line itself is left alone
    for n = 2, #buff do
      local map = set.statMap[buff[n]]
      local both = copyTable(map or {})
      for _, old in ipairs(map or {}) do
        local extra = copyTable(old)
        if extra.flags == ModFlag.Spell then extra.flags = ModFlag.Attack end
        for _, tag in ipairs(extra) do if tag.skillType == SkillType.Spell then tag.skillType = SkillType.Attack end end
        extra[#extra + 1] = { type = "Condition", var = flag }
        both[#both + 1] = extra
      end
      set.statMap[buff[n]] = both
    end
    modLib.parseModCache[line] = { { modLib.createMod("Condition:" .. flag, "FLAG", true, "") }, nil }
  end
end

local lines = {}
function out(...)
  local t = {}
  for i = 1, select("#", ...) do t[#t + 1] = tostring((select(i, ...))) end
  lines[#lines + 1] = table.concat(t, " ")
end
-- skills an item brings that reserve Spirit; a new item switches them on by itself, also when there is no Spirit left for them
local function granted()
  local found = {}
  for _, group in ipairs(build.skillsTab.socketGroupList) do
    local first = group.gemList[1]
    local effect = first and first.gemData and first.gemData.grantedEffect
    if group.enabled ~= false and (group.source or ""):match("^Item:") and effect and effect.skillTypes and effect.skillTypes[SkillType.HasReservation] then
      found[#found + 1] = group
    end
  end
  return found
end
-- The import also lists the skill of an item as a gem of its own, with the level written on the item: it would count twice.
function dropCopies()
  local list = build.skillsTab.socketGroupList
  for _, slot in pairs(build.itemsTab.slots) do
    local item = build.itemsTab.items[slot.selItemId]
    for _, grant in ipairs(item and item.grantedSkills or {}) do
      local own
      for _, group in ipairs(list) do
        if (group.source or ""):match("^Item:") and group.gemList[1] and group.gemList[1].skillId == grant.skillId then own = group end
      end
      for n = own and #list or 0, 1, -1 do
        local first = list[n].gemList[1]
        if not list[n].source and first and first.skillId == grant.skillId and first.level == grant.level then
          for i = 2, #list[n].gemList do own.gemList[#own.gemList + 1] = list[n].gemList[i] end
          table.remove(list, n)
          if n < build.mainSocketGroup then build.mainSocketGroup = build.mainSocketGroup - 1 end
          build.skillsTab:ProcessSocketGroup(own)
        end
      end
    end
  end
end
-- only PoB's main pass adds and removes the skills that items grant, so it runs when a change of items changed them
local grants
local function grantedNow()
  local found = {}
  for name, slot in pairs(build.itemsTab.slots) do
    local item = build.itemsTab.items[slot.selItemId]
    for _, grant in ipairs(item and item.grantedSkills or {}) do found[#found + 1] = name .. item.id .. grant.skillId end
  end
  table.sort(found)
  return table.concat(found, ",")
end
-- what the Spirit is not enough for stays off, and stats says so
local function settle()
  leftOff = {}
  dropCopies()
  local o = recalc()
  grants = grantedNow()
  if (o.SpiritUnreserved or 0) >= 0 then return end
  for _, group in ipairs(granted()) do
    group.enabled = false
    leftOff[#leftOff + 1] = group.gemList[1].nameSpec
  end
  if #leftOff > 0 then recalc() end
end
function recalc() build.buildFlag = false; build.calcsTab:BuildOutput(); return build.calcsTab.mainOutput end
-- the numbers of recalc() at a fifth of the time: one pass for the main skill, without the breakdowns of the Calcs tab and
-- the other skills. Charms and weapon sets are settled as in BuildOutput. Returns the output and the environment; mainOutput and
-- mainEnv stay those of the last recalc().
local function quickPass()
  local calcs = build.calcsTab.calcs
  local function pass()
    local env = calcs.initEnv(build, "CALCULATOR")
    env.triggerSourceCache = {}
    calcs.perform(env)
    return env
  end
  for _, node in pairs(build.spec.nodes) do node.finalModList = node.modList end
  local env = pass()
  local charms = build.itemsTab:ReconcileCharmSlots(env.player.output.CharmLimit)
  if build.skillsTab:ReconcileSocketGroupWeaponSets(env) or charms then
    wipeGlobalCache()
    env = pass()
    build.skillsTab:CacheSocketGroupWeaponSetValidity(env)
  end
  return env.player.output, env
end
function quick()
  local now = grantedNow()
  if now ~= grants then
    build.calcsTab.calcs.initEnv(build, "MAIN")
    grants = now
  end
  local o, env = quickPass()
  local off = (o.SpiritUnreserved or 0) < 0 and granted() or {}
  if #off > 0 then
    for _, group in ipairs(off) do group.enabled = false end
    o, env = quickPass()
    for _, group in ipairs(off) do group.enabled = true end
  end
  return o, env
end
-- a function that calculates the build with a change ({ addNodes, removeNodes... }) without applying it
function calculator()
  local calc = build.calcsTab:GetMiscCalculator()
  return function(change) return (calc(change)) end
end

-- shared by the tool scripts: ARGS.loadout (tree/skill/item set title), ARGS.off (skills to disable,
-- comma separated), ARGS.skill (main skill), ARGS.boss (None, Boss, Pinnacle), ARGS.conditions (Configuration
-- options to switch on, comma separated, e.g. conditionEnemyShocked), ARGS.mods (custom modifiers, one per line)
function prepare()
  if ARGS.loadout then
    local found
    for i, spec in ipairs(build.treeTab.specList) do
      if spec.title == ARGS.loadout then
        build.treeTab:SetActiveSpec(i)
        build.itemsTab:SetActiveItemSet(build.itemsTab.itemSetOrderList[i])
        build.skillsTab:SetActiveSkillSet(build.skillsTab.skillSetOrderList[i])
        found = true
      end
    end
    assert(found, "loadout not found: " .. ARGS.loadout)
  end
  local config = build.configTab
  if ARGS.boss then config.input.enemyIsBoss = ARGS.boss end
  for name in (ARGS.conditions or ""):gmatch("[^,%s]+") do
    assert(config.varControls[name], "PoB has no configuration option called " .. name)
    config.input[name] = true
  end
  if ARGS.mods then
    local set = config.configSets and config.configSets[config.activeConfigSetId]
    if set and set.customModsList then
      table.insert(set.customModsList, { title = "Added", enabled = true, text = ARGS.mods })
    else
      config.input.customMods = (config.input.customMods or "") .. "\n" .. ARGS.mods
    end
  end
  if ARGS.boss or ARGS.conditions or ARGS.mods then config:BuildModList() end
  gemNeeds = { Str = 0, Dex = 0, Int = 0 }
  if ARGS.off then
    -- a skill that is only left out of the numbers still has to be usable, so its requirements stay
    build.buildFlag = true
    recalc()
    for _, need in ipairs(build.calcsTab.mainEnv.requirementsTableGems or {}) do
      for a, most in pairs(gemNeeds) do gemNeeds[a] = math.max(most, tonumber(need[a]) or 0) end
    end
  end
  local off = {}
  for name in (ARGS.off or ""):gmatch("[^,]+") do off[name] = true end
  local group, index
  for i, g in ipairs(build.skillsTab.socketGroupList) do
    local first = g.gemList[1]
    if first and off[first.nameSpec] then g.enabled = false end
    if first and first.nameSpec == ARGS.skill then group, index = g, i end
  end
  if ARGS.skill then
    assert(group, "skill not found in this build: " .. ARGS.skill)
    build.mainSocketGroup = index
  end
  index = index or build.mainSocketGroup
  return group or build.skillsTab.socketGroupList[index], index
end

-- equipment slots plus the jewel sockets allocated on the tree
function itemSlots()
  local names = { "Weapon 1", "Weapon 2", "Helmet", "Body Armour", "Gloves", "Boots", "Amulet", "Ring 1", "Ring 2", "Belt" }
  local sockets = {}
  for id in pairs(build.itemsTab.sockets) do if build.spec.allocNodes[id] then sockets[#sockets + 1] = id end end
  table.sort(sockets)
  for _, id in ipairs(sockets) do names[#names + 1] = build.itemsTab.sockets[id].slotName end
  return names
end

-- a Lua file beside the script that several scripts use, as a function
function shared(name) return assert(loadfile(SCRIPT:match("^(.*/)") .. name)) end

-- texts written by text_file() in measure.py
function readItems(path)
  local file, texts = assert(io.open(path, "rb")), {}
  for text in file:read("*a"):gmatch("[^\30]+") do texts[#texts + 1] = text end
  file:close()
  return texts
end

-- an item the way it would be worn: at least 20% quality (weapons, armour) and the augments of ARGS.runes in its sockets
function finish(item)
  if (item.base.weapon or item.base.armour) and not item.corrupted then item.quality = math.max(item.quality or 0, 20) end
  local place = 0
  for name in (ARGS.runes or ""):gmatch("[^,]+") do
    name = name:match("^%s*(.-)%s*$")
    assert(data.itemMods.Runes[name], "PoB knows no augment called " .. name)
    place = place + 1
    if place <= (item.itemSocketCount or 0) then item.runes[place] = name end
  end
  if place > 0 then item:UpdateRunes() end
  item:BuildAndParseRaw()
end

-- what a rune, soul core or idol does in this item: its lines, the level it needs and whether only one can be worn. No lines: it does not fit
function augmentEffect(item, rune)
  local base, specific = item:GetSocketedAugmentTypes()
  local lines, level, limited = {}, 0, false
  for _, kind in ipairs(base == specific and { base } or { base, specific }) do
    for _, line in ipairs(rune and rune[kind] or {}) do lines[#lines + 1] = line end
    if rune and rune[kind] then level, limited = math.max(level, rune[kind].levelReq or 0), limited or rune[kind].limit end
  end
  return lines, level, limited
end

-- in the order of PoB's own list, which an item stores by number
CATALYSTS = { "Flesh", "Neural", "Carapace", "Uul-Netol's", "Xoph's", "Tul's", "Esh's", "Chayula's", "Reaver", "Sibilant", "Skittering",
  "Adaptive", "Necrotic" }

-- a copy of the item on the base runeforging makes of it, with the same modifiers and augments, or nil
function runeforged(item, id)
  local base = data.itemBases[id]
  if not base then return end
  local lines = {}
  for line in item:BuildRaw():gmatch("[^\n]+") do lines[#lines + 1] = line == item.baseName and base.name or line end
  local ok, new = pcall(function() return new("Item"):Item(table.concat(lines, "\n")) end)
  if not ok or not new.base or new.base.name ~= base.name then return end
  build.itemsTab:AddItem(new, true)
  return new
end

-- modifiers of an item that PoB shows but does not calculate
function unreadLines(item)
  local found = {}
  for _, key in ipairs({ "enchantModLines", "runeModLines", "implicitModLines", "explicitModLines" }) do
    for _, line in ipairs(item[key] or {}) do
      if line.extra and not line.line:match("^Bonded:") then found[#found + 1] = line.line end
    end
  end
  return found
end

local function gemStats(effect, use)
  for _, set in ipairs(effect.statSets or {}) do
    for _, stat in ipairs(set.constantStats or {}) do use(stat[1], set.statMap and set.statMap[stat[1]], stat[2]) end
    for _, stat in ipairs(set.stats or {}) do use(stat, set.statMap and set.statMap[stat]) end
  end
end

-- the text of a gem, on one line
function gemText(effect)
  local text = effect.description or (effect.statSets and effect.statSets[1] and effect.statSets[1].description) or ""
  return (text:gsub("%s+", " "))
end

-- effects of a gem that PoB has no calculation for, by their internal names
function unmappedStats(effect)
  local found = {}
  gemStats(effect, function(stat, map)
    if not map and not stat:match("display") and not stat:match("^base_deal_no") and not stat:match("^is_")
        and not stat:match("^can_perform") then
      found[#found + 1] = stat
    end
  end)
  return found
end

-- supports of one skill that stop each other from working: one forbids an ailment, another is about inflicting it
function supportConflicts(group)
  local blocks, needs, found = {}, {}, {}
  for _, gem in ipairs(group.gemList) do
    local effect = gem.enabled ~= false and gem.gemData and gem.gemData.grantedEffect
    if effect and effect.support then
      gemStats(effect, function(_, map)
        for _, part in ipairs(map or {}) do
          local name = part.name or ""
          local ailment = name:match("^Cannot(%a+)$")
          if ailment then blocks[ailment] = gem.nameSpec end
          ailment = name:match("Can(%a+)$") or name:match("^Enemy(%a+)Chance$") or name:match("^Enemy(%a+)Magnitude$")
          if ailment and not name:match("Cannot") then needs[#needs + 1] = { ailment, gem.nameSpec } end
        end
      end)
    end
  end
  for _, need in ipairs(needs) do
    local by = blocks[need[1]]
    if by and by ~= need[2] then
      found[#found + 1] = string.format("%s stops %s from inflicting %s", by, need[2], need[1])
    end
  end
  return found
end

gemNeeds = { Str = 0, Dex = 0, Int = 0 }
-- skills that cannot be used from the back of a Rhoa: the gem allows "Bow, thrown Spear, and Mark Skills" only
function notWhileMounted()
  local mounted, found = false, {}
  for _, group in ipairs(build.skillsTab.socketGroupList) do
    local gem = group.enabled ~= false and group.gemList[1]
    local effect = gem and gem.gemData and gem.gemData.grantedEffect
    local types = effect and effect.skillTypes
    if types then
      mounted = mounted or effect.name == "Rhoa Mount"
      local weapons, only = effect.weaponTypes or {}, true
      for weapon in pairs(weapons) do only = only and (weapon == "Bow" or weapon == "Spear") end
      local rides = types[SkillType.Bow] or types[SkillType.Mark] or types[SkillType.Persistent] or types[SkillType.HasReservation]
      if not rides and not effect.fromTree and next(weapons) and not only then found[#found + 1] = effect.name end
    end
  end
  return mounted and found or {}
end

-- {skill: Runic Ward per use, supports included}
function wardCosts()
  local found, main = {}, build.mainSocketGroup
  for index, group in ipairs(build.skillsTab.socketGroupList) do
    local spends = false
    for _, gem in ipairs(group.enabled ~= false and group.gemList or {}) do
      local effect = gem.enabled ~= false and gem.gemData and gem.gemData.grantedEffect
      local level = effect and effect.levels and (effect.levels[gem.level] or effect.levels[1])
      spends = spends or (level and level.cost and level.cost.Ward ~= nil)
      if effect and effect.support then gemStats(effect, function(stat) spends = spends or stat:match("^base_ward_cost") ~= nil end) end
    end
    if spends then
      build.mainSocketGroup = index
      local cost = (quick()).WardCost or 0
      if cost > 0 then found[group.gemList[1].nameSpec] = cost end
    end
  end
  build.mainSocketGroup = main
  return found
end

function neededAttribute(o, a) return math.max(o["Req" .. a] or 0, gemNeeds[a]) end
function missingAttributes(o)
  local short = 0
  for _, a in ipairs({ "Str", "Dex", "Int" }) do short = short + math.max(0, neededAttribute(o, a) - (o[a] or 0)) end
  return short
end

-- the numbers of a passive comparison: DPS, effective hit pool, missing attribute points, free spirit
function passiveNumbers(o)
  return string.format("%.2f\t%.2f\t%d\t%d", o.TotalDPS or 0, o.TotalEHP or 0, missingAttributes(o), o.SpiritUnreserved or 0)
end

-- how many jewels are worn beyond their "Limited to": PoB counts them all, the game does not let them in
local limits
local function jewelLimit(item)
  if item.limit or item.rarity ~= "UNIQUE" then return item.limit end
  if not limits then
    limits = {}
    for _, list in pairs(data.uniques) do
      for _, text in pairs(type(list) == "table" and list or {}) do
        if type(text) == "string" then
          local name, most = text:match("^%s*([^\n]+)"), text:match("Limited to: (%d+)")
          if name and most then limits[name] = tonumber(most) end
        end
      end
    end
  end
  return limits[item.title or ""]
end
function overLimit()
  local seen, over = {}, 0
  for id, socket in pairs(build.itemsTab.sockets) do
    local item = build.spec.allocNodes[id] and build.itemsTab.items[socket.selItemId]
    local most = item and jewelLimit(item)
    if most then
      local name = item.title or item.name
      seen[name] = (seen[name] or 0) + 1
      if seen[name] > most then over = over + 1 end
    end
  end
  return over
end

-- the numbers every item comparison uses, tab separated (order: FIELDS in measure.py); o: the output of quick() or recalc(), if known
function buildNumbers(o)
  local charms = 0
  o = o or (quick())
  local short = missingAttributes(o)
  for n = 1, 3 do
    local slot = build.itemsTab.slots["Charm " .. n]
    if slot and slot.selItemId ~= 0 then charms = charms + 1 end
  end
  return string.format("%.2f\t%.2f\t%d\t%d\t%d\t%d\t%.0f\t%.0f\t%.0f\t%.1f\t%d\t%d\t%d\t%d\t%d\t%.0f\t%.0f\t%.1f\t%.1f\t%.0f\t%.0f\t%.0f\t%d", o.CombinedDPS or 0,
    o.TotalEHP or 0, o.FireResist or 0, o.ColdResist or 0, o.LightningResist or 0, o.ChaosResist or 0, short,
    o.SpiritUnreserved or 0, o.Life or 0, (o.EffectiveMovementSpeedMod or 1) * 100, o.CharmLimit or 0, charms,
    o.Str or 0, o.Dex or 0, o.Int or 0, o.Mana or 0, o.EnergyShield or 0,
    o.ManaPerSecondCost or 0, o.ManaRegenRecovery or 0, o.PhysicalMaximumHitTaken or 0, o.ChaosMaximumHitTaken or 0,
    math.min(o.FireMaximumHitTaken or 0, o.ColdMaximumHitTaken or 0, o.LightningMaximumHitTaken or 0), overLimit())
end

function __run()
  lines, errors = {}, {}
  gemNeeds = { Str = 0, Dex = 0, Int = 0 }
  launch.main:SetMode("BUILD", false, "headless", BUILD_XML)
  runCallback("OnFrame")
  runCallback("OnFrame")
  assert(#errors == 0, table.concat(errors, "\n"))
  build = launch.main.modes["BUILD"]
  assert(build and build.calcsTab and build.calcsTab.mainOutput, "build did not load")
  settle()
  assert(loadfile(SCRIPT))()
  assert(#errors == 0, table.concat(errors, "\n"))
  return table.concat(lines, "\n")
end
'''


DOWNLOAD = "https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/releases/latest"


def installed(folder=INSTALL):
    return os.path.isfile(os.path.join(folder, "lua51.dll"))


def need(folder=INSTALL):
    if not installed(folder):
        raise PobError("this needs Path of Building Community (PoE2), which is not in %s. Install it from %s, or name its folder in the Settings of the app "
                       "(\"pob_dir\" in config.json)" % (folder, DOWNLOAD))


class PobError(Exception):
    pass


# Scripts that only calculate: the same build, arguments and PoB give the same answer, so it is kept for a few days. Never add one
# that writes a file, reads the network or logs in.
PURE = {name + ".lua" for name in ("affinities", "augments", "bases", "campaign", "combos", "conditions", "corruption", "craft", "craft_measure", "gems", "instills", "item",
                                   "nodes", "notables", "pairs", "polish", "requirements", "set", "sockets", "spirit", "skills", "stats", "supports", "meta", "weak", "numbers", "finish", "together", "triage", "uniques", "upgrades", "worn")}
ANSWERS = os.path.join(config.ROOT, "data", "pob_cache")
KEPT = 3 * 24 * 3600


def answer_file(script, xml, args, install=INSTALL, folder=ANSWERS):
    """Where the answer of a calculation is kept. The name changes with anything that can change the answer."""
    digest = hashlib.sha1()

    def add(value):
        value = value if isinstance(value, bytes) else str(value).encode("utf-8")
        digest.update(b"%d:" % len(value) + value)
    manifest = os.path.join(install, "manifest.xml")
    add(os.stat(manifest).st_mtime_ns if os.path.exists(manifest) else 0)
    add(install)
    add(BOOTSTRAP)
    with open(os.path.join(LUA, script), "rb") as f:
        code = f.read()
    add(code)
    for name in re.findall(rb'shared\("(\w+\.lua)"\)', code):
        with open(os.path.join(LUA, name.decode()), "rb") as f:
            add(f.read())
    add(xml)
    for name, value in sorted(args.items()):
        add(name)
        if len(str(value)) < 260 and "\n" not in str(value) and os.path.isfile(str(value)):  # the items or steps to measure, in a temporary file
            with open(value, "rb") as f:
                value = f.read()
        add(value)
    return os.path.join(folder, digest.hexdigest() + ".txt")


def forget(folder=ANSWERS, age=KEPT):
    """Delete the answers that are too old to be of use."""
    for entry in os.scandir(folder) if os.path.isdir(folder) else ():
        try:
            if entry.name.endswith((".txt", ".tmp")) and time.time() - entry.stat().st_mtime > age:
                os.remove(entry.path)
        except OSError:
            pass  # another program has it open or was faster


SCRATCH = "pob_headless_"  # the user folder that PoB is told; nothing is written there


def tidy(folder=None, age=24 * 3600):
    """Remove the empty scratch folders of programs that ended: they leave without any tidying, because the Lua teardown can crash."""
    for path in glob.glob(os.path.join(glob.escape(folder or tempfile.gettempdir()), SCRATCH + "*")):
        with contextlib.suppress(OSError):  # not empty, or another program was faster
            if time.time() - os.path.getmtime(path) > age:
                os.rmdir(path)


def load_build(path):
    """XML bytes from a PoB .xml file or a text file holding a PoB build code."""
    with open(path, "rb") as f:
        data = f.read().strip()
    if data.startswith(b"<"):
        return data
    data = data.replace(b"-", b"+").replace(b"_", b"/")
    return zlib.decompress(base64.b64decode(data + b"=" * (-len(data) % 4)))


class Engine:
    GLOBALS = -10002

    def __init__(self, install=INSTALL):
        need(install)
        self.install = install
        forget()
        tidy()
        os.environ["PATH"] = install + os.pathsep + os.environ["PATH"]
        os.chdir(install)
        lua = self.lua = ctypes.CDLL(os.path.join(install, "lua51.dll"))
        lua.luaL_newstate.restype = ctypes.c_void_p
        self.state = ctypes.c_void_p(lua.luaL_newstate())
        lua.luaL_openlibs(self.state)
        lua.lua_pushlstring.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_size_t]
        lua.lua_setfield.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_char_p]
        lua.lua_createtable.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int]
        lua.lua_tolstring.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.POINTER(ctypes.c_size_t)]
        lua.lua_tolstring.restype = ctypes.c_void_p
        lua.lua_settop.argtypes = [ctypes.c_void_p, ctypes.c_int]
        lua.luaL_loadbuffer.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_size_t, ctypes.c_char_p]
        lua.lua_pcall.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int, ctypes.c_int]
        self._set("SCRATCH", tempfile.mkdtemp(prefix=SCRATCH).replace("\\", "/"))
        self._exec(BOOTSTRAP)

    def _push(self, value):
        raw = value if isinstance(value, bytes) else str(value).encode("utf-8")
        self.lua.lua_pushlstring(self.state, raw, len(raw))

    def _set(self, name, value):
        self._push(value)
        self.lua.lua_setfield(self.state, self.GLOBALS, name.encode())

    def _exec(self, code):
        lua, state = self.lua, self.state
        code = code.encode("utf-8")
        failed = lua.luaL_loadbuffer(state, code, len(code), b"=pob") or lua.lua_pcall(state, 0, 1, 0)
        size = ctypes.c_size_t()
        pointer = lua.lua_tolstring(state, -1, ctypes.byref(size))
        text = ctypes.string_at(pointer, size.value).decode("utf-8", "replace") if pointer else ""
        lua.lua_settop(state, 0)
        if failed:
            raise PobError(text)
        return text

    def run(self, script, xml, args=None):
        """Load the build XML, run a Lua script (a file in poe2/lua, or an absolute path), return what it passed to out()."""
        args = {k: v for k, v in (args or {}).items() if v not in (None, "")}
        kept = answer_file(script, xml, args, self.install) if script in PURE else None
        if kept and os.path.exists(kept):
            with open(kept, encoding="utf-8", newline="") as f:
                return f.read()
        text = self._run(script, xml, args)
        if kept:
            try:
                os.makedirs(ANSWERS, exist_ok=True)
                with open("%s.%d.tmp" % (kept, os.getpid()), "w", encoding="utf-8", newline="") as f:
                    f.write(text)
                os.replace(f.name, kept)
            except OSError:
                pass  # only a saving of time
        return text

    def _run(self, script, xml, args):
        self._set("BUILD_XML", xml)
        self._set("SCRIPT", os.path.join(LUA, script).replace("\\", "/"))  # join keeps an absolute path
        self.lua.lua_createtable(self.state, 0, len(args))
        for key, value in args.items():
            self._push(value)
            self.lua.lua_setfield(self.state, -2, key.encode("utf-8"))
        self.lua.lua_setfield(self.state, self.GLOBALS, b"ARGS")
        return self._exec("return __run()")
