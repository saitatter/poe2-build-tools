-- Find the best support gems for one skill, using PoB's own numbers.
-- ARGS: skill=<active skill name> [sockets=5] [lineage=1] [off=Barrage,...] [exclude=family,...] [top=30]
--       [loadout] [boss=Pinnacle]. top= limits the search to the strongest single supports (0 = all).
-- Respects support capacity (supports of a colour <= attribute/5, counted over all skill groups),
-- only one tier of each support per skill, and keeps only supports PoB actually applies.
-- Conditional bonuses count only if the build's Configuration enables the condition.
ARGS.boss = ARGS.boss or "Pinnacle"
assert(ARGS.skill, "skill= is required")
local group, groupIndex = prepare()

local function colour(gemData) return gemData.grantedEffect.color or 0 end
local used = { 0, 0, 0 }
for i, g in ipairs(build.skillsTab.socketGroupList) do
  if i ~= groupIndex then
    for _, gem in ipairs(g.gemList) do
      local e = gem.gemData and gem.gemData.grantedEffect
      if e and e.support and used[e.color] then used[e.color] = used[e.color] + 1 end
    end
  end
end

local active, current = group.gemList[1], {}
for i = 2, #group.gemList do current[#current + 1] = group.gemList[i].gemData end
-- "Default Attack", "Item:..." or "Tree:...": the game refuses jeweller's orbs on these, their sockets grow with the level, up to 5. The
-- import shows only the sockets that are filled
local sockets = tonumber(ARGS.sockets) or 5
if (group.source or "") ~= "" then
  out("NOTE: " .. ARGS.skill .. " comes from an item or the ascendancy. Jeweller's Orbs do not work on it: its sockets, up to 5, come with the level of the item or character. The import does not show empty ones, so look in the game how many there are.")
end
local base = recalc()
local cap = { math.floor(base.Str / 5), math.floor(base.Dex / 5), math.floor(base.Int / 5) }

local function family(gemData) return (gemData.name:gsub("%s+[IV]+$", "")) end
local function isLineage(gemData)
  return (gemData.grantedEffect.isLineage or (gemData.tags and gemData.tags.lineage)) and true or false
end

local meta = active.gemData and active.gemData.grantedEffect.skillTypes[SkillType.Meta]
if meta then return out("META") end  -- its sockets hold skills as well: meta.lua
if (base.CombinedDPS or base.TotalDPS or 0) == 0 then
  out("PoB has no DPS for " .. ARGS.skill .. " (a triggered or buff skill), so its supports cannot be ranked by damage.")
  out("Compare what the gems do instead.")
  for _, conflict in ipairs(supportConflicts(group)) do out("WARNING: " .. conflict) end
  return
end

