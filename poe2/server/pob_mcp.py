"""MCP server (stdio) over the headless Path of Building (PoE2) engine. The tools are in tools.py. No third-party packages.

Calls run at the same time, so a price is not kept waiting by a search; a call that changes a build is waited for by those after it.
Changed Python files are loaded before the next call, so the server does not have to be restarted for them (only for this file).
"""
import importlib, json, os, sys, threading, traceback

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
        finally:
            CODE.tools.give_back()
        return {"content": [{"type": "text", "text": text}], "isError": failed}
    raise KeyError(method)


class Calls:
    """Every tool call in a thread of its own. answer(message, reply) sends one reply; the order of the replies is free."""

    def __init__(self, answer):
        self.answer, self.running, self.changing = answer, [], []

    def idle(self):
        self.running = [one for one in self.running if one.is_alive()]
        return not self.running

    def start(self, message):
        params = message.get("params") or {}
        name = params.get("name")
        self.changing = [one for one in self.changing if one.is_alive()]
        before = [] if name in CODE.tools.NO_BUILD else list(self.changing)

        def work():
            for one in before:
                one.join()
            self.answer(message)
        call = threading.Thread(target=work)
        self.running.append(call)
        if CODE.tools.changes_build(name, params.get("arguments") or {}):
            self.changing.append(call)
        call.start()

    def finish(self):
        for one in self.running:
            one.join()


def main():
    # keep the protocol on a private copy of stdout; anything else that prints goes to stderr
    channel = os.fdopen(os.dup(1), "wb")
    os.dup2(2, 1)
    sys.stdout = sys.stderr
    threading.stack_size(16 << 20)  # the Lua code of Path of Building goes deep
    sending = threading.Lock()

    def send(reply):
        with sending:
            channel.write(json.dumps(reply).encode("utf-8") + b"\n")
            channel.flush()

    def answer(message):
        reply = {"jsonrpc": "2.0", "id": message["id"]}
        try:
            reply["result"] = handle(message["method"], message.get("params") or {})
        except KeyError:
            reply["error"] = {"code": -32601, "message": "method not found"}
        send(reply)
    calls = Calls(answer)
    for line in sys.stdin.buffer:
        if not line.strip():
            continue
        try:
            message = json.loads(line.decode("utf-8"))
        except ValueError:
            message = None
        if not isinstance(message, dict):
            send({"jsonrpc": "2.0", "id": None, "error": {"code": -32700, "message": "parse error"}})
            continue
        if "id" not in message or "method" not in message:
            continue  # notifications and responses need no answer
        # files are only read again while nothing runs: a call would find half of its modules replaced
        if message["method"] in ("tools/list", "tools/call") and calls.idle() and CODE.fresh():
            send({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"})
        if message["method"] == "tools/call":
            calls.start(message)
        else:
            answer(message)
    calls.finish()  # who asked may still read the answers
    os._exit(0)  # skip Lua teardown


if __name__ == "__main__":
    main()
