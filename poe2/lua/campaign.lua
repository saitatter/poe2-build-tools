-- Campaign quest rewards in the passive tree data and whether the build has them.
-- Lines: "have" or "missing", name, what it gives (options separated by " or ")
prepare()
local rows = {}
for id, node in pairs(build.spec.nodes) do
  if node.isQuestReward then
    local gives = {}
    if node.options then
      for _, option in pairs(node.options) do gives[#gives + 1] = table.concat(option.stats or {}, ", ") end
      table.sort(gives)
    else
      gives[1] = table.concat(node.stats or node.sd or {}, ", ")
    end
    rows[#rows + 1] = string.format("%s\t%s\t%s", build.spec.allocNodes[id] and "have" or "missing",
      node.name or node.dn or "?", (table.concat(gives, " or "):gsub("\n", " ")))
  end
end
table.sort(rows)
for _, row in ipairs(rows) do out(row) end
