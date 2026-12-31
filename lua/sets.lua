-- Many sets of items, one after another. ARGS: items=<file of item texts, see readItems()> sets=<file: per entry "number@slot|number@slot"> [skill] [off] [boss]
-- Lines: index (0 = as worn), buildNumbers()
prepare()
local items = {}
for n, text in ipairs(readItems(ARGS.items)) do
  local ok, item = pcall(function() return new("Item"):Item(text) end)
  if ok and item and item.base then build.itemsTab:AddItem(item, true); items[n] = item end
end
out("0\t" .. buildNumbers())
for index, set in ipairs(readItems(ARGS.sets)) do
  local old = {}
  for number, name in set:gmatch("(%d+)@([^|]+)") do
    local slot = assert(build.itemsTab.slots[name], "no slot " .. name)
    old[slot] = old[slot] or slot.selItemId
    slot:SetSelItemId(assert(items[tonumber(number)], "PoB could not read item " .. number).id)
  end
  out(index .. "\t" .. buildNumbers())
  for slot, id in pairs(old) do slot:SetSelItemId(id) end
end
