"""Offline tests of the Expedition planner; needs numpy, scipy and Pillow. Usage: python test_expedition.py"""
import itertools, os, sys, tempfile, time, types

import numpy as np
from PIL import Image, ImageDraw

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from poe2.items import expedition as e
from poe2.items.expedition_window import Marks, Window, marks_layer

failures = []


def check(label, condition):
    print(("PASS " if condition else "FAIL ") + label)
    if not condition:
        failures.append(label)


values = e.parse_values("currency=5")
check("values can be changed", values["currency"] == 5 and values["unique"] == e.KINDS["unique"][1])
try:
    e.parse_values("gold=1")
    refused = False
except ValueError:
    refused = True
check("an unknown kind is refused", refused)

# the plan
start = (0.0, 0.0)
rng = np.random.RandomState(1)
kinds = ["currency", "unique", "remnant", "golden chest", "maps"]
targets = [(kinds[i % 5], float(x), float(y)) for i, (x, y) in enumerate(rng.uniform(-300, 300, (25, 2)))]
chain, score = e.plan(targets, start, 8, 100, 35, values)
places = [start] + [c[:2] for c in chain]
check("no more explosives than there are", 0 < len(chain) <= 8)
check("every explosive is in reach of the one before", all(e.apart([a], [b])[0, 0] <= 100 for a, b in zip(places, places[1:])))
check("what it says is uncovered lies in the blast", all(e.apart([c[:2]], [targets[i][1:]])[0, 0] <= 35 for c in chain for i in c[2]))
ids = [i for c in chain for i in c[2]]
check("nothing is counted twice", len(ids) == len(set(ids)))
total, remnants = 0, 0
for c in chain:
    remnants += sum(targets[i][0] == "remnant" for i in c[2])
    total += sum(values[targets[i][0]] for i in c[2]) * (1 + e.BOOST * remnants)
check("the score is that of the chain", abs(total - score) < 1e-6)
limited, _ = e.plan(targets, start, 8, 100, 35, values, max_remnants=1)
check("the limit on remnants holds", sum(targets[i][0] == "remnant" for c in limited for i in c[2]) <= 1)
kept, _ = e.plan(targets, start, 8, 100, 35, values, avoid=[(chain[0][0], chain[0][1], 30)])
check("nothing is placed where it cannot be", all(e.apart([c[:2]], [chain[0][:2]])[0, 0] > 30 for c in kept))
far = [("currency", 30.0, 0.0), ("golden chest", -290.0, 0.0)]
check("it travels past a near chest for a better one", 1 in [i for c in e.plan(far, start, 3, 100, 35, values)[0] for i in c[2]])

# marks made by hand
def uncovered(chain):
    return {i for c in chain for i in c[2]}


worst = min(set(range(25)) - uncovered(chain), key=lambda i: e.apart([start], [targets[i][1:]])[0, 0])
check("an important place is reached though the best chain leaves it out",
      worst in uncovered(e.plan(targets, start, 8, 100, 35, values, must=[worst])[0]))
first = chain[0][2][0] if chain[0][2] else ids[0]
off, _ = e.plan(targets, start, 8, 100, 35, values, forbid=[first])
check("no blast touches a forbidden one", all(e.apart([c[:2]], [targets[first][1:]])[0, 0] > 35 / e.MARGIN for c in off))
marks = Marks([("remnant", 10, 10), ("currency", 100, 10), ("unique", 110, 20)], (0, 0))
marks.important(12, 11)
check("a click near an icon means the icon", marks.must == [(10, 10)] and not marks.added)
marks.keep_off(10, 10)
check("one cannot be important and forbidden", marks.must == [] and marks.forbid == [(10, 10)])
marks.important(105, 15, 30)
check("a circle takes all icons in it", sorted(marks.must) == [(100, 10), (110, 20)] and marks.indexes(marks.must) == [1, 2])
marks.important(200, 200)
check("empty ground becomes a place of its own", marks.targets[-1] == ("marked place", 200, 200) and (200, 200) in marks.must)
again = Marks(marks.found)
again.restore(marks.state())
check("saved marks come back", again.state() == marks.state())
marks.undo()
check("undo takes back the last mark", len(marks.must) == 2 and not marks.added)
marks.keep_off(50, 50, 20)
marks.keep_off(52, 50)
check("a click in a red circle removes it", marks.avoid == [])

# the window, hidden, with made-up mouse events
try:
    import tkinter
    root = tkinter.Tk()
except Exception as error:
    print("SKIP the window: %s" % error)
