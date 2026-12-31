-- What passives are worth: allocated branches (lost if refunded) and notables not taken yet (gained).
-- ARGS: [guide=<node ids>] [near=<most points on the path>] [conditions] [skill] [off] [boss]
-- guide= measures these nodes, near= every notable and keystone at most that many points away.
-- Lines: "base", passiveNumbers(), allocated points, level
--        kind, name, passiveNumbers(), node ids, neighbours, effect
-- neighbours: the allocated nodes a path starts from (one must stay allocated); empty for branches
prepare()
local spec = build.spec
spec:BuildAllDependsAndPaths()
recalc()
local calc = calculator()
out(string.format("base\t%s\t%d\t%d", passiveNumbers(calc({})), (spec:CountAllocNodes()), build.characterLevel))

local function report(kind, name, change, ids, neighbours, effect)
  out(table.concat({ kind, name, passiveNumbers(calc(change)), table.concat(ids, ","), table.concat(neighbours, ","),
    (table.concat(effect or {}, "; "):gsub("%s+", " ")) }, "\t"))
end

for id, node in pairs(spec.allocNodes) do
  if node.type ~= "ClassStart" and node.type ~= "AscendClassStart" and not node.ascendancyName and not node.isQuestReward then
    local remove, ids, names, effects, jewel = {}, {}, {}, {}, false
    for _, d in ipairs(node.depends or {}) do
      remove[d] = true
      ids[#ids + 1] = d.id
      jewel = jewel or d.type == "Socket"
      for _, line in ipairs(d.sd or {}) do effects[#effects + 1] = line end
      if d.type ~= "Normal" then names[#names + 1] = d.dn end
    end
    if #ids > 0 and #ids <= 6 and not jewel then
      report("have", node.dn .. (#names > 0 and " [" .. table.concat(names, ", ") .. "]" or "") .. " #" .. id,
        { removeNodes = remove }, ids, {}, effects)
    end
  end
end

local function take(kind, node)
  if node.alloc or node.type == "Normal" or not node.path then return end
  local add, ids, neighbours = {}, {}, {}
  for _, p in ipairs(node.path) do
    if not p.alloc then add[p] = true; ids[#ids + 1] = p.id end
  end
  if #ids == 0 or (kind == "near" and #ids > tonumber(ARGS.near)) then return end
  for p in pairs(add) do
    for _, other in ipairs(p.linked) do if other.alloc then neighbours[#neighbours + 1] = other.id end end
  end
  report(kind, node.dn .. (node.ascendancyName and " (ascendancy)" or "") .. " #" .. node.id, { addNodes = add }, ids, neighbours, node.sd)
end
for id in (ARGS.guide or ""):gmatch("%d+") do
  if spec.nodes[tonumber(id)] then take("guide", spec.nodes[tonumber(id)]) end
end
if ARGS.near then
  for _, node in pairs(spec.nodes) do
    if (node.type == "Notable" or node.type == "Keystone") and not node.ascendancyName then take("near", node) end
  end
end
