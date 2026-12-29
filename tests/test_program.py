"""Tests of how the programs find their folders and each other, from the source and as in the package. Needs nothing.
Usage: python tests/test_program.py"""
import json, os, subprocess, sys, tempfile
from unittest import mock

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
from poe2.core import program

failures = []


def check(name, fine):
    print("%s %s" % ("PASS" if fine else "FAIL", name), flush=True)
    if not fine:
        failures.append(name)


def run(home, *words, **more):
    known = dict(os.environ, POE2_TOOLS_HOME=home, POB_DIR=os.path.join(home, "no pob"))
    return subprocess.run([sys.executable] + list(words), cwd=home, env=dict(known, PYTHONPATH=ROOT), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, **more)


with tempfile.TemporaryDirectory() as folder:
    with mock.patch.dict(os.environ, {"LOCALAPPDATA": folder}):
        os.environ.pop("POE2_TOOLS_HOME", None)
        check("the source keeps its files in its own folder", program.home() == program.FILES == ROOT)
        with mock.patch.object(program, "FROZEN", True), mock.patch.object(program.sys, "executable", os.path.join(folder, "app", "PoE2 Tools.exe")):
            os.makedirs(os.path.join(folder, "app"))
            check("an installed app keeps them for the user", program.home() == os.path.join(folder, "PoE2 Tools"))
            open(os.path.join(folder, "app", program.PORTABLE), "w").close()
            check("a portable one beside itself", program.home() == os.path.join(folder, "app"))
            check("the package starts its own programs", program.command("poe2.items.triage", "x", live=True) == [os.path.join(folder, "app", "poe2-cli.exe"), "-m", "poe2.items.triage", "x"]
                  and program.command("poe2.app", window=True)[0].endswith("PoE2 Tools.exe"))
    check("the source starts Python", program.command("poe2.x", "y", live=True)[1:] == ["-u", "-m", "poe2.x", "y"])

    home = os.path.join(folder, "new user")
    os.makedirs(home)
    asked = b"".join(json.dumps(dict(jsonrpc="2.0", id=n, **what)).encode() + b"\n" for n, what in enumerate((
        {"method": "initialize", "params": {}}, {"method": "tools/list"}, {"method": "tools/call", "params": {"name": "stats", "arguments": {}}})))
    done = subprocess.run([sys.executable, "-m", "poe2", "mcp"], cwd=home, input=asked, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=60,
                          env=dict(os.environ, POE2_TOOLS_HOME=home, PYTHONPATH=ROOT, POB_DIR=os.path.join(home, "no pob")))
    answers = [json.loads(line) for line in done.stdout.splitlines()]
    check("the first start makes config.json, and the server lists its tools", os.path.exists(os.path.join(home, "config.json")) and len(answers[1]["result"]["tools"]) > 30)
    check("a tool that needs Path of Building or a build says so", answers[2]["result"]["isError"])
    items = os.path.join(home, "items.txt")
    with open(items, "w", encoding="utf-8") as f:
        f.write("Item Class: Rings\nRarity: Normal\nRuby Ring\n--------\nItem Level: 80\n")
    done = run(home, "-m", "poe2", "-m", "poe2.items.triage", items, "--no-prices")
    check("items are sorted without Path of Building, and it is said what is left out", done.returncode == 0 and b"Path of Building is not installed" in done.stdout
          and b"Ruby Ring" in done.stdout)
    done = run(home, "-c", "from poe2.core import pob_engine as p; p.Engine()")
    check("the message tells where to get it", b"PathOfBuilding-PoE2/releases" in done.stdout and b"pob_dir" in done.stdout)

print("%d failure(s)" % len(failures))
sys.exit(1 if failures else 0)
