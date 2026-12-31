-- Items as they would be after everything that can surely be done to them: quality, catalysts, augments, the instilled notable, runeforging.
-- ARGS: items=<file, texts separated by \30> slot=<one slot> prices=<file: one text of "name<TAB>exalted" lines> most=<exalted for one item>
--       point=<exalted that a point of score is worth> weight=<EHP weight> [notables=<file: "name<TAB>exalted" lines>] [skill] [off] [boss]
-- The worn item is number 0 and gets the same treatment, so that the comparison is fair.
-- Lines: "final", number, exalted, what was done (joined by "; "), the item text (lines joined by \31)
prepare()
local slot = assert(build.itemsTab.slots[ARGS.slot], "unknown slot: " .. tostring(ARGS.slot))
local worn = build.itemsTab.items[slot.selItemId]
local most, point, weight = tonumber(ARGS.most), tonumber(ARGS.point), tonumber(ARGS.weight)
local function priceList(path)
  local found = {}
  for _, text in ipairs(path and readItems(path) or {}) do
    for name, price in text:gmatch("([^\t\n]+)\t([%d%.]+)") do found[name] = tonumber(price) end
  end
  return found
end
local known, notables = priceList(ARGS.prices), priceList(ARGS.notables)
local function priceOf(name) return known[name:lower()] end

local base = quick()
local function lack(o)
  local sum = 0
  for _, r in ipairs({ "FireResist", "ColdResist", "LightningResist" }) do sum = sum + math.max(0, (base[r] or 0) - (o[r] or 0)) end
  return 2 * sum + 3 * math.max(0, missingAttributes(o) - missingAttributes(base))
    + math.max(0, math.min(0, base.SpiritUnreserved or 0) - (o.SpiritUnreserved or 0))
end
-- damage % + weight x EHP % against the build as it is, minus what breaks: a rune that mends a resistance is worth more than damage
local function worth()
  local o = quick()
  local damage = (base.CombinedDPS or 0) > 0 and (o.CombinedDPS / base.CombinedDPS - 1) * 100 or 0
  return damage + weight * (o.TotalEHP / base.TotalEHP - 1) * 100 - lack(o)
end

-- an augment that only one of can be worn, and that another item already has
local taken = {}
for _, name in ipairs(itemSlots()) do
  local other = name ~= ARGS.slot and build.itemsTab.items[build.itemsTab.slots[name].selItemId]
  for i = 1, other and other.itemSocketCount or 0 do taken[other.runes[i] or "None"] = true end
end
-- an extra arrow or projectile counts as nothing in PoB: such an augment stays, and a new item gets it as well
local function extra(item, name)
  for _, line in ipairs((augmentEffect(item, data.itemMods.Runes[name or "None"]))) do
    if line:match("additional Arrow") or line:match("additional Projectile") then return true end
  end
  return false
end
local kept
for i = 1, worn and worn.itemSocketCount or 0 do if extra(worn, worn.runes[i]) then kept = worn.runes[i] end end
local shortlist  -- augments worth trying, found on the first item with a socket; every other item tries only these

