-- Jewel sockets near the allocated passives, and what a jewel in them is worth. ARGS: near=<most points on the path>
-- [items=<file of jewel texts, see readItems()>] [conditions] [skill] [off] [boss].
-- Lines: "socket", node id, points (0 = allocated but empty), buildNumbers() with the path taken and the socket empty
-- without items=: "mod", base, Prefix or Suffix, group, text, buildNumbers()   every modifier of a plain jewel at a middle roll,
--                 in the nearest socket
-- with items=:    "jewel", number of the text, node id, buildNumbers()         every jewel in every socket
prepare()
local spec = build.spec
spec:BuildAllDependsAndPaths()
out("base\t" .. buildNumbers())
local near = {}
for id, slot in pairs(build.itemsTab.sockets) do
  local node = spec.nodes[id]
  if node and not node.ascendancyName then
    if node.alloc then
      if slot.selItemId == 0 then near[#near + 1] = { id = id, points = 0, path = {} } end
    elseif node.path then
      local path = {}
      for _, p in ipairs(node.path) do if not p.alloc then path[#path + 1] = p end end
      if #path <= tonumber(ARGS.near) then near[#near + 1] = { id = id, points = #path, path = path } end
    end
  end
end
table.sort(near, function(a, b) if a.points ~= b.points then return a.points < b.points end return a.id < b.id end)

local function middle(text)
  return (text:gsub("%((%-?[%d%.]+)%-(%-?[%d%.]+)%)", function(a, b)
    local value = (tonumber(a) + tonumber(b)) / 2
    return tostring(text:find("%d%.%d") and value or math.floor(value + 0.5))
  end))
end
local function jewel(text)
  local item = new("Item"):Item(text)
  assert(item and item.base, "PoB could not read a jewel: " .. text)
  build.itemsTab:AddItem(item, true)
  return item
end
local function plain(base, text) return "Rarity: RARE\nNew\n" .. base .. "\nItem Level: 80\nImplicits: 0\n" .. text end

local texts = ARGS.items and readItems(ARGS.items)
for n, socket in ipairs(near) do
  local slot = build.itemsTab.sockets[socket.id]
  if socket.points > 0 then
    spec:AllocNode(spec.nodes[socket.id])
    spec:BuildAllDependsAndPaths()
  end
  local worn = slot.selItemId
  slot:SetSelItemId(0)
  out(table.concat({ "socket", socket.id, socket.points, buildNumbers() }, "\t"))
  if texts then
    for index, text in ipairs(texts) do
      slot:SetSelItemId(jewel(text).id)
      out(table.concat({ "jewel", index, socket.id, buildNumbers() }, "\t"))
    end
  elseif n == 1 then
    local measured = {}
    for _, base in ipairs({ "Ruby", "Emerald", "Sapphire" }) do
      local blank = jewel(plain(base, ""))
      for _, mod in pairs(data.itemMods.Jewel) do
        if (mod.type == "Prefix" or mod.type == "Suffix") and blank:GetModSpawnWeight(mod) > 0 then
          local text = middle(table.concat(mod, "\n"))
          if not measured[text] then
            slot:SetSelItemId(jewel(plain(base, text)).id)
            measured[text] = buildNumbers()
          end
          out(table.concat({ "mod", base, mod.type, tostring(mod.group), (text:gsub("\n", " / ")), measured[text] }, "\t"))
        end
      end
    end
  end
  slot:SetSelItemId(worn)
  for _, node in ipairs(socket.path) do if node.alloc then spec:DeallocNode(node) end end
  if socket.points > 0 then spec:BuildAllDependsAndPaths() end
end
