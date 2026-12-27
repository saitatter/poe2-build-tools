prepare()
local items, index = {}, 0
for _, raw in ipairs(readItems(ARGS.items)) do
  index = index + 1
  local ok, item = pcall(function() return new("Item"):Item(raw) end)
  if ok and item and item.base then build.itemsTab:AddItem(item, true); items[index] = item.id end
end
local slots = { build.itemsTab.slots["Ring 1"], build.itemsTab.slots["Ring 2"] }
local worn = { slots[1].selItemId, slots[2].selItemId }
local function measure()
  build.buildFlag = true
  local o = recalc()
  local short = math.max(0, math.max(o.ReqDex or 0, tonumber(ARGS.mindex) or 0) - (o.Dex or 0))
    + math.max(0, (o.ReqStr or 0) - (o.Str or 0)) + math.max(0, (o.ReqInt or 0) - (o.Int or 0))
  return string.format("%.1f\t%.1f\t%d\t%d\t%d\t%d\t%d\t%.0f\t%.0f\t%.0f", o.CombinedDPS or 0, o.TotalEHP or 0,
    o.FireResist or 0, o.ColdResist or 0, o.LightningResist or 0, o.ChaosResist or 0, short, o.Life or 0,
    o.Dex or 0, o.ManaUnreserved or 0)
end
for n = 1, 2 do
  local item = build.itemsTab.items[worn[n]]
  out("worn", n, item and item.title or "nothing")
end
for pair in ARGS.pairs:gmatch("[^,]+") do
  local a, b = pair:match("(%d+)%-(%d+)")
  local ids = { tonumber(a), tonumber(b) }
  local ok = true
  for n = 1, 2 do
    local id = ids[n] == 0 and worn[n] or items[ids[n]]
    if id then slots[n]:SetSelItemId(id) else ok = false end
  end
  if ok then out(pair, measure()) end
end
