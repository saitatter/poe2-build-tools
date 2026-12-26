-- Measure many items in the given slots. ARGS: items=<file, texts separated by \30> slots=<Ring 1,Ring 2 | jewel>
-- [skill] [off] [boss]. Lines: "worn", slot, name, base  and  "item", index (0 = as worn), slot, then the numbers below.
prepare()
local names = {}
if ARGS.slots == "jewel" then
  for _, name in ipairs(itemSlots()) do if name:match("^Jewel") then names[#names + 1] = name end end
  assert(#names > 0, "no jewel socket is allocated on the tree")
else
  for name in ARGS.slots:gmatch("[^,]+") do names[#names + 1] = name end
end
local file = assert(io.open(ARGS.items, "rb"))
local all = file:read("*a")
file:close()

local charms = 0
for n = 1, 3 do
  local slot = build.itemsTab.slots["Charm " .. n]
  if slot and slot.selItemId ~= 0 then charms = charms + 1 end
end

local function measure(index, name)
  build.buildFlag = true
  local o = recalc()
  local short = 0
  for _, a in ipairs({ "Str", "Dex", "Int" }) do short = short + math.max(0, (o["Req" .. a] or 0) - (o[a] or 0)) end
  out(string.format("item\t%d\t%s\t%.2f\t%.2f\t%d\t%d\t%d\t%d\t%.0f\t%.0f\t%.0f\t%.1f\t%d\t%d\t%d\t%d\t%d", index, name, o.CombinedDPS or 0,
    o.TotalEHP or 0, o.FireResist or 0, o.ColdResist or 0, o.LightningResist or 0, o.ChaosResist or 0, short,
    o.SpiritUnreserved or 0, o.Life or 0, (o.EffectiveMovementSpeedMod or 1) * 100, o.CharmLimit or 0, charms,
    o.Str or 0, o.Dex or 0, o.Int or 0))
end

for _, name in ipairs(names) do
  local current = build.itemsTab.items[build.itemsTab.slots[name].selItemId]
  out(string.format("worn\t%s\t%s\t%s", name, current and current.name or "nothing", current and current.baseName or ""))
  measure(0, name)
end
local index = 0
for raw in all:gmatch("[^\30]+") do
  index = index + 1
  local ok, item = pcall(function() return new("Item"):Item(raw) end)
  if ok and item and item.base then
    build.itemsTab:AddItem(item, true)
    for _, name in ipairs(names) do
      if build.itemsTab:IsItemValidForSlot(item, name) then
        local slot = build.itemsTab.slots[name]
        local old = slot.selItemId
        slot:SetSelItemId(item.id)
        measure(index, name)
        slot:SetSelItemId(old)
      end
    end
  end
end
