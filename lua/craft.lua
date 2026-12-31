-- What an item is made of and what can roll on it. ARGS: item=<text> [slot] [runes=<names, comma separated>] [skill] [off]
--        [market=1: the item is for sale, so it need not fit a slot of the build; the slot and the worn item stay empty]
-- Lines: "item", slot, base, class, rarity, item level, corrupted (0/1)   "worn", name
--        "head", item text above its explicit modifiers (lines separated by \31)
--        "line", flags, text          an explicit modifier line
--        "affix", side, group, level, text (lines separated by \31), roll/other, tags (for catalysts)
--        "upgrade", side, group, level, text, name       essences that make a Magic item Rare
--        "essence", side, group, level, text, name       essences that change a Rare
--        "bloodforged", side, group, level, text            what a Bloodvial can add
--        "desecrated", side, group, level, text, lord (ulaman, amanamu, kurgal or "")
prepare()
local item = new("Item"):Item(ARGS.item)
assert(item and item.base, "PoB could not read this item (unknown base type, or the text is incomplete)")
local slot
for _, name in ipairs(itemSlots()) do
  if not slot and (not ARGS.slot or ARGS.slot == name) and build.itemsTab:IsItemValidForSlot(item, name) then slot = name end
end
assert(slot or ARGS.market, item.baseName .. " cannot be worn in " .. (ARGS.slot or "any slot"))

local function clean(line) return (line:gsub("\n", " ")) end
local lines = {}
for _, line in ipairs(item.explicitModLines) do
  local flags = {}
  for _, flag in ipairs({ "fractured", "desecrated", "crafted" }) do if line[flag] then flags[#flags + 1] = flag end end
  lines[#lines + 1] = "line\t" .. table.concat(flags, ",") .. "\t" .. clean(line.line)
end
item.explicitModLines = {}
finish(item)
local worn = slot and build.itemsTab.items[build.itemsTab.slots[slot].selItemId]
out(table.concat({ "item", slot or "", item.baseName, item.type, item.rarity, item.itemLevel or 0, item.corrupted and 1 or 0 }, "\t"))
out("worn\t" .. (worn and worn.name or "nothing"))
out("head\t" .. (item:BuildRaw():gsub("\n", "\31")))
for _, line in ipairs(lines) do out(line) end

local function affix(kind, mod, ...)
  if mod.type == "Prefix" or mod.type == "Suffix" then
    local text = {}
    for _, line in ipairs(mod) do text[#text + 1] = (line:gsub("\n", "\31")) end
    out(table.concat({ kind, mod.type, mod.group, mod.level, table.concat(text, "\31"), ... }, "\t"))
  end
end
for _, mod in pairs(item.affixes or {}) do
  if item:GetModSpawnWeight(mod) > 0 then affix("affix", mod, "roll", table.concat(mod.modTags or {}, ",")) end
end
-- desecrated and essence modifiers cannot roll with an orb, but the item may have one
for _, name in ipairs({ "Item", "Veiled", "Desecrated" }) do
  for _, mod in pairs(data.itemMods[name] or {}) do
    if item:GetModSpawnWeight(mod) <= 0 or name ~= "Item" then affix("affix", mod, "other") end
  end
end
for _, mod in pairs(data.itemMods.Desecrated) do
  if item:GetModSpawnWeight(mod) > 0 then
    local tags, lord = "," .. table.concat(mod.modTags or {}, ",") .. ",", ""
    for _, name in ipairs({ "ulaman", "amanamu", "kurgal" }) do if tags:find("," .. name .. "_mod,", 1, true) then lord = name end end
    affix("desecrated", mod, lord)
  end
end
for _, mod in pairs(data.itemMods.Bloodmarked or {}) do
  if item:GetModSpawnWeight(mod) > 0 then affix("bloodforged", mod) end
end
for _, essence in pairs(data.essences) do
  local mod = essence.mods[item.type] and data.itemMods.Item[essence.mods[item.type]]
  if mod and (essence.name:match("^Perfect") or essence.name:match("Hysteria$") or essence.name:match("Horror$")) then
    affix("essence", mod, essence.name)
  elseif mod then
    affix("upgrade", mod, essence.name)
  end
end
