-- withLogin(work): run work(finish) with PoB's own download code and the login made in its Import tab.
-- finish() waits for the downloads started so far. Everything is put back afterwards, so that later builds loaded
-- in the same engine cannot send requests. ARGS: settings (PoB's Settings.xml), newsettings (written only if the
-- login was renewed), norefresh ("1" = PoB is open, do not renew the login). The token never leaves this file's
-- requests: callers must not print request headers.
function withLogin(work)
  local before = { DownloadPage = launch.DownloadPage, versionNumber = launch.versionNumber }
  local api, save = main.api, main.SaveSettings
  local ok, failure = pcall(function()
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

    work(function()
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
        end
      end
    end)
  end)
  launch.DownloadPage, launch.versionNumber = before.DownloadPage, before.versionNumber
  main.api, main.SaveSettings = api, save
  if not ok then error(failure, 0) end
end
