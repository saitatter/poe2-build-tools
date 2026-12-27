-- What an item asks for, what the character has, and what single changes would add.
-- ARGS: [items=<file: "slot or empty line" then item text>] [runes=<names, comma separated>] [skill] [off] [boss]
-- Lines: "slot", slot, item name (with items=)
--        "have", attribute, amount, required, required by the item alone
--        "base", buildNumbers()
--        "node", id, attribute, nearest allocated notable       attribute passives that can be switched
--        "switch", from, to, count, buildNumbers()              the first count nodes of from, switched to another attribute
--        "rune", slot, socket, augment in it, new augment, buildNumbers()
--        "empty", attribute, amount with the slot empty, amount with the amulet off as well (with items=)
prepare()
local names = { "Str", "Dex", "Int" }
local slot, item
if ARGS.items then
  local wanted, text = readItems(ARGS.items)[1]:match("^([^\n]*)\n(.*)$")
  item = new("Item"):Item(text)
  assert(item and item.base, "PoB could not read this item (unknown base type, or the text is incomplete)")
  build.itemsTab:AddItem(item, true)
  for _, name in ipairs(itemSlots()) do
    if not slot and (wanted == "" or wanted == name) and build.itemsTab:IsItemValidForSlot(item, name) then slot = name end
  end
  assert(slot, item.name .. " does not fit " .. (wanted ~= "" and wanted or "any equipment slot"))
end
local function attributes()
  build.buildFlag = true
  local o = recalc()
  return { Str = o.Str, Dex = o.Dex, Int = o.Int }
end
if slot then
  build.itemsTab.slots[slot]:SetSelItemId(item.id)
  out("slot\t" .. slot .. "\t" .. item.name)
end
local base = buildNumbers()
local o = build.calcsTab.mainOutput
for _, a in ipairs(names) do
  local own = item and item.requirements[a:lower() .. "Mod"] or 0
  out(table.concat({ "have", a, o[a], neededAttribute(o, a), own }, "\t"))
end
out("base\t" .. base)

local spec, kinds = build.spec, { Str = {}, Dex = {}, Int = {} }
for id, node in pairs(spec.allocNodes) do
  if node.isAttribute then
    for _, a in ipairs(names) do
      if (node.dn or ""):sub(1, 3) == a then table.insert(kinds[a], id) end
    end
  end
end
local function near(node)
  local best, name = math.huge, "?"
  for _, other in pairs(spec.allocNodes) do
    if other.type == "Notable" and not other.ascendancyName and other.x and node.x then
      local d = (other.x - node.x) ^ 2 + (other.y - node.y) ^ 2
      if d < best then best, name = d, other.dn end
    end
  end
  return name
end
for _, a in ipairs(names) do
  table.sort(kinds[a])
  for _, id in ipairs(kinds[a]) do out(table.concat({ "node", id, a, near(spec.nodes[id]) }, "\t")) end
end
for from, a in ipairs(names) do
  -- every node is worth 5; one more than can be spared is of no use
  local spare = math.min(#kinds[a], math.floor((o[a] - neededAttribute(o, a)) / 5))
  for to, b in ipairs(names) do
    if a ~= b then
      for n = 1, spare do
        spec:SwitchAttributeNode(kinds[a][n], to)
        spec:BuildAllDependsAndPaths()
        out(table.concat({ "switch", a, b, n, buildNumbers() }, "\t"))
      end
      for n = 1, spare do spec:SwitchAttributeNode(kinds[a][n], from) end
      spec:BuildAllDependsAndPaths()
    end
  end
end

for _, name in ipairs(itemSlots()) do
  local worn = build.itemsTab.items[build.itemsTab.slots[name].selItemId]
  if worn and not worn.corrupted then
    for i = 1, worn.itemSocketCount or 0 do
      local before = worn.runes[i] or "None"
      for rune in (ARGS.runes or ""):gmatch("[^,]+") do
        if rune ~= before then
          worn.runes[i] = rune
          worn:UpdateRunes()
          worn:BuildAndParseRaw()
          out(table.concat({ "rune", name, i, before, rune, buildNumbers() }, "\t"))
        end
      end
      worn.runes[i] = before
      worn:UpdateRunes()
      worn:BuildAndParseRaw()
    end
  end
end
-- last, because a bow skill does not come back to life after its bow was taken off
if slot then
  build.itemsTab.slots[slot]:SetSelItemId(0)
  local empty = attributes()
  build.itemsTab.slots["Amulet"]:SetSelItemId(0)
  local bare = attributes()
  for _, a in ipairs(names) do out(table.concat({ "empty", a, empty[a], bare[a] }, "\t")) end
end
