-- Measure many items in the given slots. ARGS: items=<file, texts separated by \30> slots=<Ring 1,Ring 2 | jewel>
-- [skill] [off] [boss]. Lines: "worn", slot, name, base  and  "item", index (0 = as worn), slot, then the numbers below,
-- and "equip", index, slot, points short at the moment of equipping, when the item's own attributes do not count yet
prepare()
local names = {}
if ARGS.slots == "jewel" then
  for _, name in ipairs(itemSlots()) do if name:match("^Jewel") then names[#names + 1] = name end end
  assert(#names > 0, "no jewel socket is allocated on the tree")
else
  for name in ARGS.slots:gmatch("[^,]+") do names[#names + 1] = name end
end

local function measure(index, name)
  out(string.format("item\t%d\t%s\t%s", index, name, buildNumbers()))
end

for _, name in ipairs(names) do
  local current = build.itemsTab.items[build.itemsTab.slots[name].selItemId]
  out(string.format("worn\t%s\t%s\t%s", name, current and current.name or "nothing", current and current.baseName or ""))
  measure(0, name)
end
local index, asks = 0, {}
for _, raw in ipairs(readItems(ARGS.items)) do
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
        local r = item.requirements
        asks[#asks + 1] = { index, name, r.strMod or 0, r.dexMod or 0, r.intMod or 0 }
        slot:SetSelItemId(old)
      end
    end
  end
end
-- last, because a bow skill does not come back to life after its bow was taken off
for _, name in ipairs(names) do
  local bare
  for _, ask in ipairs(asks) do
    if ask[2] == name and (ask[3] > 0 or ask[4] > 0 or ask[5] > 0) then
      if not bare then
        build.itemsTab.slots[name]:SetSelItemId(0)
        build.buildFlag = true
        bare = recalc()
        bare = { bare.Str or 0, bare.Dex or 0, bare.Int or 0 }
      end
      local short = math.max(0, ask[3] - bare[1]) + math.max(0, ask[4] - bare[2]) + math.max(0, ask[5] - bare[3])
      if short > 0 then out(string.format("equip\t%d\t%s\t%d", ask[1], name, short)) end
    end
  end
end
