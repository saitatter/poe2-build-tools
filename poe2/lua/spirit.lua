-- Persistent skills that reserve spirit and are not in the build: cost and what PoB counts.
-- ARGS: [limit=<spirit>, default what is free] [only=<names separated by |>] [conditions] [skill] [off] [boss]
-- Lines: "free", unreserved spirit   "base", DPS, EHP   "cost", name, spirit (more than the limit)   "skill", name, spirit, gem level, DPS, EHP, not calculated, text
prepare()
local only
if ARGS.only then
  only = {}
  for name in ARGS.only:gmatch("[^|]+") do only[name] = true end
end
local base = recalc()
out("free\t" .. (base.SpiritUnreserved or 0))
out(string.format("base\t%.2f\t%.2f", base.TotalDPS or 0, base.TotalEHP or 0))
local limit = tonumber(ARGS.limit) or base.SpiritUnreserved or 0
local groups, have = build.skillsTab.socketGroupList, {}
for _, group in ipairs(groups) do for _, gem in ipairs(group.gemList) do have[gem.nameSpec] = true end end
for _, gem in pairs(data.gems) do
  local e = gem.grantedEffect
  if e and not e.support and not e.fromTree and not e.fromItem and not have[gem.name] and (not only or only[gem.name])
      and e.skillTypes and e.skillTypes[SkillType.HasReservation] then
    local level
    for n = 1, 20 do
      -- only a level the attributes allow: a gem that cannot be worn is no advice
      local needs = e.levels[n] and (e.levels[n].levelRequirement or 0)
      if needs and needs <= build.characterLevel and calcLib.getGemStatRequirement(needs, gem.reqStr, false) <= base.Str
          and calcLib.getGemStatRequirement(needs, gem.reqDex, false) <= base.Dex
          and calcLib.getGemStatRequirement(needs, gem.reqInt, false) <= base.Int then level = n end
    end
    local cost = level and e.levels[level].spiritReservationFlat
    if cost and cost > limit then
      out(table.concat({ "cost", gem.name, cost }, "\t"))
    elseif cost then
      local group = { enabled = true, gemList = { { nameSpec = gem.name, level = level, quality = 0, enabled = true, count = 1,
        gemId = gem.id, skillId = e.id, enableGlobal1 = true, enableGlobal2 = true } } }
      build.skillsTab:ProcessSocketGroup(group)
      groups[#groups + 1] = group
      local o = quick()
      -- PoB adds groups of its own after it (Thorns), so the last one is not always this one
      for n = #groups, 1, -1 do
        if groups[n] == group then table.remove(groups, n) end
      end
      out(table.concat({ "skill", gem.name, cost, level, string.format("%.2f\t%.2f", o.TotalDPS or 0, o.TotalEHP or 0), table.concat(unmappedStats(e), ", "), (e.description or ""):gsub("%s+", " ") .. "" }, "\t"))
    end
  end
end
