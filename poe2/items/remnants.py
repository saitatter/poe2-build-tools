"""What each choice in the list of a remnant is worth, read from a picture of the screen, taken when the user presses Alt+E in the game.

Usage: python -m poe2.items.remnants picture.png
       python -m poe2.items.remnants --serve      a picture for each path on stdin; what the app keeps running
       python -m poe2.items.remnants --look-up "Skill Level 20: Repulsion" ...  the picture of each choice, and what gems are listed for
The words are read by the text recognition of Windows, on this computer. The prices are those of poe.ninja, which are kept for an
hour; only for skill and support gems, which it does not have, the trade site is asked, once for each. Nothing is sent to the game.
"""
import argparse, base64, difflib, json, os, re, subprocess, sys, tempfile, threading

from PIL import Image

from poe2.core import cli
from poe2.items import stash_icons
from poe2.items.triage import PROGRESS
from poe2.trade.market import Market, MarketError, RateLimited, asking
from poe2.trade.rates import Rates
from poe2.trade.site import TRADE

LEFT = 0.55       # the list lies in this part of the screen, as a share of its height
SAME_EDGE = 0.012  # the choices end at the same place on the right, give or take this share of the height
LARGER = 1.5      # small letters are read better in a larger picture
PATIENCE = 30     # seconds for one picture
ALIKE = 0.84      # how much of a name has to be read right
REWARD = re.compile(r"(?i)\W*([\dli|]+\s*[x\u00d7]\s|skill\b|support\b|unique\b|uncut\b)")  # how a choice without a price can begin
UNPRICED = 3      # lines ending at one edge that make a list, when no name in it has a price
GEMS = {"skill": (17, 19), "spirit": (17, 19), "support": (1, 5)}  # poe2wiki: what drops from area level 78 on; the list does not say the level
READ = r"""
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Storage.StorageFile, Windows.Storage, ContentType=WindowsRuntime]
$null = [Windows.Media.Ocr.OcrEngine, Windows.Foundation, ContentType=WindowsRuntime]
$null = [Windows.Graphics.Imaging.BitmapDecoder, Windows.Graphics, ContentType=WindowsRuntime]
$null = [Windows.Globalization.Language, Windows.Globalization, ContentType=WindowsRuntime]
$task = @([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0]
function Get-Answer($asked, $kind) { $run = $task.MakeGenericMethod($kind).Invoke($null, @($asked)); $run.Wait(); $run.Result }
$engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromLanguage([Windows.Globalization.Language]::new('en-US'))
if (-not $engine) { $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages() }
if (-not $engine) { exit 1 }
while ($asked = [Console]::In.ReadLine()) {
  try {
    $path = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($asked))
    $file = Get-Answer ([Windows.Storage.StorageFile]::GetFileFromPathAsync($path)) ([Windows.Storage.StorageFile])
    $stream = Get-Answer ($file.OpenAsync([Windows.Storage.FileAccessMode]::Read)) ([Windows.Storage.Streams.IRandomAccessStream])
    $decoder = Get-Answer ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder])
    $picture = Get-Answer ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])
    $found = Get-Answer ($engine.RecognizeAsync($picture)) ([Windows.Media.Ocr.OcrResult])
    $lines = @(foreach ($line in $found.Lines) {
      $words = @(foreach ($word in $line.Words) { $word })
      $last = $words[-1].BoundingRect
      ,@([double]$words[0].BoundingRect.Y, [double]($last.X + $last.Width), $line.Text)
    })
    $stream.Dispose()
    [Console]::Out.WriteLine((ConvertTo-Json -InputObject $lines -Compress -Depth 3))
  } catch {
    [Console]::Out.WriteLine('null')
  }
}
"""


def part_of(image):
    """The part of the screen with the list; a picture that was cut out already stays whole."""
    wide, high = image.size
    return image.crop((0, 0, round(high * LEFT), high)) if wide > high * 1.3 else image


class Reader:
    """The text recognition of Windows, started once and asked for one picture after another: starting it takes longer than reading."""

    def __init__(self):
        if os.name != "nt":
            raise ValueError("pictures can be read on Windows only")
        self.process = subprocess.Popen(["powershell", "-NoProfile", "-NonInteractive", "-EncodedCommand", base64.b64encode(READ.encode("utf-16-le")).decode()],
                                        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, encoding="utf-8",
                                        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))

    def lines(self, image):
        """[(top, right end, text)] of the lines in a picture."""
        handle, path = tempfile.mkstemp(suffix=".png")
        os.close(handle)
        late = threading.Timer(PATIENCE, self.process.kill)
        try:
            image.resize((round(image.width * LARGER), round(image.height * LARGER)), Image.LANCZOS).save(path, compress_level=1)
            late.start()
            self.process.stdin.write(base64.b64encode(path.encode("utf-8")).decode() + "\n")
            self.process.stdin.flush()
            found = json.loads(self.process.stdout.readline() or "null")
        except (OSError, ValueError):
            found = None
        finally:
            late.cancel()
            os.remove(path)
        if found is None:
            raise ValueError("Windows could not read the picture; is a language with text recognition installed?")
        return [(top / LARGER, right / LARGER, text) for top, right, text in found]

    def close(self):
        self.process.kill()
        self.process.wait()


