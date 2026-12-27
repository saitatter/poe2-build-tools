-- Measure versions of one item in a slot. ARGS: items=<file, texts separated by \30> slot=<...> [runes] [skill] [off] [boss]
-- Lines: index (0 = as worn, with the same runes and quality), then buildNumbers(), then Str, Dex, Int above what is
-- required and total fire, cold and lightning resistance above no cap
prepare()
local slot = build.itemsTab.slots[ARGS.slot]
local function measure(index)
  local numbers = buildNumbers()
  local o = build.calcsTab.mainOutput
  local extra = {}
  for _, a in ipairs({ "Str", "Dex", "Int" }) do extra[#extra + 1] = (o[a] or 0) - neededAttribute(o, a) end
  for _, r in ipairs({ "Fire", "Cold", "Lightning" }) do extra[#extra + 1] = o[r .. "ResistTotal"] or o[r .. "Resist"] or 0 end
  out(index .. "\t" .. numbers .. "\t" .. table.concat(extra, "\t"))
end
local worn = build.itemsTab.items[slot.selItemId]
if worn then finish(worn) end
measure(0)
local id
for index, raw in ipairs(readItems(ARGS.items)) do
  local item = new("Item"):Item(raw)
  item.id = id
  build.itemsTab:AddItem(item, true)
  id = item.id
  slot:SetSelItemId(id)
  measure(index)
end
