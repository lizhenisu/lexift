"""No external media, path arguments or production codec imports."""
import importlib.util
import hashlib
from itertools import groupby
import json
from pathlib import Path
import re
import struct
import sys
import zlib

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("preview_fixture", ROOT / "scripts/picture-ui/pixels.py")
FIXTURE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(FIXTURE)
PNG = FIXTURE.PNG

CASES = {
    "half": ("output.png", 200, 120),
    "unlocked": ("exports/引号 图.png", 200, 60),
    "changed": ("exports 2/新建.png", 400, 240),
    "plain": ("光.png", 400, 240),
    "switched": ("exports/样本 2.0.png", 400, 240),
    "history": ("history-copy.png", 400, 240),
    "history_original": ("output.png", 400, 240),
    "history_half": ("history-half.png", 200, 120),
    "rotated_inverse": ("palette.png", 240, 400),
    "hidden": ("hidden.png", 240, 400),
    "restored_hidden": ("restored-hidden.png", 240, 400),
    "removed": ("removed.png", 240, 400),
    "wrapped": ("预览长文件名" * 13 + ".png", 400, 240),
}


def inspect(case, profile=None):
    file, width, height = CASES[case]
    PNG.WIDTH, PNG.HEIGHT = width, height
    PNG.STRIDE = width * 4
    PNG.IHDR = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    if (width, height) == (240, 400):
        def rotated_inverse(x, y):
            r, g, b, a = FIXTURE.source(y, 239 - x)
            return bytes((255 - r, 255 - g, 255 - b, a)) if a else bytes(4)
        PNG.expected = rotated_inverse
    else:
        PNG.expected = lambda x, y: FIXTURE.source(x * 400 // width, y * 240 // height)
    reference = PNG.decode(FIXTURE.fixture())
    if profile is not None:
        if not re.fullmatch(r"p(en|zh)(96|120)-[a-f0-9]{32}", profile):
            raise ValueError("scope")
        path = ROOT / "target/m3/profiles" / profile / file
        if not path.is_file() or path.resolve(strict=True) != path or path.stat().st_size > 2_000_000:
            raise ValueError("type")
        if PNG.decode(path.read_bytes()) != reference:
            raise ValueError("rgba")
    return {"width": width, "height": height, "rgba": reference}


def references():
    # The oracle depends on the dimensions and transformation, never the
    # publication file name. Decode each distinct synthetic reference once.
    outputs = {}
    decoded = {}
    for key, (_, width, height) in CASES.items():
        size = width, height
        if size not in decoded:
            decoded[size] = inspect(key)
        outputs[key] = decoded[size]
    return outputs


def pixel_limit():
    """Compute the full uncompressed BGRA reference in constant row space."""
    width, height = 8000, 5000
    horizontal = FIXTURE.footprints((0, 20, 160, 200, 240, 280, 380, FIXTURE.W), width)
    vertical = FIXTURE.footprints((0, 40, 80, 160, FIXTURE.H), height)
    columns = [(xs, sum(1 for _ in group)) for xs, group in groupby(horizontal)]
    digest = hashlib.sha256()
    for ys, group in groupby(vertical):
        row = bytearray()
        for xs, count in columns:
            r, g, b, a = FIXTURE.area(xs, ys)
            row.extend(bytes((b, g, r, a)) * count)
        if len(row) != width * 4:
            raise ValueError("reference stride")
        for _ in group:
            digest.update(row)
    return dict(width=width, height=height, pixels=width * height, bgra=digest.hexdigest())


def capacity(profile=None):
    import tomllib
    if profile is None:
        record = tomllib.loads(sys.stdin.buffer.read(262144).decode("utf-8"))
    else:
        if not re.fullmatch(r"p(en|zh)(96|120)-[a-f0-9]{32}", profile):
            raise ValueError("scope")
        path = ROOT / "target/m3/profiles" / profile / "capture-parameters.toml"
        if not path.is_file() or path.resolve(strict=True) != path or path.stat().st_size > 262144:
            raise ValueError("type")
        with path.open("rb") as stream:
            record = tomllib.load(stream)
    entries = record["entries"]
    first = 1 if profile is None else 2
    if (record["last_id"] != first + 99 or record["version"] != 1 or
            [row["id"] for row in entries] != list(range(first, first + 100)) or
            len({row["title"].casefold() for row in entries}) != 100):
        raise ValueError("preset identity")
    for row in entries:
        index = 2 if row["id"] == 101 else row["id"]
        size = {2: [200, 120], 3: [10000, 5000]}.get(index, [index + 320, 240])
        if (row["description"] != "Generated sample" or row["parameters"] != {
                "size": size, "position": {"x": -40, "y": 8}, "fixed_size": index != 1,
                "fixed_position": True, "locked": True, "delay_ms": 10_000}):
            raise ValueError("preset payload")
    return {"count": len(entries), "last_id": record["last_id"]}


if __name__ == "__main__":
    try:
        if sys.argv[1:] == ["--check"]:
            print(json.dumps(references()))
        elif sys.argv[1:] == ["--pixel-limit"]:
            print(json.dumps(pixel_limit()))
        elif sys.argv[1:] == ["--check-seed"]:
            print(json.dumps(capacity()))
        elif len(sys.argv) == 3 and sys.argv[1] == "--capacity":
            print(json.dumps(capacity(sys.argv[2])))
        elif len(sys.argv) == 3:
            print(json.dumps(inspect(*sys.argv[1:])))
        else:
            sys.exit("Unknown fixture")
    except (OSError, ValueError, TypeError, KeyError, zlib.error, struct.error):
        sys.exit("Synthetic image mismatch")
