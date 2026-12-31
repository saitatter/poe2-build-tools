-- Two items worn together in two slots of the same kind. ARGS: items=<file, texts separated by \30> slots=<Ring 1,Ring 2>
-- pairs=<1-2,1-3,...> [skill] [off] [boss]. Lines: first, second, buildNumbers()
prepare()
local slots, items = {}, {}
for name in ARGS.slots:gmatch("[^,]+") do slots[#slots + 1] = build.itemsTab.slots[name] end
for index, raw in ipairs(readItems(ARGS.items)) do
  local ok, item = pcall(function() return new("Item"):Item(raw) end)
  if ok and item and item.base then build.itemsTab:AddItem(item, true); items[index] = item.id end
end
for first, second in ARGS.pairs:gmatch("(%d+)%-(%d+)") do
  local a, b = items[tonumber(first)], items[tonumber(second)]
  if a and b then
    slots[1]:SetSelItemId(a)
    slots[2]:SetSelItemId(b)
    out(table.concat({ first, second, buildNumbers() }, "\t"))
  end
end
