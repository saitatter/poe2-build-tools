prepare()
local slot = build.itemsTab.slots["Weapon 1"]
local function measure()
  build.buildFlag = true
  local o = recalc()
  return string.format("%.1f\t%.1f\t%.0f", o.CombinedDPS or 0, o.TotalEHP or 0,
    math.max(0, (o.ReqDex or 0) - (o.Dex or 0)))
end
out(0, measure())
local index = 0
for _, raw in ipairs(readItems(ARGS.items)) do
  index = index + 1
  local ok, item = pcall(function() return new("Item"):Item(raw) end)
  if ok and item and item.base then
    build.itemsTab:AddItem(item, true)
    slot:SetSelItemId(item.id)
    out(index, measure())
  end
end
