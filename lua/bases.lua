-- Base types PoB knows, and what is worn in the hands. ARGS: [name=<base, any case>] [type=<PoB item type>] [skill] [off] [boss]
-- Lines: "named", base, type, subtype, level     every base with that name
--        "best", base, level                     the highest base of the type the character can use
--        "worn", slot, type, base, DPS, physical DPS     weapon slots; DPS is 0 for what is not an attack weapon
prepare()
local wanted, best = (ARGS.name or ""):lower(), nil
for id, base in pairs(data.itemBases) do
  local name, level = base.name or id, base.req and base.req.level or 0
  if not base.hidden then
    if name:lower() == wanted then out(table.concat({ "named", name, base.type, base.subType or "", level }, "\t")) end
    if base.type == ARGS.type and base.subType ~= "Radius" and level <= build.characterLevel and not name:match("^Runeforged")
        and (not best or level > best[2] or level == best[2] and name < best[1]) then best = { name, level } end
  end
end
if best then out(table.concat({ "best", best[1], best[2] }, "\t")) end
for _, slot in ipairs({ "Weapon 1", "Weapon 2" }) do
  local item = build.itemsTab.items[build.itemsTab.slots[slot].selItemId]
  local weapon = item and item.weaponData and item.weaponData[1] or {}
  if item then
    out(table.concat({ "worn", slot, item.type, item.baseName, string.format("%.1f\t%.1f", weapon.TotalDPS or 0, weapon.PhysicalDPS or 0) }, "\t"))
  end
end
