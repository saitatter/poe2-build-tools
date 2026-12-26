-- Import the live character into the loaded build with PoB's own API and import code, without its window.
-- ARGS: character, settings (PoB's Settings.xml), newsettings (written only if the login was renewed),
--       out (where the updated build goes), norefresh ("1" = PoB is open, do not renew the login)
local dkjson = require("dkjson")

-- PoB's own launch:DownloadPage, taken from Launch.lua; its "sub script" runs here, one request at a time
local queue, nextId = {}, 0
local env = setmetatable({ require = REAL_REQUIRE, SetMainObject = function() end }, { __index = _G })
env.LaunchSubScript = function(script, _, _, ...)
  local run = assert(loadstring(script))
  setfenv(run, env)
  local body, err, header = run(...)
  nextId = nextId + 1
  queue[#queue + 1] = { id = nextId, body = body, err = err, header = header }
  return nextId
end
local launcher = assert(loadfile("Launch.lua"))
setfenv(launcher, env)
launcher()
launch.DownloadPage = env.launch.DownloadPage
local version = common.xml.LoadXMLFile("manifest.xml")
for _, node in ipairs(version and version[1] or {}) do
  if node.elem == "Version" then launch.versionNumber = node.attrib.number .. " headless" end
end

-- the login made in PoB's Import tab
local settings = assert(common.xml.LoadXMLFile(ARGS.settings), "cannot read PoB's Settings.xml")
local account
for _, node in ipairs(settings[1]) do
  if node.elem == "Accounts" then account = node.attrib end
end
assert(account and account.lastToken and account.lastRefreshToken, "PoB is not logged in: open PoB, Import tab, "
  .. "'Authorize with Path of Exile' (needed again about once a week)")
local expiry = tonumber(account.tokenExpiry) or 0
assert(ARGS.norefresh ~= "1" or expiry > os.time() + 60,
  "the login has to be renewed: close Path of Building first, then run this again")
main.SaveSettings = function() end -- the headless settings are not the user's; the login is saved below
main.api = new("PoEAPI"):PoEAPI(account.lastToken, account.lastRefreshToken, expiry)

local response, failure
main.api:DownloadCharacter("poe2", ARGS.character, function(body, err) response, failure = body, err end)
while #queue > 0 do
  local done = table.remove(queue, 1)
  local sub = launch.subScripts[done.id]
  launch.subScripts[done.id] = nil
  sub.callback(done.body, done.err, done.header)
  -- a renewed login replaces the old one, so keep it even if the next request fails
  if main.api.refreshToken and main.api.refreshToken ~= account.lastRefreshToken then
    account.lastToken, account.lastRefreshToken = main.api.authToken, main.api.refreshToken
    account.tokenExpiry = tostring(main.api.tokenExpiry)
    assert(common.xml.SaveXMLFile(settings[1], ARGS.newsettings), "cannot save the renewed login")
    out("renewed")
  end
end

if failure == main.api.ERROR_NO_AUTH then
  error("the PoB login expired: open PoB, Import tab, 'Authorize with Path of Exile'")
end
assert(not failure, "character download failed: " .. tostring(failure))
local data = assert(dkjson.decode(response).character, "no character in the reply")

local tab = build.importTab
tab.lastCharacterHash, tab.lastRealm, tab.lastLeague = common.sha1(data.name), "PoE2", data.league
tab:ImportPassiveTreeAndJewels(data)
tab:ImportItemsAndSkills(data)
recalc()
local file = assert(io.open(ARGS.out, "wb"))
file:write((assert(build:SaveDB("file"), "PoB could not serialise the build")))
file:close()
out("character", data.name, data.level, data.league)
