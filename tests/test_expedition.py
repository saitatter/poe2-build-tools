"""Offline tests of the Expedition planner; needs numpy, scipy and Pillow. Usage: python test_expedition.py"""
import itertools, os, sys

import numpy as np
from PIL import Image, ImageDraw
from scipy import ndimage

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from poe2.items import expedition as e, expedition_counter
from poe2.items.expedition_marks import Marks, marks_layer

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

# explosives that lie already
marks = Marks(targets, start)
whole = marks.plan(8, 100, 35, values)[0]
marks.placed = [whole[0][:2]]
rest = marks.plan(8, 100, 35, values, keep=whole[1:])[0]
check("the rest of the plan starts at the last placed explosive", len(rest) <= 7 and e.apart([marks.placed[0]], [rest[0][:2]])[0, 0] <= 100)
check("what is uncovered already is not planned again", not marks.covered(35) & uncovered(rest) and marks.covered(35) >= set(whole[0][2]))
aside = whole[0][0] + 5, whole[0][1]
check("an explosive a little aside keeps the plan, one far away does not", marks.follows(aside, whole, 200, 60) and not marks.follows((aside[0] + 40, aside[1]), whole, 200, 60))
check("one that misses what it was for does not keep it", not marks.follows(aside, [whole[0][:2] + ([next(i for i in range(25) if i not in marks.covered(120))],)] + whole[1:], 200, 60))
# the number of explosives that are left, from the game
counters = Image.open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "expedition_counter.png"))
check("the game's counter is read, and whether one is placed", [expedition_counter.read(counters.crop((0, y, 98, y + 36))) for y in range(0, 180, 36)]
      == [(15, False), (5, False), (18, False), (2, True), (14, True)])
check("a screen without it gives nothing", expedition_counter.on_screen(Image.new("RGB", (2560, 1440))) is None
      and expedition_counter.on_screen(Image.fromarray(np.random.RandomState(1).randint(0, 255, (1440, 2560, 3), "uint8"))) is None)
marks.left = 14, True
check("placed ones that were not seen count too", marks.tally(18) == 18 and marks.unseen == 3 and len(marks.plan(18, 100, 35, values)[0]) <= 14)
check("a number that is too low is corrected", marks.tally(10) == 15 and marks.unseen == 0)
marks.left = 15, False
check("with nothing placed the game's number is all", marks.tally(18) == 15 and marks.unseen == 0)
marks.left = None
marks.start, marks.placed = (0, 0), []
marks.lie([(60, 0)], [(60, 0)])
marks.lie([(60, 0), (90, 0)], [(90, 0)])
marks.lie([(60, 0), (90, 0), (30, 0)])
check("one that was only walked past is not the last", marks.placed == [(30, 0), (60, 0), (90, 0)] and marks.last == (90, 0))
marks.start = start
marks.placed = [c[:2] for c in whole]
check("with all placed there is nothing to plan", marks.plan(len(whole), 100, 35, values)[0] == [])
check("placed ones are put in the order of the chain", e.in_order((0, 0), [(90, 0), (30, 0), (60, 0)]) == [(30, 0), (60, 0), (90, 0)])

# walls: an outline with gaps around the ground, and a closed island in it
from poe2.items import expedition_walls as walls
noise = np.random.RandomState(7)
scene = Image.fromarray(np.clip(ndimage.gaussian_filter(noise.normal(0, 60, (1440, 1600)), 3)[..., None] + np.array((70, 58, 45)), 0, 255).astype("uint8"))
pen = ImageDraw.Draw(scene)
for line in ([(300, 300), (900, 260), (1200, 420)], [(1200, 450), (1180, 900), (700, 960)], [(670, 960), (320, 900), (300, 300)], [(600, 500), (820, 480), (850, 640), (640, 680), (600, 500)]):
    pen.line(line, fill=(110, 105, 150), width=3)