def read_lines(image):
    """[(top, right end, text)] of the lines in one picture. Windows only."""
    reader = Reader()
    try:
        return reader.lines(image)
    finally:
        reader.close()


def letters(text):
    return re.sub(r"[^a-z0-9]", "", text.lower())


def split(text):
    """(how many or None when that could not be read, name) of a choice. The recognition takes a 1 for an l or an I."""
    found = re.match(r"\W*([\dlI|]*)\s*[xX\u00d7]\s*(?=[A-Z])(.+)", text)
    if not found:
        return 1, text.strip()
    count = re.sub(r"[lI|]", "1", found.group(1))
    return int(count) if count else None, found.group(2).strip()


def known_price(name, values):
    """(name as poe.ninja has it, value, highest value) or None. A gem without its level has a range."""
    gem = re.match(r"uncut(skill|spirit|support)gem", letters(name))
    if gem:
        low, high = GEMS[gem.group(1)]
        level = re.search(r"(\d+)\D*$", name)
        if level:
            low = high = int(level.group(1))
        prices = [p for p in (values.get("uncut %s gem (level %d)" % (gem.group(1), n)) for n in range(low, high + 1)) if p is not None]
        said = "Uncut %s Gem (Level %s)" % (gem.group(1).capitalize(), low if low == high else "%d-%d" % (low, high))
        return (said, min(prices), max(prices)) if prices else (said, None, None)
    names = {letters(key): key for key in values if " " in key}
    found = difflib.get_close_matches(letters(name), names, 1, ALIKE)
    if not found:
        return None
    key = names[found[0]]
    return re.sub(r"(?<![\w'])(?!of\b|the\b|to\b)[a-z]", lambda first: first.group().upper(), key), values[key], values[key]


def gem_of(name):
    """(name of the gem, its level or None) of a choice such as "Skill Level 20: Repulsion" or "Support: Concussive Runes", else None."""
    found = re.match(r"(?i)\W*(?:skill|support)(?:\s+level\s+(\d+))?\s*:\s*(.+)", name)
    return found and (found.group(2).strip(), int(found.group(1)) if found.group(1) else None)


def gem_price(market, name):
    """(what the cheapest listings of this gem ask in exalted or None, the address of its picture or ""). name: a choice as gem_of() knows it."""
    wanted, level = gem_of(name)
    names = market.cached("gem names", 168, lambda: [e["type"] for g in market.get(TRADE + "/data/items", policy="data")["result"]
                                                     if g["label"] == "Gems" for e in g["entries"]])
    kind = next((n for n in names if letters(n) == letters(wanted)), None)  # the site minds the capitals
    if not kind:
        return None, ""

    def ask():
        query = {"status": {"option": "securable"}, "type": kind, "stats": [{"type": "and", "filters": []}]}
        if level:
            query["filters"] = {"misc_filters": {"filters": {"gem_level": {"min": level, "max": level}}}}
        result, listings = market.search(query), []
        values = market.prices(result, None, None, listings)
        total = result.get("total", len(values))
        return {"matches": total, "typical": asking(values, total) if values else None, "how": "gems of this name",
                "icon": next((entry["item"]["icon"] for entry, _ in listings if (entry.get("item") or {}).get("icon")), "")}
    found = market.remember("gem with picture %s %s" % (kind, level), ask)
    return found["typical"], found.get("icon", "")


def picture_address(market, name):
    """The address of the picture the trade site shows for a thing it trades by name, or ""."""
    pictures = market.cached("static pictures", 168, lambda: {letters(e["text"]): e["image"] for g in market.get(TRADE + "/data/static", policy="data")["result"]
                                                              for e in g["entries"] if e.get("text") and e.get("image")})
    name = re.sub(r"(Level \d+)-\d+", r"\1", re.sub(r" Pile$", "", name))  # the list says neither how much of it nor the level of a gem
    address = pictures.get(letters(name), "")
    return stash_icons.IMAGES + address if address.startswith("/") else address


