-- Changes of different kinds, added one after another and measured together.
-- ARGS: steps=<file of "kind<TAB>value<TAB>value", see steps.lua and readItems()> [conditions] [skill] [off] [boss]
-- Lines: index (0 = as it is), buildNumbers()   "note", index, kind, text (only for some kinds of steps)
prepare()
local index = 0
local apply = shared("steps.lua")(function(kind, text) out(table.concat({ "note", index, kind, text }, "\t")) end)
out("0\t" .. buildNumbers())
for n, text in ipairs(readItems(ARGS.steps)) do
  index = n
  apply(text:match("^([^\t]*)\t([^\t]*)\t?(.*)$"))
  out(index .. "\t" .. buildNumbers())
end