icons = [("currency", 420, 420), ("remnant", 1050, 500), ("unique", 500, 800), ("remnant", 1000, 820), ("detonator", 700, 380)]
outline = walls.outlines(scene)
ground = walls.ground(outline, icons)
check("ground inside the outline is open", walls.on(ground, [(400, 700), (950, 700), (700, 800), (1100, 600)]).all())
check("the island in it and what is outside are not, though the outline has gaps", not walls.on(ground, [(720, 580), (240, 600), (1260, 600), (700, 1020), (600, 220)]).any())
check("nothing is known outside the picture", not walls.on(ground, [(-5, 10), (99999, 10)]).any())
check("without icons there is no answer", walls.ground(outline, [("cave", 400, 400)]) is None)
marks = Marks([i for i in icons if i[0] != "detonator"], (700, 380), outline)
chain = marks.plan(15, 110, 38, values)[0]
check("no explosive is placed in a wall", len(chain) > 4 and walls.on(marks.ground(), [c[:2] for c in chain]).all())
# a wire does not go through a wall either
check("a wire through a wall is seen, one beside it is not", walls.crossed(ground, [(560, 580), (400, 700)], [(900, 580), (560, 760)]).tolist() == [True, False])
route = [(700, 380)] + [c[:2] for c in chain]
check("no wire is planned through a wall", not walls.crossed(marks.ground(), route[:-1], route[1:]).any() and not marks.broken(chain) and marks.broken([(560, 580), (900, 580)]))
marks.placed = [(720, 560)]
check("where an explosive lies the ground is open", walls.on(marks.ground(), [(720, 560)]).all())
marks.placed = []
# several pictures of one map: what is only on one of them fades
def flash(n):
    out = Image.new("RGB", scene.size)
    out.paste(scene, (12 * n, -8 * n))
    ImageDraw.Draw(out).line([(400 + 150 * n, 650), (500 + 150 * n, 800)], fill=(110, 105, 150), width=3)
    return out
sight = walls.Sight(walls.evidence(flash(0)))
at_first = sight.outlines()[0][330:395, 205:245].any()
for n in (1, 2, 3):
    sight.add(walls.evidence(flash(n), (12 * n, -8 * n)))
check("a false line goes when more pictures are laid together, the outline stays", at_first and not sight.outlines()[0][330:395, 205:245].any()
      and walls.on(walls.ground(sight.outlines(), icons), [(400, 700), (950, 700), (720, 580), (240, 600)]).tolist() == [True, True, False, False])
marks.important(720, 580)
check("a place marked by hand in a wall counts as open", walls.on(marks.ground(), [(720, 580)]).all())

layer = lambda **more: np.asarray(marks_layer((300, 200), lambda x, y: (x / 2, y / 2), 0.5, Marks([("remnant", 100, 200)], (300, 200)), chain, 38,
                                              dict(dict(lines=0, numbers=0, frames=0), **more)))[..., 3]
check("everything faded out leaves the map free", not layer().any())
check("the lines get fainter", 0 < layer(lines=30).max() < layer(lines=90).max())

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

# the map of a plan on a later picture
from poe2.items.expedition_follow import Finder, Follow
rng = np.random.RandomState(5)


def screen(moved, signs, ground, covered=()):
    out = ground.copy()
    for n, (sign, (x, y)) in enumerate(signs):
        if n not in covered:
            out.paste(sign, (x - 10 + moved[0], y - 10 + moved[1]))
    return out


grounds = [Image.fromarray(rng.randint(0, 120, (1440, 2560, 3), "uint8")) for _ in range(2)]
signs = [(Image.fromarray(rng.randint(0, 255, (21, 21, 3), "uint8")), (900 + 80 * (n % 4) + 5 * n, 450 + 90 * (n // 4))) for n in range(12)]
followed = Follow(screen((0, 0), signs, grounds[0]), [place for _, place in signs])
later = screen((-310, 205), signs, grounds[1], covered=(0, 3, 5, 6, 10))
check("a map that moved far is found on other ground, also half covered", followed.anywhere(later)[0] == (-310, 205))
chosen, box = followed.part((-303, 199), later.size)
check("then a small part with uncovered icons is enough", not set(chosen) & {0, 3, 5, 6, 10} and box[2] * box[3] < 200000
      and followed.near(later.crop((box[0], box[1], box[0] + box[2], box[1] + box[3])), (-303, 199), chosen=chosen, corner=box[:2])[0] == (-310, 205))
check("another map is not taken for it", followed.anywhere(screen((0, 0), [(Image.fromarray(rng.randint(0, 255, (21, 21, 3), "uint8")), p) for _, p in signs], grounds[1])) is None)
if sys.argv[1:2] == ["follow"]:
    import time
    a, b = (e.fit_height(Image.open(path)) for path in sys.argv[2:4])
    real = Follow(a, [f[1:3] for f in e.read(a) if f[0] not in e.MARKERS])
    for name, look in (("anywhere", lambda: real.anywhere(b)), ("a detonator", lambda: Finder().sees(b))):
        began = time.time()
        print(name, look(), "%.0f ms" % ((time.time() - began) * 1000))

print("%d failure(s)" % len(failures))
sys.exit(1 if failures else 0)
