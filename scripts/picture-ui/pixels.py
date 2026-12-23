"""Generate one bounded synthetic RGBA fixture and verify every decoded output pixel."""
from pathlib import Path
import importlib.util
import json
import re
from math import floor
from functools import lru_cache
import struct
import sys
import zlib

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("controlled_png", ROOT / "scripts/export/verify.py")
PNG = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(PNG)
W, H = 400, 240


def source(x, y):
    # Exact premultiplication round trip. The white patch in JPEG must come
    # from the alpha channel. None of the opaque regions is white.
    if 160 <= x < 240 and 80 <= y < 160:
        return bytes((0, 0, 0, 0))
    if x < 20:
        return bytes((255, 0, 255, 128))
    if y < 40 and 280 <= x < 380:
        return bytes((244, 178, 69, 255))
    if x < 200:
        return bytes((59, 107, 216, 255))
    return bytes((31, 166, 136, 255))


@lru_cache(maxsize=8)
def monochrome(sample):
    # Work in premultiplied light with independent round-to-nearest math.
    # Grayscale, inversion, half contrast then a +25% brightness offset.
    *channels, alpha = sample
    if not alpha:
        return bytes(4)
    premul = [floor(c * alpha / 255 + 0.5) for c in channels]
    gray = floor(sum(c * w for c, w in zip(premul, (54, 183, 19))) / 256 + 0.5)
    middle = alpha / 2
    washed = floor(middle + (alpha - gray - middle) / 2 + 0.5)
    light = min(alpha, washed + floor(alpha / 4 + 0.5))
    straight = floor(light * 255 / alpha + 0.5)
    return bytes((straight, straight, straight, alpha))


def footprints(cuts, out):
    """Integrate constant color bands, extending the nearest outer pixel.

    A shrinking footprint is the mapped target cell. For magnification the
    footprint is one source pixel centered on the destination sample. Its
    overlap on either side of a discontinuity gives linear interpolation.
    """
    limit = cuts[-1]
    half = max(limit, out)
    for i in range(out):
        center = (2 * i + 1) * limit
        samples = []
        for lo, hi in zip(cuts, cuts[1:]):
            left = center - half if not lo else max(center - half, lo * 2 * out)
            right = center + half if hi == limit else min(center + half, hi * 2 * out)
            if left < right:
                samples.append((lo, right - left))
        assert sum(weight for _, weight in samples) == 2 * half
        yield tuple(samples)


@lru_cache(maxsize=512)
def area(xs, ys):
    total = 0
    channels = [0, 0, 0, 0]
    for x, wx in xs:
        for y, wy in ys:
            *rgb, alpha = source(x, y)
            # The fixture's only non-opaque RGB channels are 0 or 255.
            for c, value in enumerate(rgb):
                channels[c] += value * alpha // 255 * wx * wy
            total += wx * wy
            channels[3] += alpha * wx * wy
    *rgb, alpha = [(v + total // 2) // total for v in channels]
    if not alpha:
        return bytes(4)
    return bytes([(v * 255 + alpha // 2) // alpha for v in rgb] + [alpha])


def transform(op):
    if op == "source":
        PNG.WIDTH, PNG.HEIGHT, PNG.expected = W, H, source
    elif op == "rotate":
        PNG.WIDTH, PNG.HEIGHT, PNG.expected = H, W, lambda x, y: source(y, H - x - 1)
    elif op == "resize":
        PNG.WIDTH, PNG.HEIGHT, PNG.expected = W // 2, H // 2, lambda x, y: source(x * 2, y * 2)
    elif op == "unlocked":
        PNG.WIDTH, PNG.HEIGHT, PNG.expected = W // 2, H // 4, lambda x, y: source(x * 2, y * 4)
    elif op == "shrink-turn":
        transform("shrink")
        unturned = PNG.expected
        PNG.WIDTH, PNG.HEIGHT = 164, 274
        PNG.expected = lambda x, y: unturned(y, 163 - x)
    elif op in ("shrink", "enlarge", "one"):
        sizes = {"shrink": (274, 164), "enlarge": (560, 336), "one": (1, 1)}
        PNG.WIDTH, PNG.HEIGHT = sizes[op]
        cols = list(footprints((0, 20, 160, 200, 240, 280, 380, W), PNG.WIDTH))
        rows = list(footprints((0, 40, 80, 160, H), PNG.HEIGHT))
        PNG.expected = lambda x, y: area(cols[x], rows[y])
    elif op == "treatment":
        PNG.WIDTH, PNG.HEIGHT = W, H
        PNG.expected = lambda x, y: monochrome(source(W - 1 - x, H - 1 - y))
    elif op == "invert":
        def inverted(x, y):
            r, g, b, a = source(x, y)
            return bytes((255 - r, 255 - g, 255 - b, a)) if a else bytes(4)
        PNG.WIDTH, PNG.HEIGHT, PNG.expected = W, H, inverted
    else:
        raise ValueError("transform")
    PNG.STRIDE = PNG.WIDTH * 4
    PNG.IHDR = struct.pack(">IIBBBBB", PNG.WIDTH, PNG.HEIGHT, 8, 6, 0, 0, 0)


def chunk(tag, data):
    return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))


def fixture():
    rows = bytearray()
    for y in range(PNG.HEIGHT):
        rows.append(0)
        rows.extend(b"".join(PNG.expected(x, y) for x in range(PNG.WIDTH)))
    return (PNG.SIGNATURE + chunk(b"IHDR", PNG.IHDR) + chunk(b"IDAT", zlib.compress(rows))
            + chunk(b"IEND", b""))


def verify(profile, name, op):
    if not re.fullmatch(r"p(en|zh)(96|120)-[a-f0-9]{32}", profile):
        raise ValueError("identity")
    if name not in {"seed", "copied", "output", "fixture", "resized", "history-copy"}:
        raise ValueError("role")
    folder = ROOT / "target/m3/profiles" / profile
    if folder.resolve(strict=True) != folder or not folder.is_dir():
        raise ValueError("scope")
    transform(op)
    file = folder / ("fixture.png" if name == "seed" else name + ".png")
    if name == "seed":
        if op != "source":
            raise ValueError("seed")
        with file.open("xb") as stream:
            stream.write(fixture())
    if file.resolve(strict=True) != file or not file.is_file() or file.stat().st_size > 2_000_000:
        raise ValueError("input")
    return PNG.decode(file.read_bytes())


def self_test():
    values = {}
    for mode in ("source", "rotate", "resize", "unlocked", "treatment", "shrink", "shrink-turn", "enlarge", "one", "invert"):
        transform(mode)
        packed = fixture()
        values[mode] = PNG.decode(packed)
    transform("source")
    try:
        PNG.decode(packed)
    except ValueError as error:
        if error.args == ("rgba",):
            return values
    raise ValueError("negative control")


if __name__ == "__main__":
    try:
        if sys.argv[1:] == ["--check"]:
            print(json.dumps(self_test()))
        else:
            print(json.dumps({"rgba": verify(*sys.argv[1:])}))
    except (OSError, ValueError, TypeError, zlib.error, struct.error):
        sys.exit("Synthetic image fixture or pixel mismatch")
