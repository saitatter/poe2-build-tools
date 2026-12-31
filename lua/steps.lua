-- One change of the build for together.lua and apply.lua. note(kind, text): called with what is worth saying about the change.
--   level, gem, new level   |   gear quality, slot   |   runeforge, slot, id of the new base   |   catalyst, slot, name
--   passives, ids to take, ids to refund   |   instill, notable   |   quality, gem   |   augment, slot, "socket name"
--   item, slot or "", item text   |   take, passive   |   refund, passive   |   supports, skill, names joined by ","
--   skill, name, level or ""   |   off, skill   |   on, skill
local note = ...
local used = {}
local spec = build.spec
local function ids(text, use) for id in text:gmatch("%d+") do use(spec.nodes[tonumber(id)]) end end
local function wornIn(name)
  local slot = build.itemsTab.slots[name]
  return assert(slot and build.itemsTab.items[slot.selItemId], "nothing is worn in " .. name)
end
local function groupOf(name)
  for _, group in ipairs(build.skillsTab.socketGroupList) do
    if group.gemList[1] and group.gemList[1].nameSpec == name then return group end
  end
  error("skill not found in this build: " .. name)
end
local function newGem(name, support)
  for _, gem in pairs(data.gems) do
    local e = gem.grantedEffect
    if gem.name:lower() == name:lower() and e and not e.support == not support and not e.fromTree and not e.fromItem then
      return { gemId = gem.id, nameSpec = gem.name, skillId = e.id, level = support and gem.naturalMaxLevel or 1, quality = 0, enabled = true, count = 1,
        enableGlobal1 = true, enableGlobal2 = true }, gem
    end
  end
  error("PoB knows no " .. (support and "support" or "skill") .. " gem called " .. name)
