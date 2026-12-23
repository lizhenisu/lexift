"""Check the actual straight RGBA output against a geometric reference."""
import importlib.util
import json
from pathlib import Path
import re
import struct
import sys
import zlib

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("controlled_png", ROOT / "scripts/export/verify.py")
PNG = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(PNG)
W, H = 360, 184
BORDER = (48, 163, 213)
SHADOW = (160, 160, 160)


def coverage(x, y, w, h, radius):
    if not (0 <= x < w and 0 <= y < h):
        return 0
    x, y = min(x, w - 1 - x), min(y, h - 1 - y)
    if x >= radius or y >= radius:
        return 16
    centers = (0.125, 0.375, 0.625, 0.875)
    return sum((radius - x - i)**2 + (radius - y - j)**2 <= radius**2
               for i in centers for j in centers)


def premul(rgb, alpha):
    return (*((channel * alpha + 127) // 255 for channel in rgb), alpha)


def straight(top, bottom):
    r, g, b, a = (x + ((255 - top[3]) * y + 127) // 255 for x, y in zip(top, bottom))
    if not a:
        return bytes(4)
    return bytes((*((value * 255 + a // 2) // a for value in (r, g, b)), a))


def falloff(pad):
    # The 25 recorded opacity stops are part of the legacy 1:1 pixel contract.
    stops = (180, 155, 133, 110, 90, 73, 60, 49, 40, 33, 27, 22, 17, 14, 11, 9, 8, 6, 5, 4, 3, 2, 2, 2, 0)
    opacity = [180]
    for distance in range(pad):
        i, fraction = divmod(24 * 256 * distance // pad, 256)
        opacity.append(stops[i] + ((stops[i + 1] - stops[i]) * fraction + 128) // 256)
    return opacity


def reference(mode, source):
    radius, pad = {
        "plain": (0, 0), "rounded": (5, 0), "limit": (92, 0), "shadow": (0, 50),
        "border": (0, 49), "both": (5, 49),
    }[mode]
    PNG.WIDTH = W + pad * 2
    PNG.HEIGHT = H + pad * 2
    PNG.STRIDE = PNG.WIDTH * 4
    PNG.IHDR = struct.pack(">IIBBBBB", PNG.WIDTH, PNG.HEIGHT, 8, 6, 0, 0, 0)
    shadow = falloff(pad)
    opaque = bytes((*source, 255))

    def pixel(x, y):
        i, j = x - pad, y - pad
        count = coverage(i, j, W, H, radius)
        if count == 16:
            return opaque
        top = tuple((c * count + 8) // 16 for c in opaque)
        if mode == "shadow":
            dx, dy = max(0, -i, i + 1 - W), max(0, -j, j + 1 - H)
            alpha = (shadow[dx] * shadow[dy] + 90) // 180
            bottom = premul(SHADOW, alpha)
        elif pad:
            border = coverage(x, y, PNG.WIDTH, PNG.HEIGHT, pad + radius if radius else 0)
            bottom = premul(BORDER, (255 * border + 8) // 16)
        else:
            bottom = (0,) * 4
        return straight(top, bottom)
    PNG.expected = pixel


def verify(profile, target, mode, color):
    if not re.fullmatch(r"o(en|zh)(96|120)-[a-f0-9]{32}", profile):
        raise ValueError("profile")
    if target not in ("capture-copy.png", "output.png") or not re.fullmatch("#[0-9A-F]{6}", color):
        raise ValueError("profile")
    path = ROOT / "target/m3/profiles" / profile / target
    if path.resolve(strict=True) != path or not path.is_file() or path.stat().st_size > 1_000_000:
        raise ValueError("scope")
    reference(mode, bytes.fromhex(color[1:]))
    return dict(width=PNG.WIDTH, height=PNG.HEIGHT, count=PNG.WIDTH * PNG.HEIGHT,
                rgba=PNG.decode(path.read_bytes()))


def check():
    # The shared decoder mutates one channel in its rejection case. Ensure
    # the sample is opaque and nonzero so the mutation is significant.
    for mode in ("rounded", "shadow", "both"):
        reference(mode, (140, 190, 70))
        PNG.self_test()
    if PNG.expected(0, 0) != bytes(4) or PNG.expected(48, 90) != bytes((*BORDER, 255)):
        raise ValueError("boundary")
    if coverage(0, 0, W, H, 92) != 0 or coverage(1, 1, W, H, 5) not in range(1, 16):
        raise ValueError("coverage")
    return dict(checked=True)


if __name__ == "__main__":
    try:
        print(json.dumps(check() if sys.argv[1:] == ["--check"] else verify(*sys.argv[1:])))
    except (ValueError, OSError, TypeError, KeyError, struct.error, zlib.error):
        sys.exit("Controlled screenshot output or scope mismatch")
