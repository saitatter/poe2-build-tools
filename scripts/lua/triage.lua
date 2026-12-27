-- For many items at once: would any of them improve the build? ARGS: items=<file, texts separated by \30>
-- [loadout] [skill] [off] [boss]. One line per item: index, slot, DPS %, EHP %, replaced item, warnings, level.
prepare()
local order = itemSlots()
local file = assert(io.open(ARGS.items, "rb"))
local all = file:read("*a")
file:close()

local function snapshot()
  local o = recalc()
  local s = { dps = o.CombinedDPS or 0, ehp = o.TotalEHP or 0, spirit = o.SpiritUnreserved or 0,
    Fire = o.FireResist, Cold = o.ColdResist, Lightning = o.LightningResist }
  for _, a in ipairs({ "Str", "Dex", "Int" }) do s["short" .. a] = math.max(0, (o["Req" .. a] or 0) - (o[a] or 0)) end
  return s
end
local before = snapshot()

local index = 0
for raw in all:gmatch("[^\30]+") do
  index = index + 1
  local ok, item = pcall(function() return new("Item"):Item(raw) end)
  if ok and item and item.base then
    local best
    local added
    for _, name in ipairs(order) do
      if build.itemsTab:IsItemValidForSlot(item, name) then
        if not added then build.itemsTab:AddItem(item, true); added = true end
        local slot = build.itemsTab.slots[name]
        local old = slot.selItemId
        slot:SetSelItemId(item.id)
        build.buildFlag = true
        local after = snapshot()
        local warnings = {}
        for _, res in ipairs({ "Fire", "Cold", "Lightning" }) do
          if after[res] < before[res] then warnings[#warnings + 1] = string.format("%s res %d", res:lower(), after[res]) end
        end
        for _, a in ipairs({ "Str", "Dex", "Int" }) do
          if after["short" .. a] > before["short" .. a] then
            warnings[#warnings + 1] = string.format("needs %d more %s", after["short" .. a], a)
          end
        end
        if after.spirit < math.min(0, before.spirit) then warnings[#warnings + 1] = "not enough spirit" end
        local dps = before.dps > 0 and (after.dps / before.dps - 1) * 100 or 0
        local ehp = before.ehp > 0 and (after.ehp / before.ehp - 1) * 100 or 0
        local score = dps + 0.5 * ehp - 20 * #warnings
        if not best or score > best.score then
          local current = build.itemsTab.items[old]
          best = { score = score, name = name, dps = dps, ehp = ehp, replaced = current and current.name or "nothing",
            warnings = table.concat(warnings, ", ") }
        end
        slot:SetSelItemId(old)
      end
    end
    if best then
      out(string.format("%d\t%s\t%.1f\t%.1f\t%s\t%s\t%d\t%d", index, best.name, best.dps, best.ehp, best.replaced,
        best.warnings, item.requirements and item.requirements.level or 0, build.characterLevel))
    end
  end
end
