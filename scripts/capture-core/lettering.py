"""Recheck synthetic text layout receipts without launching either renderer."""
import argparse
from hashlib import sha256
import json
import math
from pathlib import Path
import re
import struct
import subprocess
import sys
import zlib

sys.path.insert(0, str(Path(__file__).resolve().parent))
from timing import ROOT, regular, require, summarize
sys.path.insert(0, str(ROOT / "scripts/screenshot"))
from pair_image import inflate
from verify_ink import decode

INVENTORY = dict(number=(1, 100), mixed=(1, 40), fallback=(1, 40),
                 multiline=(1, 20), selection=(1, 20), raster=(1, 20))
CASES = [(dpi, case) for dpi in (96, 120) for case in range(6)]
TEXT = "Align AVgj 形与影\n一行文字 · 06:28\n  字距 Δ 2026!"
OFFSETS = {len(TEXT[:i].encode()) for i in range(len(TEXT)+1)}
VEC = r"(\[[0-9]+(?:, [0-9]+)*\])"
ROW = re.compile(r"([0-9]+) ([0-9]+) " + " ".join([VEC]*3), re.ASCII)
W, H = 640, 360


def load(path, limit):
    size = regular(path).stat().st_size
    require(0 < size <= limit, "unexpected size")
    with path.open("rb") as stream:
        data = stream.read(size+1)
    require(len(data) == size, "changed input")
    return data


def box(words):
    require(len(words) == 4 and all(v <= 0xffffffff for v in words), "bit pattern")
    x, y, r, b = struct.unpack("<ffff", struct.pack("<IIII", *words))
    require(all(math.isfinite(n) for n in (x, y, r, b)) and x < r and y < b, "empty geometry")
    return x, y, r, b


def geometry(text):
    for line, pair in zip(text.splitlines(), CASES, strict=True):
        row = ROW.fullmatch(line)
        require(row and tuple(map(int, row.group(1, 2))) == pair, "unexpected specimen")
        outer, ink, caret = map(json.loads, row.group(3, 4, 5))
        require(box(outer)[:2] == (-571.5, 20.25), "origin")
        box(ink)
        require(len(caret) == 30 and set(caret) <= OFFSETS and len(set(caret)) > 4,
                "incorrect UTF-8 offsets")


def pixels(png, raw, variant):
    inflate(png, W, H)
    require(decode(png, W, H) == raw, "independent decode")
    require(raw[3::4] == b"\xff" * (W * H), "opacity")
    require(raw.count(bytes((49, 37, 105, 255))) > 200, "missing text fill")
    outline = raw.count(bytes((150, 192, 234, 255)))
    require(outline > 300 if variant in (2, 3, 4) else outline == 0, "missing or unexpected outline")
    return sha256(raw).hexdigest()


def inspect(tag, binary):
    require(re.fullmatch("[0-9a-f]{32}", tag) and re.fullmatch("[A-F0-9]{64}", binary), "identity")
    parent = ROOT / "target/m10"
    folder = regular(parent / ("text-"+tag), folder=True)
    log = load(parent / ("text-"+tag+".log"), 65536)
    lines = log.decode("utf-8-sig").splitlines()
    require(len(lines) == 9 and lines[0] == "id="+tag and lines[1] == "sha256="+binary
            and lines[-1] == "text_layout=passed dpi=96,120 variants=6", "incomplete fixture")
    timings = summarize(lines[2:-1], INVENTORY)
    body = load(folder/"layout.txt", 32768)
    geometry(body.decode("ascii"))
    values = {}
    for dpi, variant in CASES:
        stem = f"{dpi}-{variant}"
        png = load(folder / (stem+".png"), W*H*5)
        raw = load(folder / (stem+".rgba"), W*H*4)
        values[stem] = pixels(png, raw, variant)
    require(len(set(values.values())) == len(CASES), "duplicate specimens")
    return dict(id=tag, binary=binary, log=sha256(log).hexdigest(), timings=timings,
                geometry=sha256(body).hexdigest(), images=values)


def compare(rows):
    require(1 <= len(rows) <= 16 and len({row["id"] for row in rows}) == len(rows),
            "duplicate or missing trial")
    first = rows[0]
    require(all(row["geometry"] == first["geometry"] and row["images"] == first["images"]
                for row in rows), "layout or ink changed")
    return rows


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--trial", nargs=2, action="append", required=True, metavar=("ID", "SHA256"))
    opt = parser.parse_args()
    try:
        require(1 <= len(opt.trial) <= 16, "trial count")
        report = compare([inspect(tag, binary) for tag, binary in opt.trial])
        print(json.dumps(report, allow_nan=False, separators=(",", ":")))
    except (OSError, ValueError, TypeError, OverflowError, KeyError, struct.error, zlib.error,
            subprocess.SubprocessError, IndexError):
        parser.exit(1, "Rejected text layout evidence\n")
