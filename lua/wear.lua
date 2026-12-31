-- Put items and augments on and save the build as a new file; the build it came from is not changed.
-- ARGS: out=<new .xml> [items=<file: entries separated by \30, each "slot or empty line" then item text>]
--       [augments=<file: entries "slot<TAB>socket<TAB>name">]
-- Lines: "worn", slot, item, instead of   "augment", slot, socket, augment, instead of
local used = {}
for n, raw in ipairs(ARGS.items and readItems(ARGS.items) or {}) do
  local wanted, text = raw:match("^([^\n]*)\n(.*)$")
  local ok, item = pcall(function() return new("Item"):Item(text) end)
  assert(ok and item and item.base, "PoB could not read item " .. n)
  build.itemsTab:AddItem(item, true)
  local slot
  for _, name in ipairs(itemSlots()) do
    if not slot and not used[name] and (wanted == "" or wanted == name) and build.itemsTab:IsItemValidForSlot(item, name) then slot = name end
  end
  assert(slot, item.name .. " does not fit " .. (wanted ~= "" and wanted or "any free equipment slot"))
  used[slot] = true
  local old = build.itemsTab.items[build.itemsTab.slots[slot].selItemId]
  build.itemsTab.slots[slot]:SetSelItemId(item.id)
  out(table.concat({ "worn", slot, item.name, old and old.name or "nothing" }, "\t"))
end
for _, raw in ipairs(ARGS.augments and readItems(ARGS.augments) or {}) do
  local slot, place, name = raw:match("^(.-)\t(%d+)\t(.*)$")
  place = tonumber(place)
  local item = build.itemsTab.slots[slot] and build.itemsTab.items[build.itemsTab.slots[slot].selItemId]
  assert(item, "nothing is worn in " .. slot)
  assert(data.itemMods.Runes[name], "PoB knows no augment called " .. name)
  assert(place <= (item.itemSocketCount or 0), item.name .. " has only " .. (item.itemSocketCount or 0) .. " sockets")
  local old = item.runes[place] or "None"
  item.runes[place] = name
  item:UpdateRunes()
  item:BuildAndParseRaw()
  out(table.concat({ "augment", slot, place, name, old }, "\t"))
end
build.buildFlag = true
recalc()
local file = assert(io.open(ARGS.out, "wb"))
file:write((assert(build:SaveDB("file"), "PoB could not serialise the build")))
file:close()
