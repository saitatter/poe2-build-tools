-- Every skill of the build side by side, one line per part that deals damage. ARGS: [loadout] [off] [boss] [conditions]
-- Lines: "skill", group, holder (the skill it sits in, or ""), name, part, DPS, uses per second, mana per second, mana per use, Runic Ward per use,
--        projectiles, chains, forks, pierces, area radius, supports PoB does not calculate (joined by ", ")
prepare()
recalc()
local function round(value) return string.format("%.2f", tonumber(value) or 0) end
for index, group in ipairs(build.skillsTab.socketGroupList) do
  local first = group.gemList[1]
  if group.enabled ~= false and first and first.gemData then
    build.mainSocketGroup = index
    local hidden = {}
    for _, gem in ipairs(group.gemList) do
      local e = gem.gemData and gem.gemData.grantedEffect
      if e and e.support and gem.enabled ~= false and #unmappedStats(e) > 0 then hidden[#hidden + 1] = gem.nameSpec end
    end
    local seen = {}
    for n = 1, #(group.displaySkillList or {}) do
      group.mainActiveSkill = n
      local _, env = quick()
      local skill = env.player.mainSkill
      local effect = skill and skill.activeEffect
      local source = effect and effect.srcInstance
      for part, set in ipairs(effect and effect.grantedEffect.statSets or {}) do
        local kept = source and source.statSet
        if source then
          source.statSet = {}
          for k, v in pairs(kept or {}) do source.statSet[k] = v end
          source.statSet[effect.grantedEffect.id] = part
        end
        local o, now = quick()
        local damage = o.CombinedDPS or o.TotalDPS or 0
        local key = effect.grantedEffect.name .. "|" .. part
        if damage > 0 and (part == 1 or source) and not seen[key] then
          seen[key] = true
          local name = effect.grantedEffect.name
          out(table.concat({ "skill", index, name ~= first.nameSpec and first.nameSpec or "", name, set.label ~= name and set.label or "", round(damage), round(o.Speed),
            round(o.ManaPerSecondCost), round(o.ManaCost), round(o.WardCost), round(o.ProjectileCount), round(o.ChainMax), round(o.ForkCountMax),
            round(o.PierceCount), round(o.AreaOfEffectRadiusMetres or 0), table.concat(hidden, ", ") }, "\t"))
        end
        if source then source.statSet = kept end
      end
    end
  end
end
