"""Check the controlled two-display watermark images without trusting the app renderer."""
import hashlib
import importlib.util
import json
from pathlib import Path
import re
import sys
import zlib

spec = importlib.util.spec_from_file_location("fonts", Path(__file__).with_name("font_docs.py"))
fonts = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fonts)
ink, pairs, mask = fonts.ink, fonts.pairs, fonts.mask
require, same = mask.require, mask.same
BLUE = bytes.fromhex("256fe3ff")
CLOCK = (605, 600)
POSITIONS = ((0, 0), (1, 0), (2, 0), (1, 1), (0, 2), (1, 2), (2, 2))


def document(stamp, row, label, size):
    width, height = size
    require(type(width) is int and type(height) is int and 0 < width <= 8192 and 0 < height <= 8192
            and width*height <= 16777216, "unbounded image")
    png = mask.read_watermark(stamp, label+"-raw.png")
    same(row, dict(stage=label, fresh=True, width=width, height=height,
                   sha=hashlib.sha256(png).hexdigest().upper()), "wrong image")
    pairs.inflate(png, width, height)
    rgba = ink.decode(png, width, height)
    require(rgba[3::4] == b"\xff"*(width*height), "nonopaque output")
    return rgba


def position(base, pixels, size, dpi, anchor):
    w, h = size
    changed = []
    for y in range(h):
        start, end = y*w*4, (y+1)*w*4
        if base[start:end] != pixels[start:end]:
            # Most scanlines are flat background. Only visit the modified rows.
            changed.extend((i//4, y) for i in range(0, w*4, 4)
                           if pixels[start+i:start+i+4] != base[start+i:start+i+4])
    require(len(changed) >= 90 and len(changed) < 50000, "unexpected ink coverage")
    xx, yy = zip(*changed)
    bounds = []
    for values, extent, axis in zip((xx, yy), size, anchor, strict=True):
        low, high = min(values), max(values)+1
        # The fixture removes two physical pixels from each side.
        distance = (low, (low+high-extent)/2, extent-high)[axis]
        expected = 0 if axis == 1 else 16*dpi/96-2
        require(abs(distance-expected) <= 1, "misplaced ink")
        bounds.append((low, high))
    (left, right), (top, bottom) = bounds
    require(right-left > 40 and bottom-top > 28, "missing second line")
    patch = b"".join(pixels[(y*w+left)*4:(y*w+right)*4] for y in range(top, bottom))
    require(patch.count(BLUE) >= 90, "missing solid blue")
    return right-left, bottom-top, patch


def raster_rows(pixels, dpi, count):
    w, h = CLOCK
    background = bytes.fromhex(mask.COLORS[dpi][1:]+"ff")*w
    stride = w*4
    data = [pixels[i:i+stride] for i in range(0, len(pixels), stride)]
    rows = [y for y, line in enumerate(data) if line != background]
    require(len(data) == h and rows and abs(h+2-max(rows)-1-16*dpi/96) <= 1, "clock edge")
    # The fixture uses 16 DIP Consolas at 1.25 line spacing (20 or 25 pixels).
    pitch = 20*dpi//96
    first = rows[0]-2
    require(first >= 0 and rows[-1] < first+pitch*count, "clock overflow")
    lines = [data[first+i*pitch:first+(i+1)*pitch] for i in range(count)]
    for line in lines:
        require(len(line) == pitch and line[0] == line[-1] == background and
                sum(row.count(BLUE) for row in line) >= 5, "blank or merged clock line")
    return lines


def milliseconds(actual, examples):
    # Every reference line differs only in the final three digits. Identify
    # those columns from changes across 000, 111, ... 999, without a font API.
    require(len(examples) == 10 and len(actual) > 0 and all(len(line) == len(actual) for line in examples),
            "reference count")
    width = len(actual[0])
    require(width % 4 == 0 and all(len(row) == width for line in [actual, *examples] for row in line),
            "reference bounds")
    columns = [i for i in range(0, width, 4)
               if any(row[i:i+4] != ref[i:i+4] for line in examples[1:]
                      for row, ref in zip(line, examples[0], strict=True))]
    require(columns and 12 <= (columns[-1]-columns[0])//4 <= 48, "digit span")
    x, length = columns[0]//4, (columns[-1]-columns[0])//4+1
    # Include static pixels on both ends, so extra text anywhere is rejected.
    cuts = [0, 4*(x+round(length/3)), 4*(x+round(2*length/3)), width]
    value = 0
    for start, end in zip(cuts, cuts[1:]):
        hits = [n for n, line in enumerate(examples) if all(
            ref[start:end] == row[start:end] for ref, row in zip(line, actual, strict=True))]
        require(len(hits) == 1, "unrecognized or ambiguous milliseconds")
        value = 10*value+hits[0]
    return value


def compare_clock(candidate, literal, timing, dpi):
    low, high = timing["low"], timing["high"]
    require(type(low) is type(high) is int and 0 <= low <= high < 1000 and
            type(timing["elapsed_ms"]) is int and timing["elapsed_ms"] >= 1250, "clock interval")
    same(timing, dict(dpi=dpi, low=low, high=high, elapsed_ms=timing["elapsed_ms"], restyled=True,
                      literal_reference=False), "wrong timing phase")
    current = raster_rows(candidate, dpi, 11)
    expected = raster_rows(literal, dpi, 20)
    for i in range(11):
        if i != 8:
            require(current[i] == expected[i], "changed date or time after restyling")
    value = milliseconds(current[8], [expected[8], *expected[11:]])
    require(low <= value <= high, "wrong millisecond interval")


def measure(stamp, digest):
    def get(name):
        return mask.read_watermark(stamp, name)

    setup = mask.one(get("setup.json"))
    mode = mask.one(get("mark-setup.json"))
    require(re.fullmatch("[A-F0-9]{64}", digest) and setup["locale"] in ("zh", "en"), "identity")
    same(setup, dict(sha=digest, locale=setup["locale"], source="generated HWND", clipboard="isolated",
                     suite="InkWatermark", ambient_conflict=False), "wrong binary or fixture")
    external = mode["external"]
    require(external in ([], [65]) and type(mode["order_reversed"]) is bool, "shortcut conflict")
    same(mode["required"], [32, 49, 83, 84, 88, 118] if external else [32, 49, 65, 83, 84, 88], "chords")
    same(mask.one(get("result.json")), dict(status="passed", suite="InkWatermark", outputs=22,
                                          dpi=[120, 96]), "incomplete run")
    order = [96, 120] if mode["order_reversed"] else [120, 96]
    presets = ((dpi, n) for dpi in order for n in range(11))
    for item, (dpi, n) in zip(mask.rows(get("mark-options.jsonl")), presets, strict=True):
        width = item["width"]
        require(type(width) is int and (134 if n == 10 else 24)*dpi/96 <= width <= 205*dpi/96,
                "timestamp label width")
        same(item, dict(dpi=dpi, index=n, exact=True, focus=True, inside=True, width=width),
             "timestamp option order")
    images = mask.rows(get("mark-images.jsonl"))
    times = mask.rows(get("mark-clock.jsonl"))
    observations = mask.rows(get("watermark.jsonl"))
    require(len(images) == 22 and len(observations) == 16 and len(times) == 2, "missing or repeated image")
    result = []
    for index, dpi in enumerate(order):
        entries = images[index*11:(index+1)*11]
        first = entries[0]
        size = first["width"], first["height"]
        require(size[0] >= 900 and size[1] >= 700, "small source")
        name = f"{dpi}-watermark-"
        base = document(stamp, first, name+"-1", size)
        require(BLUE not in base, "uncontrolled source")
        reference = None
        for n in range(8):
            row = observations[8*index+n]
            require(row["stage"] == name+str(n) and row["position"] == n and
                    (row["width"], row["height"]) == size and len(row["blue"]) == 9, "wrong mark")
            pixels = document(stamp, entries[n+1], name+str(n), size)
            if not n:
                w, h = size
                populated = 0
                for group in range(9):
                    x, y = group%3, group//3
                    hits = sum(pixels[4*(r*w+x*w//3):4*(r*w+(x+1)*w//3)].count(BLUE)
                               for r in range(y*h//3, (y+1)*h//3))
                    populated += hits > 4
                require(populated >= 6, "missing tile coverage")
                continue
            patch = position(base, pixels, size, dpi, POSITIONS[n-1])
            if reference is None:
                reference = patch
            require(patch == reference, "anchor changed glyphs")
        candidate = document(stamp, entries[9], name+"clock", CLOCK)
        literal = document(stamp, entries[10], name+"reference", CLOCK)
        compare_clock(candidate, literal, times[index], dpi)
        result.append(dict(dpi=dpi, positions=7, tiles=populated, templates=11, dimensions=size,
                           restyled_after_ms=times[index]["elapsed_ms"]))
    return result


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("usage: watermarks.py STAMP SHA256")
    try:
        print(json.dumps(measure(*sys.argv[1:])))
    except (ArithmeticError, ValueError, KeyError, IndexError, TypeError, OSError, zlib.error) as exc:
        raise SystemExit(f"Invalid watermark evidence ({type(exc).__name__})") from None