else:
    root.withdraw()
    with tempfile.TemporaryDirectory() as folder:
        window = Window(root, Image.new("RGB", (600, 400)), Marks([("remnant", 100, 200), ("currency", 500, 200)], (300, 200)), 3, None,
                        110, 38, values, True, os.path.join(folder, "marks.json"), os.path.join(folder, "plan.png"))

        def mouse(x, y, button):
            x, y = window.on_canvas(x, y)
            return types.SimpleNamespace(x=x, y=y, num=button, state=0)

        window.press(mouse(100, 200, 1))
        window.release(mouse(100, 200, 1))
        window.start()
        until = time.time() + 30
        while time.time() < until and not os.path.exists(window.output):
            root.update()
            time.sleep(0.02)
        check("the window shows the plan for a marked remnant", "important: 1 of 1" in window.status.get())
        check("the marks are saved", os.path.exists(window.saved))
        check("the progress bar is gone when the plan is there", not window.fill.place_info())
        layer = lambda **more: np.asarray(marks_layer((300, 200), lambda x, y: (x / 2, y / 2), 0.5, window.marks, window.chain, 38,
                                                      dict(dict(lines=0, numbers=0, frames=0), **more)))[..., 3]
        window.marks.must = []
        check("everything faded out leaves the map free", not layer().any())
        check("the lines get fainter", 0 < layer(lines=30).max() < layer(lines=90).max())
        # Shift+click on the detonator is all it takes: no Enter needed
        window.marks.start, window.chain = None, []
        window.start()
        check("a plan without a detonator says what is missing", "Shift+click" in window.status.get())
        event = mouse(300, 200, 1)
        event.state = 1
        window.press(event)
        window.release(event)
        check("the plan starts by itself after the detonator is marked", window.status.get().startswith("Planning"))
        until = time.time() + 30
        while time.time() < until and ("Uncovers" not in window.status.get() or "better one" in window.status.get()):
            root.update()
            time.sleep(0.02)
        check("and is shown", bool(window.chain))
        window.close()

# against every order of the targets themselves: spots between targets can only add to it
for seed in range(4):
    few = [(kinds[i], float(x), float(y)) for i, (x, y) in enumerate(np.random.RandomState(seed).uniform(-120, 120, (5, 2)))]
    exact = 0
    for n in range(1, 4):
        for order in itertools.permutations(few, n):
            route = [start] + [t[1:] for t in order]
            if any(e.apart([a], [b])[0, 0] > 100 for a, b in zip(route, route[1:])):
                continue
            done, remnants, worth = set(), 0, 0
            for spot in route[1:]:
                new = [t for t in few if t not in done and e.apart([spot], [t[1:]])[0, 0] <= 35]
                done.update(new)
                remnants += sum(t[0] == "remnant" for t in new)
                worth += sum(values[t[0]] for t in new) * (1 + e.BOOST * remnants)
            exact = max(exact, worth)
    check("at least as good as every order, case %d" % seed, e.plan(few, start, 3, 100, 35, values)[1] >= exact - 1e-6)

# the icons: two drawn ones on noisy, yellowish ground
ground = np.clip(rng.normal((130, 105, 60), 25, (300, 400, 3)), 0, 255).astype("uint8")
image = Image.fromarray(ground)


def drawn(colour, mark):
    art = Image.new("RGBA", (23, 23), (0, 0, 0, 0))
    pen = ImageDraw.Draw(art)
    pen.ellipse((1, 1, 21, 21), fill=colour)
    pen.rectangle(mark, fill="black")
    return art


looks = {"currency": [drawn("#ffd020", (6, 4, 10, 18))], "unique": [drawn("#d03010", (4, 9, 18, 13))]}
for kind, x, y in (("currency", 100, 80), ("unique", 300, 200), ("currency", 200, 250)):
    image.paste(looks[kind][0], (x - 11, y - 11), looks[kind][0])
found = sorted((k, x, y) for k, x, y, _ in e.find_icons(image, looks))
check("the icons are found where they are and nothing else is", found == [("currency", 100, 80), ("currency", 200, 250), ("unique", 300, 200)])
looks = {"golden chest": [e.learn(image, "golden chest", 300, 200)]}
check("a learned icon is found again", [f[:3] for f in e.find_icons(image, looks)] == [("golden chest", 300, 200)])

# half of a detonator under a label
wide = Image.fromarray(np.random.RandomState(1).randint(40, 90, (1440, 900, 3), np.uint8))
art = drawn("#c0a060", (9, 3, 12, 19))
ImageDraw.Draw(art).rectangle((4, 13, 18, 16), fill="#403020")
wide.paste(art, (600 - 11, 700 - 11), art)
check("a detonator in the open is certain", e.detonator(wide, [("detonator", 600, 700, 0.9)]) == ((600, 700), True))
ImageDraw.Draw(wide).rectangle((585, 688, 595, 712), fill="white")
place, sure = e.detonator(wide, [], [art])
check("a covered detonator is found as a guess", place is not None and abs(place[0] - 600) < 3 and abs(place[1] - 700) < 3 and not sure)
empty = Image.fromarray(np.random.RandomState(2).randint(40, 90, (1440, 900, 3), np.uint8))
check("no detonator is guessed on bare ground", e.detonator(empty, [], [art]) == (None, False))

print("%d failure(s)" % len(failures))
sys.exit(1 if failures else 0)
