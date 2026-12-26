-- Fill the attribute nodes a guide leaves open so each loadout meets its requirements, then save a new file.
-- ARGS: out=<new .xml path> keep=<file of "title<TAB>id,id,..." lines: nodes the guide chose> [int=<title>] [active=<title>]
-- The loadout titled by int= puts spare nodes in Intelligence, every other one in Strength.
local STR, DEX, INT = 1, 2, 3
local names = { "Str", "Dex", "Int" }
local keep = {}
for line in io.lines(ARGS.keep) do
  local title, ids = line:match("^(.-)\t(.*)$")
  keep[title] = {}
  for id in ids:gmatch("%d+") do keep[title][tonumber(id)] = true end
end

local intTitle = ARGS.int or "Mana Aspirational"
local active = 1
for i, spec in ipairs(build.treeTab.specList) do
  local set = build.itemsTab.itemSetOrderList[i]
  build.treeTab:SetActiveSpec(i)
  build.itemsTab:SetActiveItemSet(set)
  build.skillsTab:SetActiveSkillSet(build.skillsTab.skillSetOrderList[i])
  if spec.title == (ARGS.active or "Hybrid Endgame") then active = i end

  local open, current = {}, {}
  for id, node in pairs(spec.allocNodes) do
    if node.isAttribute and not (keep[spec.title] or {})[id] then open[#open + 1] = id end
  end
  table.sort(open)
  local function set_to(id, index)
    spec:SwitchAttributeNode(id, index)
    current[id] = index
  end
  local function refresh()
    spec:BuildAllDependsAndPaths()
    build.buildFlag = true
    return recalc()
  end
  local rest = spec.title == intTitle and INT or STR
  for _, id in ipairs(open) do set_to(id, rest) end
  local o = refresh()
  for _ = 1, #open do
    local worst, gap = nil, 0
    for index, name in ipairs(names) do
      local missing = (o["Req" .. name] or 0) - o[name]
      if missing > gap then worst, gap = index, missing end
    end
    if not worst then break end
    local moved = false
    for _, id in ipairs(open) do
      local from = current[id]
      -- take the node from an attribute that can spare 5 points (or from the spare pile)
      if from ~= worst and (o[names[from]] - 5 >= (o["Req" .. names[from]] or 0)) then
        set_to(id, worst); moved = true
        break
      end
    end
    if not moved then break end
    o = refresh()
  end
  local used = build.spec:CountAllocNodes()
  out(string.format("%-18s Str %d/%d  Dex %d/%d  Int %d/%d  Spirit free %d  Life %d  points %d",
    spec.title, o.Str, o.ReqStr or 0, o.Dex, o.ReqDex or 0, o.Int, o.ReqInt or 0, o.SpiritUnreserved, o.Life, used))
end

build.treeTab:SetActiveSpec(active)
build.itemsTab:SetActiveItemSet(build.itemsTab.itemSetOrderList[active])
build.skillsTab:SetActiveSkillSet(build.skillsTab.skillSetOrderList[active])
build.viewMode = "TREE"
build.buildFlag = true
recalc()
local xml = build:SaveDB(ARGS.out)
local file = assert(io.open(ARGS.out, "w"))
file:write(xml)
file:close()
out("saved", ARGS.out)
