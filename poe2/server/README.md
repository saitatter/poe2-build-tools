# server

- `pob_mcp.py`: the MCP protocol over stdin and stdout. Started by `.mcp.json` as `python -m poe2.server.pob_mcp`.
- `tools.py`: the tools: function, description and arguments of each.

Changed Python files are loaded before the next call and Lua scripts are read on every call. Only a change of `pob_mcp.py` itself needs a
restart (`/mcp` in Claude Code).
