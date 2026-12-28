-- Headline numbers of a build, to compare with the in-game character sheet.
-- ARGS: [loadout] [skill] [off] [boss]
local group, index = prepare()
local o = recalc()
local spec = build.spec
local used, ascendancy = spec:CountAllocNodes()
out(string.format("loadout %s | level %d | passive points %d | ascendancy %d | enemy %s",
  spec.title or "Default", build.characterLevel, used or 0, ascendancy or 0, tostring(build.configTab.input.enemyIsBoss)))
out(string.format("Life %d  ES %d  Mana %d (regen %.1f/s)  Spirit %d (free %d)",
  o.Life, o.EnergyShield, o.Mana, o.ManaRegen or 0, o.Spirit, o.SpiritUnreserved))
out(string.format("Res fire %d (%d)  cold %d (%d)  lightning %d (%d)  chaos %d   [capped (before cap)]",
  o.FireResist, o.FireResistTotal, o.ColdResist, o.ColdResistTotal, o.LightningResist, o.LightningResistTotal, o.ChaosResist))
out(string.format("Str %d/%d  Dex %d/%d  Int %d/%d   [have/required]   Evasion %d  EHP %d",
  o.Str, neededAttribute(o, "Str"), o.Dex, neededAttribute(o, "Dex"), o.Int, neededAttribute(o, "Int"), o.Evasion or 0, o.TotalEHP or 0))
out(string.format("Largest hit survived: physical %d  fire %d  cold %d  lightning %d  chaos %d", o.PhysicalMaximumHitTaken or 0,
  o.FireMaximumHitTaken or 0, o.ColdMaximumHitTaken or 0, o.LightningMaximumHitTaken or 0, o.ChaosMaximumHitTaken or 0))
out(string.format("Mana while attacking: cost %.0f/s, regeneration %.0f/s (leech and flasks not counted)", o.ManaPerSecondCost or 0, o.ManaRegenRecovery or 0))
for _, name in ipairs(itemSlots()) do
  local item = build.itemsTab.items[build.itemsTab.slots[name].selItemId]
  if item then
    local augments = {}
    for i = 1, item.itemSocketCount or 0 do
      local rune = item.runes[i]
      augments[i] = (not rune or rune == "None") and "EMPTY SOCKET" or rune
    end
    for _, line in ipairs(item.enchantModLines) do
      if line.line:match("^Allocates ") then augments[#augments + 1] = line.line end
    end
    if #augments > 0 then out(string.format("%s: %s | %s", name, item.name, table.concat(augments, ", "))) end
  else
    out(name .. ": EMPTY")
  end
end
local main = build.calcsTab.mainEnv.player.mainSkill
out(string.format("Main skill %s: DPS %.0f (with ailments %.0f)  speed %.2f  mana cost %d",
  main.activeEffect.grantedEffect.name, o.TotalDPS or 0, o.CombinedDPS or 0, o.Speed or 0, o.ManaCost or 0))
out("Skills (gem level | supports):")
for i, g in ipairs(build.skillsTab.socketGroupList) do
  local first, supports = g.gemList[1], {}
  for n = 2, #g.gemList do supports[#supports + 1] = g.gemList[n].nameSpec end
  if first then
    out(string.format("  %s%s %s | %s", i == index and "* " or "  ", first.nameSpec, tostring(first.level),
      table.concat(supports, ", ")))
  end
end
local notes = {}
for _, g in ipairs(build.skillsTab.socketGroupList) do
  local first = g.gemList[1]
  for _, conflict in ipairs(first and supportConflicts(g) or {}) do notes[#notes + 1] = first.nameSpec .. ": " .. conflict end
end
for _, name in ipairs(leftOff) do
  notes[#notes + 1] = name .. " of an item is left out: there is not enough free Spirit for it. The import cannot tell which skills are switched on in the game"
end
for _, g in ipairs(build.skillsTab.socketGroupList) do
  local gem = g.gemList[1]
  local item = gem and gem.sourceLevel and g.enabled ~= false and g.sourceItem
  for _, grant in ipairs(item and item.grantedSkills or {}) do
    if grant.skillId == gem.skillId and gem.level < grant.level then
      notes[#notes + 1] = string.format("%s of %s works at level %d, not %d: your level or attributes are too low for more", gem.nameSpec, item.title or item.name, gem.level, grant.level)
    end
  end
  if gem and gem.skillId == "ManaTempestPlayer" and g.enabled ~= false then
    notes[#notes + 1] = "Mana Tempest: PoB counts it as always on. It works only inside its storm and drains Mana (1% of the maximum per second and 30% of what you spend)"
  end
end
local hidden = {}
for n, gem in ipairs(group.gemList) do
  local effect = n > 1 and gem.gemData and gem.gemData.grantedEffect
  if effect and #unmappedStats(effect) > 0 then hidden[#hidden + 1] = gem.nameSpec end
end
local afoot = notWhileMounted()
if #afoot > 0 then notes[#notes + 1] = "Rhoa Mount: only Bow, thrown Spear and Mark skills work while mounted, so not " .. table.concat(afoot, ", ") end
for name, cost in pairs(wardCosts()) do
  local ward, back = o.Ward or 0, o.WardRegenRecovery or 0
  notes[#notes + 1] = string.format("%s costs %d of your %d Runic Ward per use, supports included%s%s", name, cost, ward,
    back > 0 and string.format(" (%.0f s to regenerate)", cost / back) or "",
    cost > ward and ": it CANNOT be used" or cost > 0.5 * ward and ": it leaves little of your last protection, and needs the Ward nearly full" or "")
end
for _, slot in ipairs(build.itemsTab.orderedSlots) do
  local flask = slot.slotName:match("^Flask") and build.itemsTab.items[slot.selItemId]
  for _, line in ipairs(flask and flask.explicitModLines or {}) do
    if line.line:match("Recovered from Life when used") then notes[#notes + 1] = slot.slotName .. " costs life: " .. line.line end
  end
end
if #hidden > 0 then notes[#notes + 1] = "PoB does not calculate all of: " .. table.concat(hidden, ", ") .. " (a real effect may be missing from the DPS)" end
for _, name in ipairs(itemSlots()) do
  local item = build.itemsTab.items[build.itemsTab.slots[name].selItemId]
  local unread = item and unreadLines(item) or {}
  if #unread > 0 then notes[#notes + 1] = "Not counted by PoB on " .. name .. ": " .. table.concat(unread, " / ") end
end
if #notes > 0 then
  out("Notes:")
  for _, note in ipairs(notes) do out("  " .. note) end
end
