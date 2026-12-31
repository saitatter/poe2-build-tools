-- A skill whose sockets hold other skills (Mirage Deadeye, a Cast on ... gem): what its supports are worth, for the damage of the
-- socketed skill, for the skills used by hand (a debuff helps them too) and for how long it is active.
-- ARGS: skill=<the skill that holds the others> own=<skill used by hand> [lineage=1] [loadout] [off] [boss] [conditions]
-- Lines: "inner", name of the measured skill   "gem", name, support or skill, not calculated or ""    "room", colour, used, most
--        "row", kind (now, without, add), name, colour, lineage or "", not calculated or "", damage, damage of own, seconds active, cooldown, text
local group, groupIndex = prepare()
local list = build.skillsTab.socketGroupList
local ownIndex
for i, g in ipairs(list) do if i ~= groupIndex and g.enabled ~= false and g.gemList[1] and g.gemList[1].nameSpec == ARGS.own then ownIndex = i end end

local function show(index, skill)
  build.mainSocketGroup = index
  list[index].mainActiveSkill = skill
  build.skillsTab:ProcessSocketGroup(group)
  local o, env = quick()
  return o, env.player.mainSkill
end
recalc()
-- the socketed skill with the most damage
local inner, best, name = nil, 0, nil
for n = 1, #(group.displaySkillList or {}) do
  local o, skill = show(groupIndex, n)
  local damage = skill and (o.CombinedDPS or o.TotalDPS or 0) or 0
  if damage > best then inner, best, name = n, damage, skill.activeEffect.grantedEffect.name end
end
if not inner then return out("inner\t") end

local function row(kind, label, colour, lineage, hidden, text)
  local o = show(groupIndex, inner)
  local damage, own = o.CombinedDPS or o.TotalDPS or 0, 0
  if ownIndex then own = show(ownIndex, 1).CombinedDPS or 0 end
  local timing = show(groupIndex, 1)
  out(table.concat({ "row", kind, label, colour or "", lineage or "", hidden or "", string.format("%.2f\t%.2f\t%.2f\t%.2f", damage, own,
    timing.Duration or 0, timing.Cooldown or 0), text or "" }, "\t"))
end
local function family(text) return (text:gsub("%s+[IV]+$", "")) end
local function hidden(effect) return #unmappedStats(effect) > 0 and "not calculated" or "" end

local used, worn = { 0, 0, 0 }, {}
for _, g in ipairs(list) do
  for _, gem in ipairs(g.gemList) do
    local e = gem.gemData and gem.gemData.grantedEffect
    if e and e.support and used[e.color] then used[e.color] = used[e.color] + 1 end
  end
end
out("inner\t" .. name)
local now = recalc()
for colour, attribute in ipairs({ "Str", "Dex", "Int" }) do out(string.format("room\t%d\t%d\t%d", colour, used[colour], math.floor(now[attribute] / 5))) end
row("now", "")
local supports = {}
for n = #group.gemList, 2, -1 do
  local gem = group.gemList[n]
  local e = gem.gemData and gem.gemData.grantedEffect
  if e then
    worn[family(gem.nameSpec)] = true
    out(table.concat({ "gem", gem.nameSpec, e.support and "support" or "skill", hidden(e) }, "\t"))
    if e.support then
      table.remove(group.gemList, n)
      row("without", gem.nameSpec, e.color, "", hidden(e), gemText(e))
      table.insert(group.gemList, n, gem)
    elseif gem.nameSpec == name and ownIndex then
      gem.enabled = false
      build.skillsTab:ProcessSocketGroup(group)
      out(string.format("alone\t%.2f", show(ownIndex, 1).CombinedDPS or 0))
      gem.enabled = true
    end
  end
end
local pool = {}
for _, gemData in pairs(data.gems) do
  local e = gemData.grantedEffect
  local lineage = e.isLineage or (gemData.tags and gemData.tags.lineage)
  if e.support and not worn[family(gemData.name)] and (ARGS.lineage == "1" or not lineage) then pool[#pool + 1] = { gemData, lineage } end
end
table.sort(pool, function(a, b) return a[1].name < b[1].name end)
-- only what fits the socketed skill or its holder
local _, held = show(groupIndex, inner)
local _, holder = show(groupIndex, 1)
for _, entry in ipairs(pool) do
  local gemData, e = entry[1], entry[1].grantedEffect
  if calcLib.canGrantedEffectSupportActiveSkill(e, held) or calcLib.canGrantedEffectSupportActiveSkill(e, holder) then
    group.gemList[#group.gemList + 1] = { gemId = gemData.id, nameSpec = gemData.name, level = gemData.naturalMaxLevel or 1, quality = 0,
      enabled = true, count = 1, enableGlobal1 = true, enableGlobal2 = true }
    row("add", gemData.name, e.color, entry[2] and "lineage" or "", hidden(e), gemText(e))
    group.gemList[#group.gemList] = nil
  end
end
