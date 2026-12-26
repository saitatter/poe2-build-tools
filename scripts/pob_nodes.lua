-- What each passive is worth: allocated branches (lost if refunded) and guide nodes not taken yet (gained).
-- ARGS: guide=<comma separated node ids> [cond=<PoB config flags>] [skill] [off] [boss]
-- Lines: kind, points, damage %, effective hit pool %, attribute points short, node name
prepare()
for c in (ARGS.cond or ""):gmatch("[^,]+") do build.configTab.input[c] = true end
if ARGS.cond then build.configTab:BuildModList() end
local spec = build.spec
spec:BuildAllDependsAndPaths()
local base = recalc()
local calc = build.calcsTab:GetMiscCalculator()
local function short(o)
  local s = 0
  for _, a in ipairs({ "Str", "Dex", "Int" }) do s = s + math.max(0, (o["Req" .. a] or 0) - o[a]) end
  return s
end
local zero = calc({})
local function report(kind, points, o, name)
  out(string.format("%s\t%d\t%.2f\t%.2f\t%d\t%s", kind, points,
    (o.TotalDPS / zero.TotalDPS - 1) * 100, (o.TotalEHP / zero.TotalEHP - 1) * 100, short(o), name))
end
for id, node in pairs(spec.allocNodes) do
  if node.type ~= "ClassStart" and node.type ~= "AscendClassStart" and not node.ascendancyName and not node.isQuestReward then
    local remove, n, names = {}, 0, {}
    for _, d in ipairs(node.depends or {}) do
      remove[d] = true; n = n + 1
      if d.type ~= "Normal" then names[#names + 1] = d.dn end
    end
    if n > 0 and n <= 5 then
      report("have", n, calc({ removeNodes = remove }), node.dn .. (#names > 0 and " [" .. table.concat(names, ", ") .. "]" or "") .. " #" .. id)
    end
  end
end
for id in (ARGS.guide or ""):gmatch("%d+") do
  local node = spec.nodes[tonumber(id)]
  if node and not node.alloc and node.type ~= "Normal" and node.path then
    local add, n = {}, 0
    for _, p in ipairs(node.path) do add[p] = true; n = n + 1 end
    if n > 0 then report("guide", n, calc({ addNodes = add }), node.dn .. (node.ascendancyName and " (ascendancy)" or "") .. " #" .. id) end
  end
end
