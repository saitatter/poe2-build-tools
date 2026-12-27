-- An item and its corrupted versions, measured in its slot. ARGS: [item=<text>] [slot] [socket=<augment for the extra socket>]
-- [conditions] [skill] [off] [boss]. Without item= the worn item is used.
-- Lines: "item", slot, name, corrupted (0/1), sockets   "same", buildNumbers()
--        "enchant", text, buildNumbers()     every corrupted enchantment the base can get, at a middle roll
--        "without", modifier, buildNumbers()  one explicit modifier removed
--        "socket", augment, buildNumbers()
prepare()
local item, slot
if ARGS.item then
  item = new("Item"):Item(ARGS.item)
  assert(item and item.base, "PoB could not read this item (unknown base type, or the text is incomplete)")
  for _, name in ipairs(itemSlots()) do
    if not slot and (not ARGS.slot or ARGS.slot == name) and build.itemsTab:IsItemValidForSlot(item, name) then slot = name end
  end
  assert(slot, item.baseName .. " cannot be worn in " .. (ARGS.slot or "any slot"))
  build.itemsTab:AddItem(item, true)
  build.itemsTab.slots[slot]:SetSelItemId(item.id)
else
  slot = assert(ARGS.slot, "give an item or a slot")
  item = assert(build.itemsTab.slots[slot] and build.itemsTab.items[build.itemsTab.slots[slot].selItemId], "nothing is worn in " .. slot)
end
out(table.concat({ "item", slot, item.name, item.corrupted and 1 or 0, item.itemSocketCount or 0 }, "\t"))
local function clean(text) return (text:gsub("%s+", " ")) end
item:BuildAndParseRaw()
out("same\t" .. buildNumbers())

local function middle(text)
  return (text:gsub("%((%-?[%d%.]+)%-(%-?[%d%.]+)%)", function(a, b)
    local value = (tonumber(a) + tonumber(b)) / 2
    return tostring(text:find("%d%.%d") and value or math.floor(value + 0.5))
  end))
end
for _, mod in pairs(data.itemMods.Corruption or {}) do
  if item:GetModSpawnWeight(mod) > 0 then
    local added = {}
    for _, line in ipairs(mod) do added[#added + 1] = { line = middle(line), enchant = true } end
    for n, line in ipairs(added) do table.insert(item.enchantModLines, n, line) end
    item:BuildAndParseRaw()
    local text = {}
    for _, line in ipairs(added) do text[#text + 1] = clean(line.line) end
    out(table.concat({ "enchant", table.concat(text, " / "), buildNumbers() }, "\t"))
    for _ = 1, #added do table.remove(item.enchantModLines, 1) end
    item:BuildAndParseRaw()
  end
end
for n = 1, #item.explicitModLines do
  local line = table.remove(item.explicitModLines, n)
  item:BuildAndParseRaw()
  out(table.concat({ "without", clean(line.line), buildNumbers() }, "\t"))
  table.insert(item.explicitModLines, n, line)
  item:BuildAndParseRaw()
end
if ARGS.socket and (item.itemSocketCount or 0) > 0 then
  assert(data.itemMods.Runes[ARGS.socket], "PoB knows no augment called " .. ARGS.socket)
  item.itemSocketCount = item.itemSocketCount + 1
  item.sockets[#item.sockets + 1] = { group = 0 }
  item.runes[item.itemSocketCount] = ARGS.socket
  item:UpdateRunes()
  item:BuildAndParseRaw()
  out(table.concat({ "socket", ARGS.socket, buildNumbers() }, "\t"))
end
