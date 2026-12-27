-- Every rune, soul core and idol that fits a worn item: in its empty socket, or in place of each augment it has.
-- ARGS: slot=<Body Armour, Weapon 1...> [conditions] [skill] [off] [boss]
-- Lines: "socket", number, augment in it, its effect   "base", buildNumbers()
--        "augment", socket, name, effect, modifiers PoB does not calculate, buildNumbers()
prepare()
local slot = assert(build.itemsTab.slots[ARGS.slot or ""], "unknown slot: " .. tostring(ARGS.slot))
local item = assert(build.itemsTab.items[slot.selItemId], "nothing is worn in " .. ARGS.slot)
assert((item.itemSocketCount or 0) > 0, item.name .. " has no augment socket")
local base, specific = item:GetSocketedAugmentTypes()

local function effect(rune)
  local lines, level, limited = {}, 0, false
  for _, kind in ipairs(base == specific and { base } or { base, specific }) do
    for _, line in ipairs(rune and rune[kind] or {}) do lines[#lines + 1] = line end
    if rune and rune[kind] then level, limited = math.max(level, rune[kind].levelReq or 0), limited or rune[kind].limit end
  end
  return lines, level, limited
end
-- an augment "limited to 1" that is worn elsewhere cannot be used again
local worn = {}
for _, name in ipairs(itemSlots()) do
  local other = build.itemsTab.items[build.itemsTab.slots[name].selItemId]
  for i = 1, other and other.itemSocketCount or 0 do worn[other.runes[i] or "None"] = true end
end

local places, empty, before = {}, {}, {}
for i = 1, item.itemSocketCount do
  local name = item.runes[i] or "None"
  before[i] = name
  out(string.format("socket\t%d\t%s\t%s", i, name, table.concat((effect(data.itemMods.Runes[name])), "; ")))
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
    local lines, level, limited = effect(rune)
    if #lines > 0 and level <= build.characterLevel and name ~= before[place] and not (limited and worn[name]) then
      put(place, name)
      out(table.concat({ "augment", place, name, table.concat(lines, "; "), table.concat(unreadLines(item), "; "), buildNumbers() }, "\t"))
    end
  end
  put(place, before[place])
end
