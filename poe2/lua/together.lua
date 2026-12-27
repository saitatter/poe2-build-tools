-- Changes of different kinds, added one after another and measured together.
-- ARGS: steps=<file of "kind<TAB>value<TAB>value", see readItems()> [conditions] [skill] [off] [boss]
--   level, gem, new level   |   gear quality, slot   |   runeforge, slot, id of the new base   |   catalyst, slot, name
--   passives, ids to take, ids to refund   |   instill, notable   |   quality, gem   |   augment, slot, "socket name"
-- Lines: index (0 = as it is), buildNumbers()
prepare()
local spec = build.spec
local function ids(text, use) for id in text:gmatch("%d+") do use(spec.nodes[tonumber(id)]) end end
local function apply(kind, first, second)
  if kind == "passives" then
    ids(second, function(node) if node.alloc then spec:DeallocNode(node) end end)
    spec:BuildAllDependsAndPaths()
    -- a path is taken from its start, so go over the list until nothing is left to take
    for _ = 1, 10 do
      ids(first, function(node)
        local touches = false
        for _, other in ipairs(node.linked) do touches = touches or other.alloc end
        if not node.alloc and touches then spec:AllocNode(node); spec:BuildAllDependsAndPaths() end
      end)
    end
    ids(first, function(node) assert(node.alloc, "PoB could not take the passive " .. node.dn) end)
  elseif kind == "instill" then
    local amulet = assert(build.itemsTab.items[build.itemsTab.slots["Amulet"].selItemId], "no amulet is worn")
    for i = #amulet.enchantModLines, 1, -1 do
      if amulet.enchantModLines[i].line:match("^Allocates ") then table.remove(amulet.enchantModLines, i) end
    end
    table.insert(amulet.enchantModLines, 1, { line = "Allocates " .. first, enchant = true })
    amulet:BuildAndParseRaw()
  elseif kind == "quality" then
    for _, group in ipairs(build.skillsTab.socketGroupList) do
      for _, gem in ipairs(group.gemList) do if gem.nameSpec == first then gem.quality = 20 end end
      build.skillsTab:ProcessSocketGroup(group)
    end
  elseif kind == "augment" then
    local item = build.itemsTab.items[build.itemsTab.slots[first].selItemId]
    local place, name = second:match("^(%d+) (.*)$")
    item.runes[tonumber(place)] = name
    item:UpdateRunes()
    item:BuildAndParseRaw()
  elseif kind == "level" then
    for _, group in ipairs(build.skillsTab.socketGroupList) do
      for _, gem in ipairs(group.gemList) do if gem.nameSpec == first then gem.level = tonumber(second) end end
      build.skillsTab:ProcessSocketGroup(group)
    end
  elseif kind == "gear quality" or kind == "catalyst" then
    local item = build.itemsTab.items[build.itemsTab.slots[first].selItemId]
    if kind == "catalyst" then
      for number, name in ipairs(CATALYSTS) do if name == second then item.catalyst, item.catalystQuality = number, 20 end end
    else
      item.quality = 20
    end
    item:BuildAndParseRaw()
  elseif kind == "runeforge" then
    local slot = build.itemsTab.slots[first]
    slot:SetSelItemId(assert(runeforged(build.itemsTab.items[slot.selItemId], second), "PoB could not runeforge " .. first).id)
  else
    error("unknown step " .. kind)
  end
end
out("0\t" .. buildNumbers())
for index, text in ipairs(readItems(ARGS.steps)) do
  local kind, first, second = text:match("^([^\t]*)\t([^\t]*)\t?(.*)$")
  apply(kind, first, second)
  out(index .. "\t" .. buildNumbers())
end
