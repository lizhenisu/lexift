"""Independent decoder for the controlled, noninterlaced 8-bit RGBA fixture."""
import hashlib
import json
import re
import struct
import sys
import zlib
from pathlib import Path

WIDTH, HEIGHT, BPP = 300, 180, 4
STRIDE = WIDTH * BPP
SIGNATURE = b"\x89PNG\r\n\x1a\n"
IHDR = struct.pack(">IIBBBBB", WIDTH, HEIGHT, 8, 6, 0, 0, 0)


def expected(x, y):
    if x < 8:
        return bytes((244, 97, 133, 128))
    if 110 <= x < 190 and 50 <= y < 130:
        return bytes((209, 145, 35, 0))
    if x < 150:
        return bytes((59, 107, 216, 255))
    return bytes((31, 166, 136, 255))


def predictor(method, left, above, corner):
    if method == 0:
        return 0
    if method == 1:
        return left
    if method == 2:
        return above
    if method == 3:
        return (left + above) // 2
    if method == 4:
        estimate = left + above - corner
        candidates = left, above, corner
        return min(candidates, key=lambda v: abs(estimate - v))
    raise ValueError("filter")


def decode(image):
    if image[:8] != SIGNATURE:
        raise ValueError("signature")
    offset, stream = 8, bytearray()
    while True:
        length, kind = struct.unpack(">I4s", image[offset:offset + 8])
        end = offset + 8 + length
        payload = image[offset + 8:end]
        if image[end:end + 4] != struct.pack(">I", zlib.crc32(kind + payload)):
            raise ValueError("crc")
        if offset == 8:
            if kind != b"IHDR" or payload != IHDR:
                raise ValueError("header")
        elif kind == b"IDAT":
            stream.extend(payload)
        elif kind == b"IEND" and not length and end + 4 == len(image):
            break
        elif kind[0] < 97:
            raise ValueError("chunk")
        offset = end + 4
    size = HEIGHT * (STRIDE + 1)
    reader = zlib.decompressobj()
    data = reader.decompress(stream, size + 1)
    if len(data) != size or not reader.eof or reader.unused_data:
        raise ValueError("stream")
    prior = bytearray(STRIDE)
    pixels = bytearray()
    for y in range(HEIGHT):
        start = y * (STRIDE + 1)
        row = bytearray(data[start + 1:start + 1 + STRIDE])
        for i, raw in enumerate(row):
            left = row[i - BPP] if i >= BPP else 0
            corner = prior[i - BPP] if i >= BPP else 0
            row[i] = (raw + predictor(data[start], left, prior[i], corner)) & 255
        if row != b"".join(expected(x, y) for x in range(WIDTH)):
            raise ValueError("rgba")
        pixels.extend(row)
        prior = row
    return hashlib.sha256(pixels).hexdigest()


def self_test():
    def chunk(kind, payload):
        return (struct.pack(">I", len(payload)) + kind + payload
                + struct.pack(">I", zlib.crc32(kind + payload)))

    def wrap(data):
        return (SIGNATURE + chunk(b"IHDR", IHDR) + chunk(b"IDAT", zlib.compress(data))
                + chunk(b"IEND", b""))

    source = bytearray()
    for y in range(HEIGHT):
        source.append(0)
        source.extend(b"".join(expected(x, y) for x in range(WIDTH)))
    digest = decode(wrap(source))
    source[60 * (STRIDE + 1) + 1 + 140 * BPP] = 0  # Invisible red channel.
    try:
        decode(wrap(source))
    except ValueError as failure:
        if failure.args == ("rgba",):
            return digest
    raise ValueError("negative control")


def verify(profile, name):
    if not re.fullmatch(r"exp(en|zh)(96|120)-[a-f0-9]{32}", profile):
        raise ValueError("profile")
    if name not in ("Lexift.png", "图片 示例.PNG", "未命名 图片.png"):
        raise ValueError("name")
    root = Path(__file__).resolve().parents[2]
    path = root / "target" / "m6" / "export" / profile / name
    if path.resolve(strict=True) != path or path.stat().st_size > 1024 * 1024:
        raise ValueError("scope")
    return decode(path.read_bytes())


if __name__ == "__main__":
    try:
        sha = self_test() if sys.argv[1:] == ["--check"] else verify(*sys.argv[1:])
    except Exception:
        sys.exit("controlled PNG verification failed")
    print(json.dumps(dict(width=WIDTH, height=HEIGHT, semi=1440, transparent=6400,
                          compared=WIDTH * HEIGHT, rgba_sha256=sha)))
