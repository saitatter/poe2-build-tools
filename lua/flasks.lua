local function show(label, item)
  local d = item and item.flaskData
  if not d then return end
  out(label, d.lifeTotal or 0, d.manaTotal or 0, d.duration or 0, d.instantPerc or 0, d.chargesUsed or 0,
    d.chargesMax or 0, d.gainMod or 1)
end
for _, name in ipairs({ "Flask 1", "Flask 2" }) do
  local slot = build.itemsTab.slots[name]
  show(name == "Flask 1" and "now_life" or "now_mana", build.itemsTab.items[slot.selItemId])
end
local index = 0
for _, raw in ipairs(readItems(ARGS.items)) do
  index = index + 1
  local ok, item = pcall(function() return new("Item"):Item(raw) end)
  if ok then show(tostring(index), item) end
end
