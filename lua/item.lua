-- Equip an item (game Ctrl+C text or PoB item text) in place of the current one and report the difference.
-- ARGS: item=<text> [slot=<Ring 1, ...>] [loadout] [skill] [off] [boss]
prepare()
local item = new("Item"):Item(ARGS.item)
assert(item and item.base, "PoB could not read this item (unknown base type, or the text is incomplete)")

local order = itemSlots()
local slots = {}
for _, name in ipairs(order) do
  if (not ARGS.slot or ARGS.slot == name) and build.itemsTab:IsItemValidForSlot(item, name) then slots[#slots + 1] = name end
end
assert(#slots > 0, "no equipment slot accepts this item (charms and flasks are not supported; a jewel needs an allocated socket)")

local rows = {
  { "DPS", "TotalDPS" }, { "DPS with ailments", "CombinedDPS" }, { "Life", "Life" }, { "Energy Shield", "EnergyShield" },
  { "Mana", "Mana" }, { "Effective hit pool", "TotalEHP" }, { "Evasion", "Evasion" }, { "Spirit", "Spirit" },
  { "Free spirit", "SpiritUnreserved" }, { "Fire res (before cap)", "FireResistTotal" },
  { "Cold res (before cap)", "ColdResistTotal" }, { "Lightning res (before cap)", "LightningResistTotal" },
  { "Chaos res", "ChaosResist" }, { "Str", "Str" }, { "Dex", "Dex" }, { "Int", "Int" },
  { "Move speed mod", "EffectiveMovementSpeedMod" }, { "Mana cost per second", "ManaPerSecondCost" },
  { "Mana regeneration", "ManaRegenRecovery" }, { "Largest physical hit", "PhysicalMaximumHitTaken" },
  { "Largest chaos hit", "ChaosMaximumHitTaken" }, { "Largest fire hit", "FireMaximumHitTaken" },
}
local function snapshot()
  local s, o = {}, quick()
  for _, row in ipairs(rows) do s[row[2]] = o[row[2]] or 0 end
  for _, a in ipairs({ "ReqStr", "ReqDex", "ReqInt", "FireResist", "ColdResist", "LightningResist" }) do s[a] = o[a] or 0 end
  return s
end
local before = snapshot()
build.itemsTab:AddItem(item, true)

out("item:", item.name)
for _, name in ipairs(slots) do
  local slot = build.itemsTab.slots[name]
  local old = slot.selItemId
  local current = build.itemsTab.items[old]
  slot:SetSelItemId(item.id)
  build.buildFlag = true
  local after = snapshot()
  out(string.format("== in %s, replacing %s", name, current and current.name or "nothing"))
  for _, row in ipairs(rows) do
    local a, b = before[row[2]], after[row[2]]
    if math.abs(b - a) >= (row[2] == "EffectiveMovementSpeedMod" and 0.005 or 0.5) then
      local percent = (a ~= 0 and row[2]:match("DPS$")) and string.format(" (%+.1f%%)", (b / a - 1) * 100) or ""
      out(string.format("  %-26s %8.6g -> %8.6g%s", row[1], math.floor(a * 100 + 0.5) / 100,
        math.floor(b * 100 + 0.5) / 100, percent))
    end
  end
  for _, res in ipairs({ "Fire", "Cold", "Lightning" }) do
    if after[res .. "Resist"] < before[res .. "Resist"] then
      out(string.format("  WARNING: %s res drops to %d", res:lower(), after[res .. "Resist"]))
    end
  end
  for _, a in ipairs({ "Str", "Dex", "Int" }) do
    if after["Req" .. a] > after[a] then
      out(string.format("  WARNING: %s %d is below the required %d", a, after[a], after["Req" .. a]))
    end
  end
  if after.SpiritUnreserved < math.min(0, before.SpiritUnreserved) then out("  WARNING: not enough spirit") end
  slot:SetSelItemId(old)
end

local unread = unreadLines(item)
if #unread > 0 then out("Not counted by PoB:", table.concat(unread, " / ")) end
