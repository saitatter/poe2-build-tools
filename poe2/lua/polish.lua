-- What can be raised on the worn things without new items. ARGS: [conditions] [skill] [off] [boss]
-- Lines: "base", buildNumbers()
--        "gem", group, name, level, kind (skill or spirit), new level, buildNumbers()    every level the character can use
--        "quality", slot, item, quality now, buildNumbers()                         weapon or armour at 20%
--        "runeforge", slot, base, new base, id of the new base, buildNumbers()      same modifiers on the Runic Ward base
--        "catalyst", slot, item, quality now, catalyst, buildNumbers()              at 20%
prepare()
local function row(...) out(table.concat({ ... }, "\t") .. "\t" .. buildNumbers()) end
row("base")
for number, group in ipairs(build.skillsTab.socketGroupList) do
  for _, gem in ipairs(group.gemList) do
    local effect = gem.gemData and gem.gemData.grantedEffect
    if effect and not effect.support and group.enabled ~= false and effect.levels then
      local old = gem.level
      for level = old + 1, gem.gemData.naturalMaxLevel or 20 do
        local needs = effect.levels[level]
        if not needs or (needs.levelRequirement or 0) > build.characterLevel then break end
        gem.level = level
        build.skillsTab:ProcessSocketGroup(group)
        row("gem", number, gem.nameSpec, old, effect.skillTypes and effect.skillTypes[SkillType.HasReservation] and "spirit" or "skill", level)
      end
      gem.level = old
      build.skillsTab:ProcessSocketGroup(group)
    end
  end
end
for _, name in ipairs(itemSlots()) do
  local slot = build.itemsTab.slots[name]
  local item = build.itemsTab.items[slot.selItemId]
  if item and item.base and not item.corrupted then
    if item.base.weapon or item.base.armour then
      local old = item.quality or 0
      if old < 20 then
        item.quality = 20
        item:BuildAndParseRaw()
        row("quality", name, item.name, old)
        item.quality = old
        item:BuildAndParseRaw()
      end
      for _, craft in ipairs(data.runeforgingCrafts and data.runeforgingCrafts[item.baseName] or {}) do
        -- Runemastered bases are for uniques (guides, 2026-12-28; the ids of these bases say so too)
        local new = (item.rarity == "UNIQUE" or not craft.name:match("^Runemastered")) and runeforged(item, craft.baseTypeId)
        if new and (new.requirements.level or 0) <= build.characterLevel then
          slot:SetSelItemId(new.id)
          row("runeforge", name, item.baseName, craft.name, craft.baseTypeId)
          slot:SetSelItemId(item.id)
        end
      end
    elseif item.type == "Ring" or item.type == "Amulet" then
      local kind, old = item.catalyst, item.catalystQuality
      for number, catalyst in ipairs(CATALYSTS) do
        item.catalyst, item.catalystQuality = number, 20
        item:BuildAndParseRaw()
        row("catalyst", name, item.name, kind == number and old or 0, catalyst)
      end
      item.catalyst, item.catalystQuality = kind, old
      item:BuildAndParseRaw()
    end
  end
end
