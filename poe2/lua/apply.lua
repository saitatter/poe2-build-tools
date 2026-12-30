-- Saves the build with changes made to it as a new file; the build it came from is not changed. ARGS: steps=<as for together.lua> out=<new .xml>
local apply = shared("steps.lua")(function() end)
recalc()
for _, text in ipairs(readItems(ARGS.steps)) do apply(text:match("^([^\t]*)\t([^\t]*)\t?(.*)$")) end
build.buildFlag = true
recalc()
local file = assert(io.open(ARGS.out, "wb"))
file:write((assert(build:SaveDB("file"), "PoB could not serialise the build")))
file:close()
