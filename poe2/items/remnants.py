"""What each choice in the list of a remnant is worth, read from a picture of the screen, taken when the user presses Ctrl+C in the game.

Usage: python -m poe2.items.remnants picture.png
The words are read by the text recognition of Windows, on this computer. The prices are those of poe.ninja, which are kept for an
hour, so the trade site is not asked. Nothing is sent to the game.
"""
import argparse, base64, difflib, json, os, re, subprocess, sys, tempfile

from PIL import Image

from poe2.core import cli
from poe2.items.triage import PROGRESS
from poe2.trade.rates import Rates

LEFT = 0.55       # the list lies in this part of the screen, as a share of its height
SAME_EDGE = 0.012  # the choices end at the same place on the right, give or take this share of the height
LARGER = 1.5      # small letters are read better in a larger picture
ALIKE = 0.84      # how much of a name has to be read right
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
$file = Get-Answer ([Windows.Storage.StorageFile]::GetFileFromPathAsync($env:POE2_PICTURE)) ([Windows.Storage.StorageFile])
$stream = Get-Answer ($file.OpenAsync([Windows.Storage.FileAccessMode]::Read)) ([Windows.Storage.Streams.IRandomAccessStream])
$decoder = Get-Answer ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder])
$picture = Get-Answer ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])
$engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromLanguage([Windows.Globalization.Language]::new('en-US'))
if (-not $engine) { $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages() }
if (-not $engine) { throw 'Windows has no language with text recognition installed' }
$found = Get-Answer ($engine.RecognizeAsync($picture)) ([Windows.Media.Ocr.OcrResult])
$lines = @(foreach ($line in $found.Lines) {
  $words = @(foreach ($word in $line.Words) { $word })
  $last = $words[-1].BoundingRect
  ,@([double]$words[0].BoundingRect.Y, [double]($last.X + $last.Width), $line.Text)
})
$stream.Dispose()
ConvertTo-Json -InputObject $lines -Compress -Depth 3
"""


def part_of(image):
    """The part of the screen with the list; a picture that was cut out already stays whole."""
    wide, high = image.size
    return image.crop((0, 0, round(high * LEFT), high)) if wide > high * 1.3 else image


def read_lines(image):
    """[(top, right end, text)] of the lines in a picture. Windows only."""
    if os.name != "nt":
        raise ValueError("pictures can be read on Windows only")
    handle, path = tempfile.mkstemp(suffix=".png")
    os.close(handle)
    try:
        image.resize((round(image.width * LARGER), round(image.height * LARGER)), Image.LANCZOS).save(path, compress_level=1)
        done = subprocess.run(["powershell", "-NoProfile", "-NonInteractive", "-EncodedCommand", base64.b64encode(READ.encode("utf-16-le")).decode()],
                              env=dict(os.environ, POE2_PICTURE=path), stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=30,
                              creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    finally:
        os.remove(path)
    if done.returncode:
        raise ValueError("Windows could not read the picture; is a language with text recognition installed?")
    return [(top / LARGER, right / LARGER, text) for top, right, text in json.loads(done.stdout.decode("utf-8") or "[]")]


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


def choices(lines, values, high):
    """The choices from the top down: [{"name", "count", "low", "high"}], the prices for all of a stack, None when not known.
    lines: read_lines(); high: height of the picture. The list is told from all other words by its right edge."""
    read = []
    for top, right, text in lines:
        count, name = split(text)
        read.append((top, right, count, name, known_price(name, values)))
    known = [row for row in read if row[4]]
    near = lambda edge: [row for row in known if abs(row[1] - edge) <= high * SAME_EDGE]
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
        found.append({"name": said, "count": count, "low": None if low is None else low * (count or 1), "high": None if most is None else most * (count or 1)})
    return found


def main():
    options = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    options.add_argument("picture")
    args = options.parse_args()

    def run():
        with Image.open(args.picture) as whole:
            image = part_of(whole.convert("RGB"))
        rates = Rates()
        values = rates.ninja()
        rows = choices(read_lines(image), values, image.height)
        print(PROGRESS + json.dumps({"phase": "choices", "rows": rows, "rates": {"divine": values.get("divine"), "chaos": values.get("chaos")}}), flush=True)
        return ""
    cli.run(run)


if __name__ == "__main__":
    sys.exit(main())