def look_up(names, market=None, folder=None, get=stash_icons.download):
    """Says of each choice, as it is known: {"name", "value" of a gem in exalted, "icon": the file with its picture or None}."""
    market, folder = market or Market(), folder or os.path.join(stash_icons.FOLDER, "items")
    for name in names:
        value, address = None, ""
        try:
            value, address = gem_price(market, name) if gem_of(name) else (None, picture_address(market, name))
        except RateLimited as error:  # nothing more is sent; the app asks again after the wait
            print(PROGRESS + json.dumps({"phase": "limit", "wait": error.wait}), flush=True)
            return
        except MarketError:
            pass
        print(PROGRESS + json.dumps({"phase": "found", "name": name, "value": value, "icon": address and stash_icons.item_picture(address, folder, get)}), flush=True)


def choices(lines, values, high):
    """The choices from the top down: [{"name", "count", "low", "high", "top", "edge"}], the prices for all of a stack, None when not known,
    and where each is: the top of its line and the right end of the list, in pixels of the picture.
    lines: read_lines(); high: height of the picture. The list is told from all other words by its right edge."""
    before = [line for line in lines if re.match(r"(?i)\W*(skill|support)(\s+level\s+\d+)?\s*:\W*$", line[2])]  # sometimes read apart from the name
    for top, right, prefix in before:
        lines = [(t, r, "%s %s" % (prefix, text) if abs(t - top) <= high * SAME_EDGE and r > right else text) for t, r, text in lines if text != prefix or t != top]
    read = []
    for top, right, text in lines:
        count, name = split(text)
        read.append((top, right, count, name, known_price(name, values)))
    known = [row for row in read if row[4]]
    near = lambda edge: [row for row in known if abs(row[1] - edge) <= high * SAME_EDGE]
    if not known:  # skills, supports and the like: then the shape of the list tells it
        edges = [right for _, right, text in lines if REWARD.match(text)]
        column = lambda edge: [row for row in read if abs(row[1] - edge) <= high * SAME_EDGE]
        edge = max(edges, key=lambda e: len(column(e)), default=None)
        if edge is not None and len(column(edge)) >= UNPRICED:
            known = column(edge)
    edge = max((row[1] for row in known), key=lambda e: (len(near(e)), e), default=None)
    if edge is None or len(near(edge)) == 1 and not re.match(r"\W*[\dlI|]+\s*[xX\u00d7]", next(text for _, right, text in lines if right == edge)):
        return []  # the name of a single orb is on the screen for many reasons
    first, last = near(edge)[0][0], near(edge)[-1][0]
    room = high * 0.05  # one line above and below the known ones may be a choice without a price
    found = []
    for top, right, count, name, price in sorted(read, key=lambda row: row[0]):
        if abs(right - edge) > high * SAME_EDGE or not first - room <= top <= last + room or len(letters(name)) < 4:
            continue
        said, low, most = price or (name, None, None)
        found.append({"name": said, "count": count, "low": None if low is None else low * (count or 1), "high": None if most is None else most * (count or 1),
                      "top": top, "edge": edge})
    return found


def answers(path, read):
    """What the app is told about a picture, at once. read: gives the lines of an image. When the prices have to be downloaded first,
    the list is told with the old ones and "more" before it is told again with the new."""
    with Image.open(path) as whole:
        image = part_of(whole.convert("RGB"))
    rates = Rates()  # new for each picture: the prices may have been read again since the last
    lines = read(image)

    def told(values, **more):
        rows = choices(lines, values, image.height)
        return dict({"phase": "choices", "picture": path, "rows": rows, "rates": {"divine": values.get("divine"), "chaos": values.get("chaos")}}, **more)
    old, fresh = rates.kept()
    if not fresh and old:
        early = told(old, more=True)
        if early["rows"]:
            yield early
    yield told(rates.ninja())


def serve():
    """Answers each path on stdin, until that closes."""
    for stream in (sys.stdin, sys.stdout):
        stream.reconfigure(encoding="utf-8")
    reader = None
    for line in sys.stdin:
        path = line.strip()
        try:
            if reader is None or reader.process.poll() is not None:
                reader = Reader()
            if not path:  # only to be ready before the first picture
                continue
            for said in answers(path, reader.lines):
                print(PROGRESS + json.dumps(said), flush=True)
        except Exception as error:  # this picture failed; the next one is still read
            print(PROGRESS + json.dumps({"phase": "choices", "picture": path, "failed": str(error)}), flush=True)
    if reader:
        reader.close()


def main():
    options = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    options.add_argument("picture", nargs="?")
    options.add_argument("--serve", action="store_true")
    options.add_argument("--look-up", nargs="+")
    args = options.parse_args()
    if args.look_up:
        return cli.run(lambda: look_up(args.look_up) or "")
    if args.serve:
        return serve()
    if not args.picture:
        options.error("a picture is needed")

    def run():
        for said in answers(args.picture, read_lines):
            print(PROGRESS + json.dumps(said), flush=True)
        return ""
    cli.run(run)


if __name__ == "__main__":
    sys.exit(main())
