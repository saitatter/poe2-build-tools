# Changelog

## Unreleased

### Features
- Path of Building MCP server, trade upgrade search ranked by PoB, item triage and a Claude Code skill.
- `check_set` equips several items together and reports the total change and what breaks.
- `find_upgrades` can be limited to a base, required modifiers, energy shield or evasion, waits for rate limits on
  the command line and writes an HTML page with short links.
- `find_upgrades` also weighs every modifier PoB knows for the slot, searches for a strong one missing from the common
  list, and the HTML page links to a search by total value (needs a trade site login in the browser).
- `find_upgrades` can search with the login made in PoB (`trade_login`, `--login`): one search by total value per price
  limit instead of several. Off by default.
- `passive_value`, `campaign_rewards`, `search_item` and `prices` tools.

### Fixes
- Ring searches ask for the resistance of the ring that is easier to replace, not of the first one.
- Bow searches with a login also use the site's own bow DPS.
- Requests sent by several programs in the same clock tick are all counted against the rate limit.
- Jewel searches ask for three useful modifiers of any size, and each socket has its own results.
- A listing with clearly more damage is no longer hidden behind a cheaper one with a similar total score.

### Refactors
- Lua scripts are in `scripts/lua` and tests in `tests`.

### Docs
- Build knowledge notes for the skill, example questions in the README.
- Crafting reference for the skill: orbs, essences, omens, desecration, reforging and where to read odds.
