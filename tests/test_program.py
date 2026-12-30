"""Tests of how the programs find their folders and each other, from the source and as in the package. Needs nothing.
Usage: python tests/test_program.py"""
import ast, glob, json, os, subprocess, sys, tempfile, time, types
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



# a new version
from poe2.core import store, version
with tempfile.TemporaryDirectory() as folder:
    version.KEPT, asked = os.path.join(folder, "version"), []

    def released(name, page="https://github.com/x"):
        return lambda: asked.append(name) or {"version": name, "page": page}

    def cut_off():
        raise OSError("no network")

    check("this version is known", len(version.numbers(version.current())) == 3)
    check("without a network nothing is said, nor kept", version.newer(cut_off) is None and not store.load(version.KEPT))
    check("a newer one is found, and asked for once a day", version.newer(released("v99.10.0"), 1e9) == version.newer(released("v99.11.0"), 1e9 + 3600)
          == {"version": "99.10.0", "page": "https://github.com/x"} and asked == ["v99.10.0"])
    check("the same, an older one, none at all and one for testers are not", not any(
        version.newer(released(name), 2e9 + n * 1e6) for n, name in enumerate(("v" + version.current(), "v0.0.1", "", "v99.0.0-rc.1"))))
    check("only a page of GitHub is opened", version.newer(released("v99.0.0", "https://github.com.evil.net/x"), 3e9) is None)

# a name that a module took from another one, and that is gone since, fails only when the line runs
def names_in(tree):
    """What a module has: everything given a name outside of its functions and classes, wherever it stands."""
    found, look = {"__file__", "__doc__"}, list(tree.body)
    while look:
        node = look.pop()
        if isinstance(node, (ast.FunctionDef, ast.ClassDef)):
            found.add(node.name)
            continue
        if isinstance(node, (ast.Import, ast.ImportFrom)):
            found |= {(a.asname or a.name).split(".")[0] for a in node.names}
        elif isinstance(node, ast.Name) and isinstance(node.ctx, ast.Store):
            found.add(node.id)
        elif isinstance(node, ast.Global):
            found |= set(node.names)
        look += ast.iter_child_nodes(node)
    return found


trees = {}
for path in glob.glob(os.path.join(ROOT, "poe2", "**", "*.py"), recursive=True):
    with open(path, encoding="utf-8") as f:
        trees[os.path.relpath(path, ROOT)[:-3].replace(os.sep, ".")] = ast.parse(f.read())
has, missing = {name: names_in(tree) for name, tree in trees.items()}, []
for name, tree in trees.items():
    taken = {}  # two functions may give the same name to different modules
    for node in ast.walk(tree):
        for a in node.names if isinstance(node, ast.ImportFrom) and node.module else ():
            if node.module + "." + a.name in trees:
                taken.setdefault(a.asname or a.name, set()).add(node.module + "." + a.name)
    missing += ["%s:%d %s.%s" % (name, node.lineno, node.value.id, node.attr) for node in ast.walk(tree) if isinstance(node, ast.Attribute)
                and isinstance(node.value, ast.Name) and node.value.id in taken and not any(node.attr in has[module] for module in taken[node.value.id])]
print("\n".join(missing), end="\n" if missing else "")
check("what a module takes from another one is there", len(trees) > 90 and not missing)

sys.path.insert(0, os.path.join(ROOT, "tools"))
import release
written = "# Changelog\n\n## Unreleased\n\n## v1.2.0 (2026-01-02)\n\n### Fixes\n- One\n  goes on.\n- Two\n\n## v1.1.0 (2026-01-01)\n- Old\n"
check("the notes of a release are its part of the changelog", release.notes(written, "v1.2.0") == "### Fixes\n- One goes on.\n- Two\n"
      and release.notes(written, "v1.1.0") == "- Old\n")
for tag in ("v1.2", "Unreleased"):
    try:
        release.notes(written, tag)
        check("a version without notes is refused", False)
    except ValueError:
        check("a version without notes is refused", True)

# the server answers calls while others still run
import threading
from poe2.server import pob_mcp, tools
made, ended = [], []


class Spare:
    def __init__(self):
        made.append(self)

    def rest(self):
        ended.append(self)


pool, got, hold = tools.Engines(lambda: "own", Spare), {}, threading.Event()


def use(name):
    got[name] = pool.take(), pool.take()
    hold.wait(5)
    pool.give_back()


users = [threading.Thread(target=use, args=(n,)) for n in range(4)]
for user in users:
    user.start()
    time.sleep(0.05)
check("a call keeps its engine, the next ones get their own and the fourth waits", got[0] == ("own", "own") and len(made) == 2 and got[1][0] is got[1][1] and 3 not in got)
hold.set()
for user in users:
    user.join()
check("everything is given back", 3 in got and len(ended) == len(made) and not pool.busy and pool.others == 0)

order, gate = [], threading.Event()


def slow(name):
    def run(_):
        if name in ("search", "change"):
            gate.wait(5)
        order.append(name)
        return name
    return run


fake = types.SimpleNamespace(TOOLS={n: (slow(n), "", {}) for n in ("search", "prices", "change", "stats")}, changes_build=lambda name, arguments: name == "change", NO_BUILD={"prices"}, give_back=lambda: None)
with mock.patch.object(pob_mcp.CODE, "tools", fake):
    replies = []
    calls = pob_mcp.Calls(lambda message: replies.append((message["id"], pob_mcp.handle("tools/call", message["params"])["content"][0]["text"])))
    for number, name in enumerate(("search", "prices", "change", "stats", "prices")):
        calls.start({"id": number, "params": {"name": name}})
    time.sleep(0.3)
    check("a price is not kept waiting by a search", order == ["prices", "prices"] and not calls.idle())
    gate.set()
    calls.finish()
    check("what reads the build waits for the change before it", order.index("change") < order.index("stats") and calls.idle() and sorted(replies)[3] == (3, "stats"))

with tempfile.TemporaryDirectory() as folder:
    build, says = os.path.join(folder, "Mine.xml"), []

    def update(name, character=None):
        with open(build, "w") as f:
            f.write(says.pop(0))
        return "imported"
    from poe2.character import pob_sync
    with mock.patch.object(tools, "ROOT", folder), mock.patch.object(tools, "build_path", lambda name: build), mock.patch.object(tools, "update_build", update), \
            mock.patch.object(tools, "engine", lambda: None), mock.patch.object(tools, "what_next", lambda arguments: "ranked"), \
            mock.patch.object(pob_sync, "diff", lambda old, new: "from %s to %s" % (open(old).read(), open(new).read())), mock.patch.object(pob_sync, "effect", lambda *a: ""):
        with open(build, "w") as f:
            f.write("one")
        says += ["two", "two", "four"]
        texts = [tools.check_in({}), tools.check_in({})]
        with open(build, "w") as f:
            f.write("three")  # an import in between
        texts.append(tools.check_in({}))
    check("a check says what other imports changed since the last one", all("ranked" in t for t in texts) and "SINCE" not in texts[0] + texts[1] and "from two to four" in texts[2])

print("%d failure(s)" % len(failures))
sys.exit(1 if failures else 0)
