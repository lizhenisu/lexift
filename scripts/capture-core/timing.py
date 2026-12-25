"""Recompute CPU fixture distributions from ordered nanoseconds. No binary execution."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
from statistics import median
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT/"scripts/distribution"))
from source import regular, require

EXPORT = {"crop_1920x1080": (1, 40), "render_four_1920x1080": (1, 20), "render_320x180": (1, 40)}
TOOLS = ("polyline", "mosaic_append", "bounds_scan", "old_polyline", "old_mosaic_append")
DRAWING = {f"{tool}_{n}": (0, 240) for n in (1000, 20000, 100000) for tool in TOOLS}
CASE = "drawing::tests::long_drawing_preview_costs"
RECORD = re.compile(r"cpu_only=(\w+) warmups=(\d+) runs=(\d+) first_ns=(\d+) twice_median_ns=(\d+) "
                    r"p95_ns=(\d+) max_ns=(\d+) samples_ns=(\d+(?:,\d+)*)", re.ASCII)


def summarize(lines, inventory):
    rows = {}
    for line in lines:
        if "cpu_only=" not in line:
            continue
        line = line.removeprefix(f"test {CASE} ... ")
        match = RECORD.fullmatch(line)
        require(match and match[1] in inventory and match[1] not in rows, "identity")
        label = match[1]
        warmup, n, first, twice, p95, peak = map(int, match.groups()[1:7])
        values = list(map(int, match[8].split(",")))
        require((warmup, n) == inventory[label] and len(values) == n and
                max(values) <= 60*10**9, "sample count or range")
        # Integer nearest rank, with no floating point at multiples of 20.
        require((values[0], 2*median(values), sorted(values)[n-n//20-1], max(values))
                == (first, twice, p95, peak), "incorrect distribution")
        rows[label] = dict(warmups=warmup, n=n, first_us=first/1000, median_us=twice/2000,
                           p95_us=p95/1000, maximum_us=peak/1000, zero_samples=values.count(0))
    require(rows.keys() == inventory.keys(), "missing benchmark")
    return rows


def review(log, export):
    lines = log.decode("utf-8-sig").splitlines()
    require(not any("FAILED" in line or line.startswith("error") for line in lines), "failed command")
    if export:
        stamp = re.fullmatch("id=([a-f0-9]{32})", lines[0])
        require(stamp and lines[-1] == "Independent decode passed, id="+stamp[1], "decode receipt")
        decoded = [m[1] for s in lines if (m := re.fullmatch(
            r"PASS ([a-z]+\.(?:png|jpg)) [0-9]+x[0-9]+ partial=[0-9]+ SHA256=[0-9A-F]{64}", s))]
        require(decoded == ["plain.png", "occluded.png", "occluded.jpg", "decorated.png", "triangle.png",
                            "scroll.png", "composite.png"], "decode coverage")
    else:
        require(sum(s.startswith("test "+CASE+" ... ") for s in lines) == 1 and
                sum(s.startswith("test result:") for s in lines) == 1 and
                any(re.fullmatch(r"test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; "
                                 r"[0-9]+ filtered out; finished in [0-9.]+s", s) for s in lines),
                "expected one exact test")
    return dict(log_sha256=sha256(log).hexdigest(), metrics=summarize(lines, EXPORT if export else DRAWING))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("case", help="32-character export ID or drawing log stem under target/integration")
    parser.add_argument("--export", action="store_true")
    args = parser.parse_args()
    try:
        if args.export:
            require(re.fullmatch("[0-9a-f]{32}", args.case), "invalid identifier")
            path = ROOT/"target/m10"/f"decode-{args.case}.log"
        else:
            require(re.fullmatch("[a-z][a-z0-9-]{1,60}", args.case), "invalid log stem")
            path = ROOT/"target/integration"/(args.case+".log")
        require(0 < regular(path).stat().st_size <= 256*1024, "size")
        print(json.dumps(review(path.read_bytes(), args.export), allow_nan=False, separators=(",", ":")))
    except (OSError, ValueError, KeyError, IndexError):
        parser.exit(1, "Rejected CPU measurement\n")
