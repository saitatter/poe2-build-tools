-- Every rune, soul core and idol that fits a worn item: in its empty socket, or in place of each augment it has.
-- ARGS: slot=<Body Armour, Weapon 1...> [conditions] [skill] [off] [boss]
-- Lines: "socket", number, augment in it   "base", buildNumbers()
--        "augment", socket, name, effect, modifiers PoB does not calculate, buildNumbers()
prepare()
local slot = assert(build.itemsTab.slots[ARGS.slot or ""], "unknown slot: " .. tostring(ARGS.slot))
local item = assert(build.itemsTab.items[slot.selItemId], "nothing is worn in " .. ARGS.slot)
assert((item.itemSocketCount or 0) > 0, item.name .. " has no augment socket")
local base, specific = item:GetSocketedAugmentTypes()

local places, empty, before = {}, {}, {}
for i = 1, item.itemSocketCount do
  local name = item.runes[i] or "None"
  before[i] = name
  out(string.format("socket\t%d\t%s", i, name))
  if name == "None" then empty[#empty + 1] = i end
end
if #empty > 0 then
  places = { empty[1] }
else
  local seen = {}
  for i, name in ipairs(before) do if not seen[name] then seen[name] = true; places[#places + 1] = i end end
end

local function put(place, name)
  item.runes[place] = name
  item:UpdateRunes()
  item:BuildAndParseRaw()
end
out("base\t" .. buildNumbers())
for _, place in ipairs(places) do
  for name, rune in pairs(data.itemMods.Runes) do
    local lines, level = {}, 0
    for _, kind in ipairs(base == specific and { base } or { base, specific }) do
      for _, line in ipairs(rune[kind] or {}) do lines[#lines + 1] = line end
      level = math.max(level, rune[kind] and rune[kind].levelReq or 0)
    end
    if #lines > 0 and level <= build.characterLevel and name ~= before[place] then
      put(place, name)
      out(table.concat({ "augment", place, name, table.concat(lines, "; "), table.concat(unreadLines(item), "; "), buildNumbers() }, "\t"))
    end
  end
  put(place, before[place])
end
