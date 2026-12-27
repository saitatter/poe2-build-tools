-- Several passive changes measured together. ARGS: items=<file of "add ids|remove ids", see readItems()> [conditions]
-- [skill] [off] [boss]. Lines: index (0 = as it is), passiveNumbers()
prepare()
recalc()
local calc = calculator()
local function show(index, change)
  out(index .. "\t" .. passiveNumbers(calc(change)))
end
local function nodes(ids)
  local set = {}
  for id in ids:gmatch("%d+") do set[build.spec.nodes[tonumber(id)]] = true end
  return next(set) and set or nil
end
show(0, {})
for index, text in ipairs(readItems(ARGS.items)) do
  local add, remove = text:match("^(.*)|(.*)$")
  show(index, { addNodes = nodes(add), removeNodes = nodes(remove) })
end
