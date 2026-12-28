-- Import the live character into the loaded build with PoB's own API and import code, without its window.
-- ARGS: character, out (where the updated build goes), and those of login.lua
local dkjson = require("dkjson")
assert(loadfile((SCRIPT:gsub("[^/]+$", "login.lua"))))()

local response, failure
withLogin(function(finish)
  main.api:DownloadCharacter("poe2", ARGS.character, function(body, err) response, failure = body, err end)
  finish()
end)

if failure == "No auth token" then
  error("the PoB login expired: open PoB, Import tab, 'Authorize with Path of Exile'")
end
assert(not failure, "character download failed: " .. tostring(failure))
local data = assert(dkjson.decode(response).character, "no character in the reply")

local tab = build.importTab
tab.lastCharacterHash, tab.lastRealm, tab.lastLeague = common.sha1(data.name), "PoE2", data.league
tab:ImportPassiveTreeAndJewels(data)
tab:ImportItemsAndSkills(data)
recalc()
dropCopies()
recalc()
local file = assert(io.open(ARGS.out, "wb"))
file:write((assert(build:SaveDB("file"), "PoB could not serialise the build")))
file:close()
out("character", data.name, data.level, data.league)