end
-- the passive of this name: allocated, or the one with the fewest points on the way
local function passive(name, allocated)
  local best
  for _, node in pairs(spec.nodes) do
    if node.dn and node.dn:lower() == name:lower() and node.type ~= "Normal" and not node.alloc == not allocated and (allocated or node.path)
        and (not best or not allocated and #node.path < #best.path) then best = node end
  end
  return assert(best, (allocated and "this passive is not allocated: " or "no way to a passive called ") .. name)
end
local function gemsOf(name, change)
  local found
  for _, group in ipairs(build.skillsTab.socketGroupList) do
    for _, gem in ipairs(group.gemList) do if gem.nameSpec == name then change(gem); found = true end end
    build.skillsTab:ProcessSocketGroup(group)
  end
  assert(found, "no gem of this build is called " .. name)
end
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
    local amulet, recipe = wornIn("Amulet")
    for _, node in pairs(spec.nodes) do if node.recipe and node.dn == first then recipe = node.recipe end end
    assert(recipe, "no notable called " .. first .. " can be instilled")
    note("recipe", table.concat(recipe, "+"))
    for i = #amulet.enchantModLines, 1, -1 do
      if amulet.enchantModLines[i].line:match("^Allocates ") then table.remove(amulet.enchantModLines, i) end
    end
    table.insert(amulet.enchantModLines, 1, { line = "Allocates " .. first, enchant = true })
    amulet:BuildAndParseRaw()
  elseif kind == "quality" then
    gemsOf(first, function(gem) gem.quality = 20 end)
  elseif kind == "augment" then
    local item, place, name = wornIn(first), second:match("^(%d+) (.*)$")
    assert(data.itemMods.Runes[name], "PoB knows no augment called " .. name)
    assert(tonumber(place) <= (item.itemSocketCount or 0), item.name .. " has only " .. (item.itemSocketCount or 0) .. " sockets")
    item.runes[tonumber(place)] = name
    item:UpdateRunes()
    item:BuildAndParseRaw()
  elseif kind == "level" then
    gemsOf(first, function(gem) gem.level = tonumber(second) end)
  elseif kind == "gear quality" or kind == "catalyst" then
    local item = wornIn(first)
    if kind == "catalyst" then
      local known
      for number, name in ipairs(CATALYSTS) do if name == second then item.catalyst, item.catalystQuality, known = number, 20, true end end
      assert(known, "no catalyst is called " .. second .. ": use one of " .. table.concat(CATALYSTS, ", "))
    else
      item.quality = 20
    end
    item:BuildAndParseRaw()
  elseif kind == "runeforge" then
    local slot = build.itemsTab.slots[first]
    slot:SetSelItemId(assert(runeforged(build.itemsTab.items[slot.selItemId], second), "PoB could not runeforge " .. first).id)
  elseif kind == "item" then
    local ok, item = pcall(function() return new("Item"):Item(second) end)
    assert(ok and item and item.base, "PoB could not read this item: " .. second:sub(1, 80))
    build.itemsTab:AddItem(item, true)
    local slot
    for _, name in ipairs(itemSlots()) do
      if not slot and not used[name] and (first == "" or first == name) and build.itemsTab:IsItemValidForSlot(item, name) then slot = name end
    end
    assert(slot, item.name .. " does not fit " .. (first ~= "" and first or "any free equipment slot"))
    used[slot] = true
    local old = build.itemsTab.items[build.itemsTab.slots[slot].selItemId]
    build.itemsTab.slots[slot]:SetSelItemId(item.id)
    note("says", slot .. ", instead of " .. (old and old.name or "nothing"))
    for _, line in ipairs(unreadLines(item)) do note("says", "PoB does not count: " .. line) end
  elseif kind == "take" then
    local node = passive(first, false)
    local count = 0
    for _, step in ipairs(node.path) do if not step.alloc then count = count + 1 end end
    spec:AllocNode(node)
    spec:BuildAllDependsAndPaths()
    note("points", count)
  elseif kind == "refund" then
    local node, count = passive(first, true), 0
    local gone = {}
    for _, other in ipairs(node.depends or {}) do
      if other.alloc then count = count + 1 end
      if other ~= node and other.type ~= "Normal" then gone[#gone + 1] = other.dn end
    end
    spec:DeallocNode(node)
    spec:BuildAllDependsAndPaths()
    note("points", -count)
    if #gone > 0 then note("says", "also loses " .. table.concat(gone, ", ")) end
  elseif kind == "supports" then
    local group = groupOf(first)
    local gems = { group.gemList[1] }
    for name in second:gmatch("[^,]+") do
      local gem, known = newGem(name:match("^%s*(.-)%s*$"), true)
      gems[#gems + 1] = gem
      if #unmappedStats(known.grantedEffect) > 0 then note("says", "PoB does not count all of " .. gem.nameSpec) end
    end
    group.gemList = gems
    build.skillsTab:ProcessSocketGroup(group)
    for _, conflict in ipairs(supportConflicts(group)) do note("says", conflict) end
  elseif kind == "skill" then
    local gem, known = newGem(first, false)
    local base, e = recalc(), known.grantedEffect
    local level
    for n = 1, 20 do
      local needs = e.levels[n] and (e.levels[n].levelRequirement or 0)
      if needs and needs <= build.characterLevel and calcLib.getGemStatRequirement(needs, known.reqStr, false) <= base.Str
          and calcLib.getGemStatRequirement(needs, known.reqDex, false) <= base.Dex
          and calcLib.getGemStatRequirement(needs, known.reqInt, false) <= base.Int then level = n end
    end
    gem.level = tonumber(second) or assert(level, "the attributes are too low for " .. gem.nameSpec)
    local group = { enabled = true, gemList = { gem } }
    build.skillsTab:ProcessSocketGroup(group)
    table.insert(build.skillsTab.socketGroupList, group)
    note("says", "level " .. gem.level)
    if #unmappedStats(e) > 0 then note("says", "PoB does not count all of it") end
  elseif kind == "off" or kind == "on" then
    groupOf(first).enabled = kind == "on"
  else
    error("unknown step " .. kind)
  end
end
return apply
