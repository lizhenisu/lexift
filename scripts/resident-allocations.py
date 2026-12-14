"""Inspect bounded, content-free Rust allocation counts from heap-stats builds."""
import json
import re
import statistics
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def rows(path):
    with path.open(encoding="utf-8-sig") as file:
        for line in file:
            yield json.loads(line)


def report(run):
    if not re.fullmatch(r"[0-9]{8}T[0-9]{6}\.[0-9]{7}Z", run):
        raise ValueError("Expected a UTC run ID")
    folder = ROOT / "target" / "resident" / run
    profile = list(rows(folder / "profiles.jsonl"))[-1]["id"]
    if not re.fullmatch(r"perf-[a-z0-9]{32}", profile):
        raise ValueError("Expected a test profile")
    data = list(rows(ROOT / "target" / "m3" / "profiles" / profile / "allocations.jsonl"))
    if len(data) < 3:
        raise ValueError("At least 50 retirements required")
    # Skip the first sample to reduce the effect of initial lazy allocations.
    begin, end = data[1], data[-1]
    length = end["closed"] - begin["closed"]
    first = dict(begin["sizes"])
    last = dict(end["sizes"])
    changed = []
    for size in sorted(first.keys() | last.keys()):
        counts = [dict(r["sizes"]).get(size, 0) for r in data[1:]]
        delta = counts[-1] - counts[0]
        if delta:
            changed.append({
                "size": size,
                "count_delta": delta,
                "bytes_delta": size * delta,
                "median_delta_per_25": statistics.median(b-a for a, b in zip(counts, counts[1:])),
                "monotonic": all(b >= a for a, b in zip(counts, counts[1:])),
            })
    changed.sort(key=lambda item: abs(item["bytes_delta"]), reverse=True)
    output = {
        "source": "Rust System allocator, diagnostic build",
        "retirements": length,
        "bytes_per_close": (end["bytes"] - begin["bytes"]) / length,
        "large_bytes_delta": end["large_bytes"] - begin["large_bytes"],
        "samples": [{k: v for k, v in r.items() if k != "sizes"} for r in data],
        "changes": changed,
    }
    (folder / "allocations.json").write_text(json.dumps(output, indent=2), encoding="utf-8")
    print(run, length, f"{output['bytes_per_close']:.1f} live bytes added per retirement")
    print("Changes in allocations over 4096 bytes", output["large_bytes_delta"])
    for item in changed[:12]:
        print(item["size"], item["count_delta"], item["bytes_delta"], item["monotonic"])


if __name__ == "__main__":
    if len(sys.argv) < 2:
        raise SystemExit("Usage: python -I -B scripts/resident-allocations.py <run>...")
    for value in sys.argv[1:]:
        report(value)
