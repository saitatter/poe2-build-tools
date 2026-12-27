-- What 20% quality is worth on every skill gem. ARGS: [conditions] [skill] [off] [boss]
-- Lines: "base", passiveNumbers()   "gem", group's first gem, gem, level, quality, passiveNumbers(), what the quality does
prepare()
local function numbers()
  build.buildFlag = true
  return passiveNumbers(recalc())
end
out("base\t" .. numbers())
for _, group in ipairs(build.skillsTab.socketGroupList) do
  for _, gem in ipairs(group.gemList) do
    local effect = gem.gemData and gem.gemData.grantedEffect
    if effect and not effect.support and group.enabled ~= false and #(effect.qualityStats or {}) > 0 and (gem.quality or 0) < 20 then
      local text = {}
      for _, stat in ipairs(effect.qualityStats) do
        local scope = effect.statSets and effect.statSets[1] and effect.statSets[1].statDescriptionScope or "skill_stat_descriptions"
        local ok, lines = pcall(data.describeStats, { [stat[1]] = math.floor(stat[2] * 20) }, scope)
        text[#text + 1] = ok and lines and #lines > 0 and table.concat(lines, "; ") or stat[1]:gsub("_", " ") .. " " .. stat[2] * 20
      end
      local old = gem.quality
      gem.quality = 20
      build.skillsTab:ProcessSocketGroup(group)
      out(table.concat({ "gem", group.gemList[1].nameSpec, gem.nameSpec, gem.level, old or 0, numbers(),
        (StripEscapes(table.concat(text, "; ")):gsub("%s+", " ")) }, "\t"))
      gem.quality = old
      build.skillsTab:ProcessSocketGroup(group)
    end
  end
end
