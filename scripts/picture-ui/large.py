"""Bounded, compressible large-image fixtures. Four unmistakable opaque blocks."""
from pathlib import Path
import hashlib
import json
import re
import struct
import sys
import zlib


SIZES = ((1000, 1000), (3000, 1600), (4000, 2000), (5000, 4000), (8000, 5000), (600, 16000), (600, 32768))
COLORS = [bytes.fromhex(v) for v in ("3b6bd8ff", "1fa688ff", "f4b245ff", "d64967ff")]


def chunk(key, payload):
    return struct.pack(">I", len(payload)) + key + payload + struct.pack(">I", zlib.crc32(key + payload))


def generate(width, height):
    if (width, height) not in SIZES:
        raise ValueError("size")
    result = bytearray(b"\x89PNG\r\n\x1a\n")
    result.extend(chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)))
    compressed = zlib.compressobj(level=1)
    digest = hashlib.sha256()
    for half in (0, 2):
        pixels = COLORS[half] * (width // 2) + COLORS[half + 1] * (width // 2)
        line = b"\0" + pixels
        for _ in range(height // 2):
            digest.update(pixels)
            block = compressed.compress(line)
            if block:
                result.extend(chunk(b"IDAT", block))
    result.extend(chunk(b"IDAT", compressed.flush()))
    result.extend(chunk(b"IEND", b""))
    return bytes(result), digest.hexdigest()


def half_reference(width, height):
    if (width, height) not in SIZES or width % 4 or height % 4:
        raise ValueError("unaligned source")
    # Every 2x2 reduction block stays entirely in one solid quadrant.
    digest = hashlib.sha256()
    for at in (0, 2):
        line = COLORS[at] * (width // 4) + COLORS[at + 1] * (width // 4)
        for _ in range(height // 4):
            digest.update(line)
    return digest.hexdigest()


def run(identity, width, height):
    if not re.fullmatch("p(en|zh)(96|120)-[0-9a-f]{32}", identity):
        raise ValueError("identity")
    folder = Path(__file__).resolve().parents[2] / "target/m3/profiles" / identity
    if folder.resolve(strict=True) != folder or not folder.is_dir():
        raise ValueError("folder")
    data, expected = generate(int(width), int(height))
    with (folder / "fixture.png").open("xb") as stream:
        stream.write(data)
    return dict(bytes=len(data), rgba=expected, sha=hashlib.sha256(data).hexdigest())


if __name__ == "__main__":
    try:
        if sys.argv[1:] == ["--check"]:
            seed, digest = generate(1000, 1000)
            if half_reference(1000, 1000) != "48be0c019fa88c9a4430e5c85a36e1bce3c80a895a12462cc4b92a9a38ba571c":
                raise ValueError("unexpected half image")
            print(json.dumps(dict(rgba=digest, bytes=len(seed))))
        elif sys.argv[1:2] == ["--half-hash"]:
            _, _, width, height = sys.argv
            print(half_reference(int(width), int(height)))
        else:
            print(json.dumps(run(*sys.argv[1:])))
    except (OSError, TypeError, ValueError, AssertionError):
        sys.exit("Controlled image generation failed")
