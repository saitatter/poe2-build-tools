-- quick() must give the numbers of recalc(), with every worn item and without it. ARGS: [skill] [off] [boss]
prepare()
local count, wrong = 0, 0
local function compare(what)
  local fast, full = buildNumbers(quick()), buildNumbers(recalc())
  count = count + 1
  if fast ~= full then wrong = wrong + 1; out("DIFFERENT " .. what .. "\n" .. fast .. "\n" .. full) end
end
compare("as worn")
for _, name in ipairs(itemSlots()) do
  local slot = build.itemsTab.slots[name]
  local old = slot.selItemId
  slot:SetSelItemId(0)
  compare("without " .. name)
  slot:SetSelItemId(old)
end
compare("worn again")
out(count .. " compared, " .. wrong .. " different")
