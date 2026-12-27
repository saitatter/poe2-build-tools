"""MCP server (stdio) over the headless Path of Building (PoE2) engine. The tools are in tools.py. No third-party packages."""
import json, os, sys, traceback

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from tools import TOOLS


def handle(method, params):
    if method == "initialize":
        return {"protocolVersion": params.get("protocolVersion", "2025-06-18"), "capabilities": {"tools": {}},
                "serverInfo": {"name": "pob", "version": "1.0.0"}}
    if method == "ping":
        return {}
    if method == "tools/list":
        return {"tools": [{"name": n, "description": d, "inputSchema": s} for n, (_, d, s) in TOOLS.items()]}
    if method == "tools/call":
        try:
            tool = TOOLS[params["name"]][0]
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
