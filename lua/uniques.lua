-- Every unique PoB knows, in each of its variants, worn in the given slots at a middle roll, with 20% quality and no augments. ARGS: slots=<Ring 1,Ring 2 | jewel>
-- [type=<kind of item, as PoB calls it>] level=<highest required level> [conditions] [skill] [off] [boss]
-- Of the jewel sockets only the one with the least valuable jewel is tried.
-- Lines: "base", buildNumbers()   "unique", slot, name, base, variant, the modifiers only this variant has (joined by \31),
--        number of modifiers PoB does not calculate, buildNumbers()
prepare()
local function clean(text) return (StripEscapes(text):gsub("%s+", " ")) end
local function unread(item)  -- lines of other variants are on the item too
  local count = 0
  for _, line in ipairs(item.explicitModLines) do if line.extra and item:CheckModLineVariant(line) then count = count + 1 end end
  return count
end
out("base\t" .. buildNumbers())
local slots, names = {}, {}
for _, name in ipairs(itemSlots()) do
  if (ARGS.slots == "jewel" and name:match("^Jewel")) or ("," .. ARGS.slots .. ","):find("," .. name .. ",", 1, true) then slots[#slots + 1] = name end
end
if ARGS.slots == "jewel" and #slots > 1 then
  local weakest, most
  for _, name in ipairs(slots) do
    local place = build.itemsTab.slots[name]
    local old = place.selItemId
    place:SetSelItemId(0)
    local left = quick().CombinedDPS or 0
    place:SetSelItemId(old)
    if not most or left > most then weakest, most = name, left end
  end
  slots = { weakest }
end
for name in pairs(launch.main.uniqueDB.list) do names[#names + 1] = name end
table.sort(names)
for _, name in ipairs(names) do
  local known = launch.main.uniqueDB.list[name]
  local fits = {}
  for _, slot in ipairs(slots) do if known.base and (not ARGS.type or known.type == ARGS.type) and build.itemsTab:IsItemValidForSlot(known, slot) then fits[#fits + 1] = slot end end
  if #fits > 0 and (known.requirements and known.requirements.level or 0) <= tonumber(ARGS.level) then
    local raw = known:BuildRaw()
    -- older versions of an item are variants too ("Pre 0.2.0"); a unique with hundreds of them (one per skill) is cut short
    local variants = {}
    local function add(number, group)
      local title = known.variantList[number]
      if title and not title:match("^Pre ") and #variants < 150 then variants[#variants + 1] = { number, title, group } end
    end
    if known:HasVariantGroups() then  -- several independent rolls: one is changed at a time, the others stay as PoB shows them
      for group in pairs(known.variantGroups) do
        for _, number in ipairs(known:GetVariantGroupOptions(group, false)) do add(number, group) end
      end
    else
      for number in ipairs(known.variantList or {}) do add(number) end
    end
    if #variants == 0 then variants[1] = {} end
    for _, variant in ipairs(variants) do
      local ok, item = pcall(function()
        local new = new("Item"):Item(raw)
        if variant[3] then new.variantGroupSelections[variant[3]] = variant[1] elseif variant[1] then new.variant = variant[1] end
        finish(new)
        return new
      end)
      if ok and item.base then
        build.itemsTab:AddItem(item, true)
        local own = {}
        for _, line in ipairs(item.explicitModLines) do
          if #variants > 1 and line.variantList and line.variantList[variant[1]] and item:CheckModLineVariant(line) then own[#own + 1] = clean(line.line) end
        end
        for _, slot in ipairs(fits) do
          local place = build.itemsTab.slots[slot]
          local old = place.selItemId
          local worn = build.itemsTab.items[old]
          if not (worn and worn.title == item.title) then
            place:SetSelItemId(item.id)
            out(table.concat({ "unique", slot, item.title or name, item.baseName, variant[2] or "", table.concat(own, "\31"), unread(item), buildNumbers() }, "\t"))
            place:SetSelItemId(old)
          end
        end
        build.itemsTab:DeleteItem(item)
      end
    end
  end
end
