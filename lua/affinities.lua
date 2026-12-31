-- What "Grants ... Affinity" would give with the worn items. ARGS: [conditions] [skill] [off] [boss]
-- Lines: "base", passiveNumbers()   "affinity", name, tag, worn items with a modifier of that tag, bonuses, passiveNumbers(),
--        the bonuses in order, joined by \31
prepare()
local first, env = quick()
out("base\t" .. passiveNumbers(first))
local item
for _, name in ipairs(itemSlots()) do item = item or build.itemsTab.items[build.itemsTab.slots[name].selItemId] end
assert(item, "nothing is worn")
local names = {}
for name in pairs(data.affinities or {}) do names[#names + 1] = name end
table.sort(names)
for _, name in ipairs(names) do
  local affinity = data.affinities[name]
  table.insert(item.enchantModLines, 1, { line = "Grants " .. name:gsub("(%a)(%a*)", function(a, b) return a:upper() .. b end), enchant = true })
  item:BuildAndParseRaw()
  local o, now = quick()
  out(table.concat({ "affinity", name, affinity.tag, now.player.modDB:GetMultiplier("AffinityItem" .. affinity.tag) or 0, #affinity,
    passiveNumbers(o), table.concat(affinity, "\31") }, "\t"))
  table.remove(item.enchantModLines, 1)
  item:BuildAndParseRaw()
end
