-- What a Timeless jewel could do in the sockets of the tree. Which passive a seed gives is not published and PoB does not have it, but
-- PoB knows every passive that can come out: each is measured in place of one notable.
-- ARGS: [seen=<"notable=new passive" separated by ;>: what the game shows with a real jewel in socket=<id>] [skill] [off] [boss] [conditions]
-- Lines: "base", buildNumbers()
--        "socket", id, worn jewel, notables taken in its radius (names separated by \31), small and attribute passives taken there, keystones taken there
--        "lost", id, buildNumbers() without the notables
--        "outcome", id, group (kalguur, abyss), name, 1 if PoB does not calculate all of it, text, buildNumbers() with it in place of the first notable
--        "first", id, buildNumbers() with the first notable doing nothing (what outcomes are compared with)
--        "seen", id, buildNumbers() with the given passives in place
prepare()
local spec = build.spec
out("base\t" .. buildNumbers())
local radius
for index, r in ipairs(data.jewelRadius) do if r.label == "Very Large" and not radius then radius = index end end

local function clean(text) return (tostring(text):gsub("[\t\n]+", " ")) end
local function instead(nodes, with, measure)
  local kept = {}
  for i, node in ipairs(nodes) do kept[i] = node.modList; node.modList = with[i] and with[i].modList or new("ModList"):ModList() end
  local numbers = measure()
  for i, node in ipairs(nodes) do node.modList = kept[i] end
  return numbers
end

local outcomes = {}
for _, node in pairs(spec.tree.legion.nodes) do
  local group = node.id:match("^(kalguur)_notable") or node.id:match("^(abyss)_notable")
  if group then outcomes[#outcomes + 1] = { group = group, node = node } end
end
table.sort(outcomes, function(a, b) return a.node.id < b.node.id end)

local wanted = {}
for old, new_ in (ARGS.seen or ""):gmatch("([^=;]+)=([^;]+)") do wanted[old:lower():match("^%s*(.-)%s*$")] = new_:lower():match("^%s*(.-)%s*$") end

local ids = {}
for id in pairs(build.itemsTab.sockets) do if spec.allocNodes[id] and (not ARGS.socket or tonumber(ARGS.socket) == id) then ids[#ids + 1] = id end end
table.sort(ids)
assert(#ids > 0, "no such jewel socket is taken on the tree")
for _, id in ipairs(ids) do
  local socket = build.itemsTab.sockets[id]
  local worn = build.itemsTab.items[socket.selItemId]
  local notables, small, keystones = {}, 0, {}
  for other in pairs(spec.nodes[id].nodesInRadius and spec.nodes[id].nodesInRadius[radius] or {}) do
    local node = spec.allocNodes[other]
    if node and not node.ascendancyName then
      if node.type == "Notable" then notables[#notables + 1] = node
      elseif node.type == "Keystone" then keystones[#keystones + 1] = node.dn
      elseif node.type == "Normal" then small = small + 1 end
    end
  end
  table.sort(notables, function(a, b) return a.id < b.id end)
  local names = {}
  for i, node in ipairs(notables) do names[i] = node.dn end
  out(table.concat({ "socket", id, worn and worn.name or "nothing", table.concat(names, "\31"), small, table.concat(keystones, ", ") }, "\t"))
  if #notables > 0 then
    -- the jewel takes the place of the worn one
    local kept = socket.selItemId
    socket:SetSelItemId(0)
    out("lost\t" .. id .. "\t" .. instead(notables, {}, buildNumbers))
    out("first\t" .. id .. "\t" .. instead({ notables[1] }, {}, buildNumbers))
    for _, outcome in ipairs(outcomes) do
      local unread = false
      for _, mod in ipairs(outcome.node.mods or {}) do unread = unread or mod.extra ~= nil or not mod.list end
      -- small passives become Tribute with an Abyssal jewel: +5 each
      local tribute = outcome.group == "abyss" and small * 5 or 0
      local list = new("ModList"):ModList()
      list:AddList(outcome.node.modList)
      if tribute > 0 then list:NewMod("Tribute", "BASE", tribute, "Timeless Jewel") end
      out(table.concat({ "outcome", id, outcome.group, outcome.node.dn, unread and 1 or 0, clean(table.concat(outcome.node.sd or {}, " / ")),
        instead({ notables[1] }, { { modList = list } }, buildNumbers) }, "\t"))
    end
    if ARGS.seen then
      local with, found = {}, 0
      for i, node in ipairs(notables) do
        local name = wanted[node.dn:lower()]
        with[i] = node
        for _, outcome in ipairs(outcomes) do if name and outcome.node.dn:lower() == name then with[i] = outcome.node; found = found + 1 end end
      end
      local asked = 0
      for _ in pairs(wanted) do asked = asked + 1 end
      assert(found == asked, "only " .. found .. " of " .. asked .. " pairs were recognised: use the names of taken notables near socket " .. id .. " and of the new passives")
      out("seen\t" .. id .. "\t" .. instead(notables, with, buildNumbers))
    end
    socket:SetSelItemId(kept)
  end
end
