-- Equip several items together, in every combination of slots they fit.
-- ARGS: items=<file: entries separated by \30, each "slot or empty line" then the item text> [skill] [off] [boss]
-- Lines: "tree", allocated points, level   "unread", slot, modifier PoB does not calculate   "worn", slot, name  and  "set", index (0 = as worn), slots joined by "|", then buildNumbers()
prepare()

local items, choices = {}, {}
for _, raw in ipairs(readItems(ARGS.items)) do
  local wanted, text = raw:match("^([^\n]*)\n(.*)$")
  local ok, item = pcall(function() return new("Item"):Item(text) end)
  assert(ok and item and item.base, "PoB could not read item " .. (#items + 1))
  build.itemsTab:AddItem(item, true)
  local fits = {}
  for _, name in ipairs(itemSlots()) do
    if (wanted == "" or wanted == name) and build.itemsTab:IsItemValidForSlot(item, name) then fits[#fits + 1] = name end
  end
  assert(#fits > 0, item.name .. " does not fit " .. (wanted ~= "" and wanted or "any equipment slot"))
  items[#items + 1], choices[#choices + 1] = item, fits
end

for _, name in ipairs(itemSlots()) do
  local current = build.itemsTab.items[build.itemsTab.slots[name].selItemId]
  out(string.format("worn\t%s\t%s", name, current and current.name or "nothing"))
end
out("set\t0\t\t" .. buildNumbers())
out(string.format("tree\t%d\t%d", (build.spec:CountAllocNodes()), build.characterLevel))
for _, name in ipairs(itemSlots()) do
  local current = build.itemsTab.items[build.itemsTab.slots[name].selItemId]
  for _, line in ipairs(current and unreadLines(current) or {}) do out("unread\t" .. name .. "\t" .. line) end
end
for n, item in ipairs(items) do
  for _, line in ipairs(unreadLines(item)) do out("unread\t" .. n .. "\t" .. line) end
end

local count, used, picked = 0, {}, {}
local function place(n)
  if n > #items then
    count = count + 1
    assert(count <= 200, "too many ways to place these items: name their slots")
    out(string.format("set\t%d\t%s\t%s", count, table.concat(picked, "|"), buildNumbers()))
    return
  end
  for _, name in ipairs(choices[n]) do
    if not used[name] then
      local slot = build.itemsTab.slots[name]
      local old = slot.selItemId
      used[name], picked[n] = true, name
      slot:SetSelItemId(items[n].id)
      place(n + 1)
      slot:SetSelItemId(old)
      used[name], picked[n] = nil, nil
    end
  end
end
place(1)
assert(count > 0, "these items compete for the same slot")
