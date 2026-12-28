-- What can kill the character and what is wasted, as numbers. ARGS: [loadout] [skill] [off] [boss] [conditions]
-- Lines: "value", name, number    "immune", ailment (always on)    "charm", name, its lines (joined by " / ")
--        "flask", name, life per use, mana per use, share of the mana recovered that is taken from life (%)
--        "ward", skill, Runic Ward per use    "resist", element, resistance of the enemy, penetration, share of the hit (%)
local _, index = prepare()
local o = recalc()
local env = build.calcsTab.mainEnv
local function value(name, number) out(string.format("value\t%s\t%.4f", name, tonumber(number) or 0)) end
for _, name in ipairs({ "Life", "Mana", "EnergyShield", "Ward", "WardRegenRecovery", "TotalEHP", "ManaPerSecondCost", "ManaRegenRecovery", "EvadeChance",
  "DeflectChance", "BlockChance", "sharedMindOverMatter", "PhysicalMaximumHitTaken", "FireMaximumHitTaken", "ColdMaximumHitTaken", "LightningMaximumHitTaken",
  "ChaosMaximumHitTaken", "FireResist", "ColdResist", "LightningResist", "ChaosResist", "FireResistTotal", "ColdResistTotal", "LightningResistTotal",
  "SpiritUnreserved", "LifeRegenRecovery", "LifeLeechGainRate", "ManaLeechGainRate", "StunThreshold", "BleedAvoidChance", "PoisonAvoidChance",
  "FreezeAvoidChance", "AccuracyHitChance", "CritChance", "Speed" }) do value(name, o[name]) end
for _, element in ipairs({ "Fire", "Cold", "Lightning", "Chaos" }) do value(element .. "ResistMax", o[element .. "ResistMax"] or 75) end
for _, ailment in ipairs({ "Bleed", "CorruptedBlood", "Poison", "Freeze", "Ignite", "Shock" }) do
  if env.player.modDB:Flag(nil, ailment .. "Immune") then out("immune\t" .. ailment) end
end
for _, slot in ipairs(build.itemsTab.orderedSlots) do
  local item = build.itemsTab.items[slot.selItemId]
  if item and slot.slotName:match("^Charm") then
    local lines = {}
    for _, key in ipairs({ "buffModLines", "implicitModLines", "explicitModLines" }) do for _, line in ipairs(item[key] or {}) do lines[#lines + 1] = line.line end end
    out("charm\t" .. item.name .. "\t" .. table.concat(lines, " / "))
  elseif item and slot.slotName:match("^Flask") and item.flaskData then
    local share = 0
    for _, line in ipairs(item.explicitModLines) do share = math.max(share, tonumber(line.line:match("Removes (%d+)%% of Mana Recovered from Life")) or 0) end
    out(string.format("flask\t%s\t%.1f\t%.1f\t%d", item.name, item.flaskData.lifeTotal or 0, item.flaskData.manaTotal or 0, share))
  end
end
local skill = env.player.mainSkill
local hit = o.MainHand or o
local whole = 0
for _, element in ipairs({ "Physical", "Fire", "Cold", "Lightning", "Chaos" }) do whole = whole + (hit[element .. "HitAverage"] or 0) end
for _, element in ipairs({ "Fire", "Cold", "Lightning" }) do
  local pen = skill.skillModList:Sum("BASE", skill.skillCfg, element .. "Penetration", "ElementalPenetration")
  local resist = env.enemyDB:Sum("BASE", nil, element .. "Resist", "ElementalResist")
  out(string.format("resist\t%s\t%d\t%d\t%.1f", element, resist, pen, whole > 0 and 100 * (hit[element .. "HitAverage"] or 0) / whole or 0))
end
for name, cost in pairs(wardCosts()) do out(string.format("ward\t%s\t%.1f", name, cost)) end
for _, name in ipairs(notWhileMounted()) do out("afoot\t" .. name) end
-- the same without mana taking part of the damage: how much of the defence is gone when the mana is
build.mainSocketGroup = index
if (o.sharedMindOverMatter or 0) > 0 then
  local config = build.configTab
  local old = config.input.customMods
  local set = config.configSets and config.configSets[config.activeConfigSetId]
  local text = "-" .. o.sharedMindOverMatter .. "% of Damage is taken from Mana before Life"
  if set and set.customModsList then table.insert(set.customModsList, { title = "Dry", enabled = true, text = text }) else config.input.customMods = (old or "") .. "\n" .. text end
  config:BuildModList()
  value("DryEHP", (quick()).TotalEHP)
end
