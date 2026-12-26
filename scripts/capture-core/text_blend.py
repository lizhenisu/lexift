"""Review the two specific text fill implementations, preserving the strict per-build proof."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
from statistics import median
import struct
import subprocess
import sys
import zlib

sys.path.insert(0, str(Path(__file__).resolve().parent))
import lettering as proof
from timing import RECORD, require


def changes(before, after):
    require(len(before) == len(after) == proof.W*proof.H*4, "extent")
    require(before[3::4] == after[3::4] == b"\xff"*(proof.W*proof.H), "opacity")
    count = 0
    for pos in range(0, len(before), 4):
        old, new = before[pos:pos+3], after[pos:pos+3]
        if old == new:
            continue
        require(all(abs(a-b) <= 1 for a, b in zip(old, new, strict=True)), "channel shift")
        count += 1
    require(0 < count < proof.W*proof.H//100, "unexpected coverage")
    return count


def pixels(row, name):
    folder = proof.ROOT / "target/m10" / ("text-"+row["id"])
    data = proof.load(folder / (name+".rgba"), proof.W*proof.H*4)
    require(sha256(data).hexdigest() == row["images"][name], "changed image")
    return data


def timing(rows):
    samples = []
    for row in rows:
        path = proof.ROOT / "target/m10" / ("text-"+row["id"]+".log")
        raw = proof.load(path, 65536)
        require(sha256(raw).hexdigest() == row["log"], "changed timings")
        # inspect() already recomputed the warm-up, count and distribution for every row.
        entries = [RECORD.fullmatch(line) for line in raw.decode("utf-8-sig").splitlines()]
        record, = [v for v in entries if v and v[1] == "raster"]
        samples.extend(map(int, record[8].split(",")))
    n = len(samples)
    require(n == len(rows)*20, "raster count")
    return dict(n=n, median_us=median(samples)/1000, p95_us=sorted(samples)[n-n//20-1]/1000,
                maximum_us=max(samples)/1000)


def groups(rows):
    pattern = {4: "abba", 8: "abbabaab", 12: "abbaabbabaab"}.get(len(rows))
    require(pattern and len({r["id"] for r in rows}) == len(rows), "trial count")
    a, b = rows[0]["binary"], rows[1]["binary"]
    require(a != b and all(r["binary"] == (a if side == "a" else b)
                           for side, r in zip(pattern, rows, strict=True)), "trial order")
    require(len({r["geometry"] for r in rows}) == 1, "text geometry changed")
    return tuple(proof.compare([r for r in rows if r["binary"] == key]) for key in (a, b))


def review(trials):
    require(len(trials) in (4, 8, 12), "trial count")
    rows = [proof.inspect(tag, binary) for tag, binary in trials]
    old, new = groups(rows)
    delta = {key: changes(pixels(old[0], key), pixels(new[0], key)) for key in old[0]["images"]}
    return dict(trials=rows, changed=delta, before=timing(old), after=timing(new))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--trial", nargs=2, action="append", required=True, metavar=("ID", "SHA256"))
    args = parser.parse_args()
    try:
        print(json.dumps(review(args.trial), allow_nan=False, separators=(",", ":")))
    except (OSError, ValueError, TypeError, KeyError, OverflowError, struct.error, zlib.error,
            subprocess.SubprocessError, IndexError):
        parser.exit(1, "Rejected text blend evidence\n")
