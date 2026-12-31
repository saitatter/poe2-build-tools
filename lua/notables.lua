-- Every notable that is not allocated, also those that exist only on jewels. ARGS: [only=<ids, comma separated>] [conditions] [skill] [off] [boss]
-- Lines: "base", passiveNumbers()   "node", id, name, passiveNumbers()
prepare()
local calc = calculator()
out("base\t" .. passiveNumbers(calc({})))
for _, found in pairs(build.spec.tree.notableMap) do
  local node = build.spec.nodes[found.id] or found
  if not node.alloc and not node.ascendancyName and node.sd and (not ARGS.only or ("," .. ARGS.only .. ","):find("," .. node.id .. ",", 1, true)) then
    local ok, numbers = pcall(function() return passiveNumbers(calc({ addNodes = { [node] = true } })) end)
    if ok then out(table.concat({ "node", node.id, node.dn, numbers }, "\t")) end
  end
end
