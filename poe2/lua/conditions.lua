-- What each fight condition of PoB's Configuration tab is worth. ARGS: [conditions] [skill] [off] [boss]
-- Lines: "base", passiveNumbers()   "condition", name, passiveNumbers()
prepare()
local config = build.configTab
out("base\t" .. passiveNumbers((quick())))
local names = {}
for name, control in pairs(config.varControls) do
  local shown = type(control.shown) ~= "function" or control.shown()
  if control._className == "CheckBoxControl" and shown and not config.input[name] and (name:match("^condition") or name:match("^buff")) then names[#names + 1] = name end
end
table.sort(names)
for _, name in ipairs(names) do
  config.input[name] = true
  config:BuildModList()
  out("condition\t" .. name .. "\t" .. passiveNumbers((quick())))
  config.input[name] = nil
end
config:BuildModList()
