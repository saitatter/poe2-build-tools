"""Starts the packaged programs the way a new user does, with an empty folder and without Path of Building.
Usage: python tools/smoke_package.py ["dist/ExileKit"]"""
import json, os, subprocess, sys, tempfile, time

FOLDER = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join("dist", "ExileKit"))
CLI, WINDOW = os.path.join(FOLDER, "exilekit-cli.exe"), os.path.join(FOLDER, "ExileKit.exe")
RING = "Item Class: Rings\nRarity: Normal\nRuby Ring\n--------\nItem Level: 80\n"
STAYS = 12  # seconds the window has to live


def say(name, fine, why=""):
    print("%s %s %s" % ("PASS" if fine else "FAIL", name, "" if fine else why), flush=True)
    return fine


def main():
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as home:
        known = dict(os.environ, EXILEKIT_HOME=home, TEMP=home, TMP=home, POB_DIR=os.path.join(home, "none"))
        known.pop("PYTHONPATH", None)
        window = subprocess.Popen([WINDOW], env=known, cwd=home)

        asked = "".join(json.dumps(dict(jsonrpc="2.0", id=n, method=method, params={})) + "\n" for n, method in enumerate(("initialize", "tools/list")))
        done = subprocess.run([CLI, "mcp"], input=asked.encode(), stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=known, cwd=home, timeout=60)
        answers = [json.loads(line) for line in done.stdout.splitlines()]
        fine = say("the MCP server lists its tools", len(answers) == 2 and len(answers[1]["result"]["tools"]) > 30, done.stderr.decode("utf-8", "replace"))

        items = os.path.join(home, "items.txt")
        with open(items, "w", encoding="utf-8") as f:
            f.write(RING)
        done = subprocess.run([CLI, "triage", items, "--no-prices"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=known, cwd=home, timeout=60)
        fine &= say("a program sorts items", done.returncode == 0 and b"Ruby Ring" in done.stdout, done.stdout.decode("utf-8", "replace"))

        lua = os.path.join(FOLDER, "lua")
        fine &= say("the parts for Path of Building are there", os.path.isdir(lua) and len(os.listdir(lua)) > 10)

        # Exercise page routing through the normal single-instance launcher.
        time.sleep(STAYS)
        for page in ("todo", "wealth", "sales", "settings", "waystones", "expedition", "stash"):
            if window.poll() is not None:
                break
            try:
                result = subprocess.run([WINDOW, page], env=known, cwd=home, timeout=10)
                fine &= say(f"route {page} to the running app", result.returncode == 0, str(result.returncode))
            except subprocess.TimeoutExpired:
                fine &= say(f"route {page} to the running app", False, "second process did not exit")
                break
            time.sleep(0.5)
        log = os.path.join(home, "data", "app.log")
        said = open(log, encoding="utf-8").read() if os.path.exists(log) else ""
        fine &= say("the window opens and stays", window.poll() is None and not said, "it ended with %s %s" % (window.poll(), said))
        if window.poll() is None:
            window.kill()
            window.wait()
    sys.exit(0 if fine else 1)


if __name__ == "__main__":
    main()
