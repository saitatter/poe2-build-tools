-- Every notable that can be instilled on the worn amulet, in place of the current one.
-- ARGS: [only=<names separated by |>] [prices=<emotion=exalted, comma separated> most=<exalted>: leaves out what costs more]
--        [conditions] [skill] [off] [boss]
-- Lines: "worn", name (or nothing)   "base", passiveNumbers() (amulet without an instilled notable)
--        "node", name, passiveNumbers(), distilled emotions in order (joined by +), effect
prepare()
local amulet = build.itemsTab.items[build.itemsTab.slots["Amulet"].selItemId]
assert(amulet, "no amulet is worn")
local worn = ""
for i = #amulet.enchantModLines, 1, -1 do
  local name = amulet.enchantModLines[i].line:match("^Allocates (.+)$")
  if name then
    worn = name
    table.remove(amulet.enchantModLines, i)
  end
end
amulet:BuildAndParseRaw()
build.buildFlag = true
recalc()
out("worn\t" .. worn)
local calc = calculator()
out("base\t" .. passiveNumbers(calc({})))
local only
if ARGS.only then
  only = {}
  for name in ARGS.only:gmatch("[^|]+") do only[name] = true end
end
local prices, most = {}, tonumber(ARGS.most)
for name, price in (ARGS.prices or ""):gmatch("([^,=]+)=([^,]+)") do prices[name] = tonumber(price) end
local function dear(node)
  local sum = 0
  for _, name in ipairs(node.recipe) do
    if not prices[name] then return false end
    sum = sum + prices[name]
  end
  return node.dn ~= worn and sum > most
end
for _, node in pairs(build.spec.nodes) do
  if node.recipe and node.type == "Notable" and not node.alloc and (not only or only[node.dn]) and not (most and dear(node)) then
    out(table.concat({ "node", node.dn, passiveNumbers(calc({ addNodes = { [node] = true } })), table.concat(node.recipe, "+"),
      (table.concat(node.sd or {}, "; "):gsub("%s+", " ")) }, "\t"))
  end
end
