"""How many explosives are left, from the number the game shows beside the flask of mana while you place them."""
import numpy as np
from PIL import Image
from scipy import ndimage

AREA = 870, 1232, 98, 36  # from the right edge, top, width, height on a screen 1440 high: the number and the button that takes one back
NUMBER, BUTTON = (0, 50), (62, 98)
INK, SURE, CLEAR = 90, 0.65, 0.15  # the light of a digit; how well one has to fit, and how much better than the next
# width by height, and 12 x 16 lights from 0 to f, of the digits of the game's font
DIGITS = [
    (0.69, "0006cfffb400008eb79efd4006ea1006efc23de400009ff67fb100004efabf9000001cfdef80000009ffff80000008ffff80000008ffffa0000008fddfc100000afbafe400002df66ff900006fc21bfe6003de5003cfea9dd600003aefea4000"),
    (0.49, "00000137beb200258ceffff56bdffecefff56ca74217fff501000004fff500000004fff500000004fff500000004fff500000004fff500000004fff500000004fff500000004fff500000004fff500000004fff500000004fff600000004fff8"),
    (0.63, "04adffec71008efd99dffb10efd2003dff8069600008ffc100000006ffc100000006ff900000000afe400000004ef900000001afc200000008fd300000006ed400000006ed400000005ec300000016ea20000001affdccccccccffffffffffe8"),
    (0.55, "039deffeb5104cfc757dff916ee30003eff603300000cff600000003efb20000003ce920000028de7100000038ceec6100000016eff7000000008ffd000000005fff000000005ffd00000001bfe600000029fe70111359dea3008bcdca730000"),
    (0.68, "0000003df500000002cff50000001adff50000007b7ff5000004d45ff500002c905ff500008c205ff50004e7005ff5001bc1005ff5006e82116ff622dfeeeeeffeed999999bffb850000005ff5000000005ff5000000005ff5000000005ff700"),
    (0.53, "07aaaaaaaaba0cfeeeeeedc70cd2111111100cc0000000000cc1000000000ce9875310000789bdfec8100000027dffb200000004dffa000000009ffe000000007fff000000008ffc00000003dfe50000004cfe60011359eea4006bcddb730000"),
    (0.60, "00017cefed81002bfd9667b602cfc300001109fe400000004ef9000000008ff601222000cfe67bdeda40eff85459ffd5ffe200019ffbffe200004efeefe300002effcff500002efe8ff900003efa2cfd30007fd305dfc647ed50004bfffea300"),
    (0.64, "effffffffffc4aceeedcdff700122212afb100000003ef500000000afb100000003ef500000000afb100000003ee5000000009fa000000003ee4000000009fa000000003ee4000000009fa000000003ee300000001af9000000004ca20000000"),
    (0.59, "004adefeb50007ed8559ee604ee400006fc18fe300002ec17ff910004e802bffb403b91003bffebc7100002bfffe8100018c8bfffb302ac3016dffd49e500003cffcee2000005efffe3000003efdcf9100019fe64cfb657bfd60039defec8300"),
    (0.60, "003aefffb40005de746cfd503df70003dfd39fe300008ff8dfe200005ffcffe200003efeffe400002effcffa10002eff5dffb6579ffe04addca66efb000111007ff800000001afe400000005ef904100004cfb209b8669efb20028cefec71000"),
]
LOOKS = [(shape, np.array([int(c, 16) for c in lights], float)) for shape, lights in DIGITS]


def digit(lights):
    """The digit in a cut out piece, None when none fits well."""
    shape, small = lights.shape[1] / lights.shape[0], np.asarray(Image.fromarray(lights).resize((12, 16), Image.BILINEAR), float).ravel()
    if not small.std():
        return None
    fits = [np.corrcoef(small, look)[0, 1] - 0.3 * abs(np.log(shape / wide)) for wide, look in LOOKS]
    best, second = sorted(fits)[:-3:-1]
    return fits.index(best) if best >= SURE and best - second >= CLEAR else None


def place(width):
    """(left, top, width, height) of the counter on a screen of this width that is 1440 high."""
    return (width - AREA[0],) + AREA[1:]


def read(area):
    """(explosives left, whether one is placed) from the picture of place(), None when the counter is not there."""
    lights = np.asarray(area.convert("L"))[:, slice(*NUMBER)]
    if np.median(lights) > 20:  # the number stands on black
        return None
    parts, _ = ndimage.label(lights > INK)
    found = sorted((at[1].start, digit(lights[at])) for at in ndimage.find_objects(parts) if at[0].stop - at[0].start >= 8)
    if not 1 <= len(found) <= 2 or any(value is None for _, value in found):
        return None
    button = np.asarray(area.convert("RGB"), float)[4:32, slice(*BUTTON)]
    return int("".join(str(value) for _, value in found)), bool((button[..., 2] - button[..., 0]).mean() > 20)  # blue while there is one to take back


def on_screen(image):
    """The same from a whole picture of the game, 1440 high."""
    x, y, wide, high = place(image.width)
    return read(image.crop((x, y, x + wide, y + high))) if x >= 0 else None
