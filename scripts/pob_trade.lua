-- One request to the trade site with the user's PoB login, sent by PoB's own download code.
-- ARGS: url, body (JSON or nothing), out (file for the reply), and those of pob_login.lua
-- Lines: "status", code  and  "header", name, value (rate limits only: other headers may hold session cookies)
assert(ARGS.url:match("^https://www%.pathofexile%.com/api/trade2/[%w]+/"), "not a trade site address")
assert(loadfile((SCRIPT:gsub("[^/]+$", "pob_login.lua"))))()
withLogin(function(finish)
  local valid
  main.api:ValidateAuth(function(ok) valid = ok end)
  finish()
  assert(valid, "the PoB login expired: open PoB, Import tab, 'Authorize with Path of Exile'")
  local reply, failure
  launch:DownloadPage(ARGS.url, function(response, err) reply, failure = response, err end, {
    header = "Content-Type: application/json\nAuthorization: Bearer " .. main.api.authToken, body = ARGS.body })
  finish()
  local status = "0"
  for code in (reply.header or ""):gmatch("HTTP/[%d%.]+ (%d+)") do status = code end
  assert(status ~= "0", "no reply from the trade site: " .. tostring(failure))
  out("status\t" .. status)
  for name, value in reply.header:gmatch("([%w%-]+):[ \t]*([^\r\n]*)") do
    if name:lower():match("^x%-rate%-limit") or name:lower() == "retry-after" then
      out("header\t" .. name .. "\t" .. value)
    end
  end
  local file = assert(io.open(ARGS.out, "wb"))
  file:write(reply.body or "")
  file:close()
end)
