-- Modifiers PoB knows for one trade category, with the middle of their range. ARGS: category=<Helmet, BaseJewel, ...>
-- Lines: trade stat id, value, modifier text. Reads the table PoB made for its own trade search (Data/QueryMods.lua).
local found = {}
for _, entry in pairs(LoadModule("Data/QueryMods.lua").Explicit) do
  local range = entry[ARGS.category]
  if range then
    local value = math.ceil((range.max - range.min) / 2 + range.min)
    local text = entry.specialCaseData.overrideModLineSingular
    if not (text and value == 1) then text = entry.specialCaseData.overrideModLinePlural or entry.tradeMod.text end
    if value > 0 then  -- downsides are never searched for
      text = text:gsub("%+#", "#"):gsub("#", ((entry.usePositiveSign or text:find("+#", 1, true)) and "+" or "") .. value)
      found[#found + 1] = string.format("%s\t%g\t%s", entry.tradeMod.id, value, (text:gsub(" ?%(Local%)", ""):gsub("\n", " ")))
    end
  end
end
table.sort(found)
for _, line in ipairs(found) do out(line) end