local function finishItem(number, item)
  local spent, done = 0, {}
  local now = worth()
  local function better(gain, price) return spent + price <= most and gain - price / point > 0.05 end
  local function take(text, price, value)
    spent, now = spent + price, value
    done[#done + 1] = text
  end
  local gear = item.base.weapon or item.base.armour
  if not item.corrupted and gear and (item.quality or 0) < 20 then
    local orb = item.base.weapon and "Blacksmith's Whetstone" or "Armourer's Scrap"
    local old = item.quality or 0
    local price = (20 - old) * (priceOf(orb) or 0)
    item.quality = 20
    item:BuildAndParseRaw()
    local value = worth()
    if better(value - now, price) then take("20% quality", price, value) else item.quality = old; item:BuildAndParseRaw() end
  end
  if not item.corrupted and (item.type == "Ring" or item.type == "Amulet") then
    local kind, quality, best = item.catalyst, item.catalystQuality, nil
    for n, name in ipairs(CATALYSTS) do
      local price = priceOf(name .. " Catalyst")
      if price and not (kind == n and (quality or 0) >= 20) then
        item.catalyst, item.catalystQuality = n, 20
        item:BuildAndParseRaw()
        local value = worth()
        local cost = price * (kind == n and 20 - (quality or 0) or 20)
        if better(value - now, cost) and (not best or value - cost / point > best.value - best.cost / point) then best = { n = n, name = name, value = value, cost = cost } end
      end
    end
    item.catalyst, item.catalystQuality = best and best.n or kind, best and 20 or quality
    item:BuildAndParseRaw()
    if best then take(best.name .. " Catalysts to 20%", best.cost, best.value) end
  end
  if not item.corrupted and (item.itemSocketCount or 0) > 0 then
    local function put(place, name)
      item.runes[place] = name
      item:UpdateRunes()
      item:BuildAndParseRaw()
    end
    local own = false
    for place = 1, item.itemSocketCount do own = own or extra(item, item.runes[place]) end
    if kept and not own and (not priceOf(kept) or spent + priceOf(kept) > most) then
      done[#done + 1] = "WITHOUT the extra arrow you have now, which PoB does not count"
    elseif kept and not own then
      local place = 1
      for n = item.itemSocketCount, 1, -1 do if (item.runes[n] or "None") == "None" then place = n end end
      put(place, kept)
      take(kept .. " (the extra arrow you have now, which PoB does not count)", priceOf(kept), worth())
    end
    if not shortlist then
      local rows, before = {}, item.runes[1]
      put(1, "None")
      local empty = worth()
      for name, rune in pairs(data.itemMods.Runes) do
        local lines, level, limited = augmentEffect(item, rune)
        if #lines > 0 and level <= build.characterLevel and priceOf(name) and priceOf(name) <= most and not (limited and taken[name]) then
          put(1, name)
          rows[#rows + 1] = { name = name, net = worth() - empty - priceOf(name) / point, limited = limited }
        end
      end
      put(1, before)
      table.sort(rows, function(a, b) if a.net ~= b.net then return a.net > b.net end return a.name < b.name end)
      shortlist = {}
      for n, row in ipairs(rows) do
        -- the cheap resistance runes stay in: another item may need them
        if n <= 12 or row.name:match("^Greater %a+ Rune$") and (row.name:match("Desert") or row.name:match("Glacial") or row.name:match("Storm")) then shortlist[#shortlist + 1] = row end
      end
    end
    for place = 1, item.itemSocketCount do
      local before, best = item.runes[place], nil
      for _, row in ipairs(extra(item, before) and {} or shortlist) do
        local again = false
        for other = 1, item.itemSocketCount do again = again or (row.limited and other ~= place and item.runes[other] == row.name) end
        if row.name ~= before and not again then
          put(place, row.name)
          local value = worth()
          if better(value - now, priceOf(row.name)) and (not best or value - priceOf(row.name) / point > best.net) then
            best = { name = row.name, value = value, net = value - priceOf(row.name) / point }
          end
        end
      end
      put(place, best and best.name or before)
      if best then
        local text = best.name
        if before and before ~= "None" then
          -- an old augment that is worth nothing here may do something PoB does not count, or only under a condition
          put(place, "None")
          local silent = math.abs(worth() - now) < 0.05
          put(place, best.name)
          text = text .. " in place of " .. before .. (silent and " (CHECK its text first: PoB counts nothing for the old one, or only under a condition)" or "")
        end
        take(text, priceOf(best.name), best.value)
      end
    end
  end
  if not item.corrupted and item.type == "Amulet" and next(notables) then
    local function instill(name)
      for i = #item.enchantModLines, 1, -1 do if item.enchantModLines[i].line:match("^Allocates ") then table.remove(item.enchantModLines, i) end end
      if name then table.insert(item.enchantModLines, 1, { line = "Allocates " .. name, enchant = true }) end
      item:BuildAndParseRaw()
      build.buildFlag = true
      recalc()  -- allocates the notable
    end
    local before, best
    for _, line in ipairs(item.enchantModLines) do before = before or line.line:match("^Allocates (.+)$") end
    for name, price in pairs(notables) do
      if name ~= before then
        instill(name)
        local value = worth()
        if better(value - now, price) and (not best or value - price / point > best.net) then best = { name = name, price = price, value = value, net = value - price / point } end
      end
    end
    instill(best and best.name or before)
    if best then take("instilled " .. best.name, best.price, best.value) end
  end
  if not item.corrupted and gear then
    for _, craft in ipairs(data.runeforgingCrafts and data.runeforgingCrafts[item.baseName] or {}) do
      local forged = (item.rarity == "UNIQUE" or not craft.name:match("^Runemastered")) and runeforged(item, craft.baseTypeId)
      if forged and (forged.requirements.level or 0) <= build.characterLevel then
        slot:SetSelItemId(forged.id)
        local value = worth()
        if better(value - now, 0) then item = forged; take("runeforged (Verisium)", 0, value) end
        slot:SetSelItemId(item.id)
      end
    end
  end
  out(table.concat({ "final", number, string.format("%.2f", spent), table.concat(done, "; "), (item:BuildRaw():gsub("\n", "\31")) }, "\t"))
end

local texts = readItems(ARGS.items)
for number = 0, #texts do
  local raw = number == 0 and worn and worn:BuildRaw() or texts[number]
  local ok, item = pcall(function() return new("Item"):Item(raw) end)
  if raw and ok and item and item.base then
    build.itemsTab:AddItem(item, true)
    if build.itemsTab:IsItemValidForSlot(item, ARGS.slot) then
      slot:SetSelItemId(item.id)
      finishItem(number, item)
      slot:SetSelItemId(worn and worn.id or 0)
    end
  end
end
