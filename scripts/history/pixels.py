"""Independent zlib decoder using the repository's PNG filter/CRC implementation."""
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
PNG.WIDTH, PNG.HEIGHT = 480, 286
PNG.STRIDE = 4 * PNG.WIDTH
PNG.IHDR = struct.pack(">IIBBBBB", PNG.WIDTH, PNG.HEIGHT, 8, 6, 0, 0, 0)


def expected(x, y):
    if x < 8:
        return bytes((244, 97, 133, 128))
    if (x - 240)**2 + (y - 143)**2 < 28**2:
        return bytes((88, 180, 214, 0))
    if (x // 24 + y // 24) % 2 == 0:
        return bytes((101, 69, 187, 255))
    return bytes((225, 213, 255, 255))


PNG.expected = expected


def check():
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

    def encode(raw):
        return (PNG.SIGNATURE + chunk(b"IHDR", PNG.IHDR)
                + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))

    source = bytearray()
    for y in range(PNG.HEIGHT):
        source.append(0)
        source.extend(b"".join(expected(x, y) for x in range(PNG.WIDTH)))
    digest = PNG.decode(encode(source))
    source[143 * (PNG.STRIDE + 1) + 1 + 4 * 240] ^= 1
    try:
        PNG.decode(encode(source))
    except ValueError as problem:
        if problem.args == ("rgba",):
            return digest
    raise ValueError("invisible channel was not compared")


def inspect(profile, name):
    if not re.fullmatch(r"h(en|zh)(96|120)-[a-f0-9]{32}", profile):
        raise ValueError("invalid fixture")
    if name == "copy":
        path = ROOT / "target/m3/profiles" / profile / "history-copy.png"
    elif name == "save":
        path = ROOT / "target/m3/profiles" / profile / "output.png"
    else:
        raise ValueError("invalid destination")
    if path.resolve(strict=True) != path or path.stat().st_size > 1024 * 1024:
        raise ValueError("out of scope")
    return PNG.decode(path.read_bytes())


try:
    digest = check() if sys.argv[1:] == ["--check"] else inspect(*sys.argv[1:])
except Exception:
    sys.exit("isolated PNG verification failed")
print(json.dumps(dict(width=480, height=286, rgba_sha256=digest, pixels=480*286)))
