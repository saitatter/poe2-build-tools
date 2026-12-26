-- Headline numbers of a build, to compare with the in-game character sheet.
-- ARGS: [loadout] [skill] [off] [boss]
local group, index = prepare()
local o = recalc()
local spec = build.spec
local used, ascendancy = spec:CountAllocNodes()
out(string.format("loadout %s | level %d | passive points %d | ascendancy %d | enemy %s",
  spec.title or "Default", build.characterLevel, used or 0, ascendancy or 0, tostring(build.configTab.input.enemyIsBoss)))
out(string.format("Life %d  ES %d  Mana %d (regen %.1f/s)  Spirit %d (free %d)",
  o.Life, o.EnergyShield, o.Mana, o.ManaRegen or 0, o.Spirit, o.SpiritUnreserved))
out(string.format("Res fire %d (%d)  cold %d (%d)  lightning %d (%d)  chaos %d   [capped (before cap)]",
  o.FireResist, o.FireResistTotal, o.ColdResist, o.ColdResistTotal, o.LightningResist, o.LightningResistTotal, o.ChaosResist))
out(string.format("Str %d/%d  Dex %d/%d  Int %d/%d   [have/required]   Evasion %d  EHP %d",
  o.Str, o.ReqStr or 0, o.Dex, o.ReqDex or 0, o.Int, o.ReqInt or 0, o.Evasion or 0, o.TotalEHP or 0))
local main = build.calcsTab.mainEnv.player.mainSkill
out(string.format("Main skill %s: DPS %.0f (with ailments %.0f)  speed %.2f  mana cost %d",
  main.activeEffect.grantedEffect.name, o.TotalDPS or 0, o.CombinedDPS or 0, o.Speed or 0, o.ManaCost or 0))
out("Skills (gem level | supports):")
for i, g in ipairs(build.skillsTab.socketGroupList) do
  local first, supports = g.gemList[1], {}
  for n = 2, #g.gemList do supports[#supports + 1] = g.gemList[n].nameSpec end
  if first then
    out(string.format("  %s%s %s | %s", i == index and "* " or "  ", first.nameSpec, tostring(first.level),
      table.concat(supports, ", ")))
  end
end
