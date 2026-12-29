"""MCP server (stdio) over the headless Path of Building (PoE2) engine. The tools are in tools.py. No third-party packages.

Changed Python files are loaded before the next call, so the server does not have to be restarted for them (only for this file).
"""
import importlib, json, os, sys, traceback

import poe2
from poe2.server import tools

PACKAGE = os.path.dirname(os.path.abspath(poe2.__file__))


def newest():
    """When the Python files of the package last changed."""
    return max((os.path.getmtime(os.path.join(folder, name)) for folder, _, names in os.walk(PACKAGE) for name in names if name.endswith(".py")), default=0)


class Code:
    """The tools, loaded again when a file has changed. If the new files do not load, the old tools stay and the error is reported once."""

    def __init__(self):
        self.tools, self.seen = tools, newest()

    def fresh(self):
        """True if the list of tools may have changed."""
        now = newest()
        if now == self.seen:
            return False
        self.seen = now
        old = {name: module for name, module in sys.modules.items() if name.startswith("poe2.") and name != "poe2.server" and module}
        for name in old:
            del sys.modules[name]
        try:
            self.tools = importlib.import_module("poe2.server.tools")
        except Exception:
            traceback.print_exc()
            sys.modules.update(old)
            return False
        return True


CODE = Code()


def handle(method, params):
    if method == "initialize":
        return {"protocolVersion": params.get("protocolVersion", "2025-06-18"), "capabilities": {"tools": {"listChanged": True}},
                "serverInfo": {"name": "pob", "version": "1.0.0"}}
    if method == "ping":
        return {}
    if method == "tools/list":
        return {"tools": [{"name": n, "description": d, "inputSchema": s} for n, (_, d, s) in CODE.tools.TOOLS.items()]}
    if method == "tools/call":
        try:
            tool = CODE.tools.TOOLS[params["name"]][0]
            text, failed = tool(dict(params.get("arguments") or {})), False
        except Exception as error:  # reported to the model, the server stays up
            traceback.print_exc()
            text, failed = "%s: %s" % (type(error).__name__, error), True
        return {"content": [{"type": "text", "text": text}], "isError": failed}
    raise KeyError(method)


def main():
    # keep the protocol on a private copy of stdout; anything else that prints goes to stderr
    channel = os.fdopen(os.dup(1), "wb")
    os.dup2(2, 1)
    sys.stdout = sys.stderr
    for line in sys.stdin.buffer:
        if not line.strip():
            continue
        try:
            message = json.loads(line.decode("utf-8"))
        except ValueError:
            message = None
        if not isinstance(message, dict):
            channel.write(b'{"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "parse error"}}\n')
            channel.flush()
            continue
        if "id" not in message or "method" not in message:
            continue  # notifications and responses need no answer
        if message["method"] in ("tools/list", "tools/call") and CODE.fresh():
            channel.write(b'{"jsonrpc": "2.0", "method": "notifications/tools/list_changed"}\n')
        reply = {"jsonrpc": "2.0", "id": message["id"]}
        try:
            reply["result"] = handle(message["method"], message.get("params") or {})
        except KeyError:
            reply["error"] = {"code": -32601, "message": "method not found"}
        channel.write(json.dumps(reply).encode("utf-8") + b"\n")
        channel.flush()
    os._exit(0)  # skip Lua teardown


if __name__ == "__main__":
    main()
