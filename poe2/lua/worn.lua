-- The worn Rare items as text, one line per modifier with what it is in brackets, the way crafting.study() reads an item. ARGS: none
-- Lines: "=====" slot, then the text. A corrupted item ends with the line "Corrupted".
prepare()
for _, name in ipairs(itemSlots()) do
  local place = build.itemsTab.slots[name]
  local item = place and build.itemsTab.items[place.selItemId]
  if item and item.rarity == "RARE" and item.base then
    out("=====" .. name)
    out("Rarity: Rare\n" .. item.title .. "\n" .. item.baseName .. "\n--------\nItem Level: " .. (item.itemLevel or 0))
    if (item.quality or 0) > 0 then out("Quality: +" .. item.quality .. "%") end
    if #item.sockets > 0 then out("Sockets: " .. string.rep("S ", #item.sockets)) end
    local function put(lines, tag)
      out("--------")
      for _, line in ipairs(lines or {}) do
        local text = line.range and itemLib.applyRange(line.line, line.range, line.valueScalar) or line.line
        for _, flag in ipairs({ "desecrated", "fractured", "crafted" }) do if line[flag] then tag = (tag or "") .. " (" .. flag .. ")" end end
        out(text .. (tag or ""))
        tag = tag and tag:match("^ %((implicit)%)") and " (implicit)" or tag and tag:match("^ %((rune)%)") and " (rune)" or tag and tag:match("^ %((enchant)%)") and " (enchant)" or nil
      end
    end
    put(item.enchantModLines, " (enchant)")
    put(item.runeModLines, " (rune)")
    put(item.implicitModLines, " (implicit)")
    put(item.explicitModLines)
    if item.corrupted then out("--------\nCorrupted") end
  end
end