local evals, cache, lastSkill = 0, {}, nil
local function evaluate(list)
  local names = {}
  for _, g in ipairs(list) do names[#names + 1] = g.name end
  table.sort(names)
  local key = table.concat(names, "|")
  if cache[key] then return cache[key] end
  local gems = { active }
  for _, gemData in ipairs(list) do
    gems[#gems + 1] = { gemId = gemData.id, nameSpec = gemData.name, level = gemData.naturalMaxLevel or 1, quality = 0,
      enabled = true, count = 1, enableGlobal1 = true, enableGlobal2 = true }
  end
  group.gemList = gems
  build.skillsTab:ProcessSocketGroup(group)
  local o, env = quick()
  evals = evals + 1
  lastSkill = env.player.mainSkill
  local applied = {}
  for _, e in ipairs(env.player.mainSkill.effectList) do applied[e.grantedEffect] = true end
  local all = true
  for _, gemData in ipairs(list) do all = all and applied[gemData.grantedEffect] or false end
  local r = { dps = o.CombinedDPS or o.TotalDPS or 0, hit = o.TotalDPS or 0, cost = o.ManaCost or 0, speed = o.Speed or 0, applies = all, list = list }
  cache[key] = r
  return r
end

local function legal(list)
  local seen, n = {}, { used[1], used[2], used[3] }
  for _, g in ipairs(list) do
    if seen[family(g)] then return false end
    seen[family(g)] = true
    local c = colour(g)
    if n[c] then
      n[c] = n[c] + 1
      if n[c] > cap[c] then return false end
    end
  end
  return true
end

-- every support that PoB applies to this skill. Its own test comes first: calculating each of the 650 to find the 240 that fit took most
-- of the time
evaluate({})
local bare = lastSkill
local pool = {}
for _, gemData in pairs(data.gems) do
  local e = gemData.grantedEffect
  local skipped = false
  for name in (ARGS.exclude or ""):gmatch("[^,]+") do skipped = skipped or family(gemData) == name end
  if e and e.support and not skipped and (ARGS.lineage == "1" or not isLineage(gemData))
      and calcLib.canGrantedEffectSupportActiveSkill(e, bare) then
    if evaluate({ gemData }).applies then pool[#pool + 1] = gemData end
  end
end
table.sort(pool, function(a, b) return a.name < b.name end)

local function extend(list, gemData, slot)
  local t = {}
  for i, g in ipairs(list) do t[i] = g end
  t[slot or #t + 1] = gemData
  return t
end

-- searching every applicable support takes minutes; the strongest singles are almost always enough
local candidates = pool
local top = tonumber(ARGS.top) or 30

local function search(start, sockets)
  local list = {}
  for _, g in ipairs(start) do if #list < sockets then list[#list + 1] = g end end
  if not legal(list) then list = {} end
  local best = evaluate(list).dps
  while true do
    local nextList, nextDps = nil, best * 1.0005
    for slot = 1, math.min(#list + 1, sockets) do
      for _, gemData in ipairs(candidates) do
        local t = extend(list, gemData, slot)
        if legal(t) then
          local r = evaluate(t)
          if r.applies and r.dps > nextDps then nextList, nextDps = t, r.dps end
        end
      end
    end
    if not nextList then return list, best end
    list, best = nextList, nextDps
  end
end

local function describe(list)
  local names = {}
  for _, g in ipairs(list) do names[#names + 1] = g.name .. ({ " [R]", " [G]", " [B]" })[colour(g)] .. (isLineage(g) and " {lineage}" or "") end
  return table.concat(names, " + ")
end
local function line(label, list)
  local r = evaluate(list)
  out(string.format("%-34s DPS %7.0f  mana %3.0f  speed %.2f  | %s", label, r.dps, r.cost, r.speed, describe(list)))
end

out("SKILL", ARGS.skill, "| capacity R/G/B", table.concat(cap, "/"), "| used by other skills", table.concat(used, "/"), "| applicable supports", #pool)
line("current", current)
for _, conflict in ipairs(supportConflicts(group)) do out("WARNING: " .. conflict) end
for i, g in ipairs(current) do
  local t = {}
  for j, h in ipairs(current) do if j ~= i then t[#t + 1] = h end end
  line("without " .. g.name, t)
end

-- value of adding one support to the current set (ignores capacity, to show what is strong)
local single = {}
for _, gemData in ipairs(pool) do
  local r = evaluate(extend(current, gemData))
  if r.applies then single[#single + 1] = { gemData, r.dps } end
end
table.sort(single, function(a, b) return a[2] > b[2] end)
if top > 0 then
  candidates = {}
  for i = 1, #single do
    -- a colour with no free capacity cannot be used, so it does not take one of the places
    if #candidates < top and legal({ single[i][1] }) then candidates[#candidates + 1] = single[i][1] end
  end
  for _, g in ipairs(current) do candidates[#candidates + 1] = g end
end
local baseDps = evaluate(current).dps
-- 0% is not the same as "does nothing": PoB has no calculation for some effects
local quiet = {}
for _, row in ipairs(single) do
  if math.abs(row[2] / baseDps - 1) < 0.0005 and #unmappedStats(row[1].grantedEffect) > 0 then quiet[#quiet + 1] = row[1].name end
end
for _, g in ipairs(current) do
  if #unmappedStats(g.grantedEffect) > 0 then out("NOT CALCULATED by PoB, at least in part: " .. g.name .. " :: " .. gemText(g.grantedEffect)) end
end
table.sort(quiet)
if #quiet > 0 then out("Not calculated, so shown nowhere below; read their text before calling them useless: " .. table.concat(quiet, ", ")) end
out("-- best single additions to the current supports")
for i = 1, math.min(18, #single) do
  local g, dps = single[i][1], single[i][2]
  out(string.format("  %+5.1f%%  %s%s :: %s", (dps / baseDps - 1) * 100, describe({ g }),
    #unmappedStats(g.grantedEffect) > 0 and " (only partly calculated)" or "", gemText(g.grantedEffect)))
end

for n = math.min(math.max(#current, 2), sockets), sockets do
  local bestList, bestDps = nil, -1
  local starts = { current, {} }
  if top == 0 then
    for i = 1, math.min(4, #single) do starts[#starts + 1] = { single[i][1] } end
  end
  for _, s in ipairs(starts) do
    local list, dps = search(s, n)
    if dps > bestDps then bestList, bestDps = list, dps end
  end
  line("BEST " .. n .. " sockets", bestList)
  for i, g in ipairs(bestList) do
    local t = {}
    for j, h in ipairs(bestList) do if j ~= i then t[#t + 1] = h end end
    line("  without " .. g.name, t)
  end
end
out("evaluations", evals)
