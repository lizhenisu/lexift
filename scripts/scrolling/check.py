"""Verify synthetic desktop_probe output independently, down to every RGBA byte."""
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


def configure(axis, start, end, periodic=False):
    if axis not in {"Vertical", "Horizontal"} or not 0 <= start <= end <= 4096:
        raise ValueError("axis")
    portrait = axis == "Vertical"
    width = 450 + (0 if portrait else end - start)
    height = 380 + (end - start if portrait else 0)
    span = height if portrait else width

    def expected(x, y):
        n, other = (y, x) if portrait else (x, y)
        if n < 24:
            ident = 61440 + n
        elif n + 16 >= span:
            ident = 40960 + n + 16 - span
        elif periodic:
            ident = 240 + ((n - 24) % 8)
        else:
            ident = start + n - 24
        return bytes((((ident * 67) ^ (other * 113)) & 255, ident & 255, ident >> 8, 255))

    PNG.WIDTH, PNG.HEIGHT, PNG.STRIDE = width, height, width * 4
    PNG.IHDR = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    PNG.expected = expected


def verify(identity, kind, axis, start, end, flag=None):
    if not re.fullmatch(r"[a-f0-9]{32}", identity):
        raise ValueError("scope")
    if flag is not None and (flag != "--periodic" or kind != "scroll-copy" or (start, end) != ("240", "240")):
        raise ValueError("fixture")
    base = ROOT / "target/m3/profiles" / identity
    if kind in {"copied", "output", "scroll-copy", "capture-copy"}:
        path = base / f"{kind}.png"
    elif kind in {"exports", "exports 2"}:
        folder = base / kind
        if folder.resolve(strict=True) != folder:
            raise ValueError("exports")
        path, = list(folder.glob("Frame*.png"))
    else:
        raise ValueError("kind")
    if path.resolve(strict=True) != path or not path.is_file() or path.stat().st_size > 12_000_000:
        raise ValueError("file")
    configure(axis, int(start), int(end), flag == "--periodic")
    return dict(rgba=PNG.decode(path.read_bytes()), width=PNG.WIDTH, height=PNG.HEIGHT,
                pixels=PNG.WIDTH * PNG.HEIGHT, header=24, footer=16)


def test():
    result = {}
    for axis in ("Vertical", "Horizontal"):
        configure(axis, 178, 263)
        result[axis] = PNG.self_test()
        configure(axis, 240, 240)
        plain = PNG.self_test()
        configure(axis, 240, 240, True)
        if PNG.self_test() == plain:
            raise ValueError("periodic reference")
    return result


if __name__ == "__main__":
    try:
        print(json.dumps(test() if sys.argv[1:] == ["--check"] else verify(*sys.argv[1:])))
    except (ValueError, OSError, TypeError, zlib.error, struct.error):
        sys.exit("Controlled document mismatch")
