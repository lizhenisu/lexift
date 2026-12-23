"""Inspect bounded, content-free Rust allocation counts from heap-stats builds."""
import json
import re
import statistics
import hashlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def rows(path):
    with path.open(encoding="utf-8-sig") as file:
        for line in file:
            yield json.loads(line)


TOTALS = {
    "process_heap": ("allocated", "committed", "reserved"),
    "committed_regions": ("private", "mapped", "image"),
}


def trends(data):
    """Validate the series before comparing byte totals from distinct counters."""
    previous = None
    if len(data) < 3:
        raise ValueError("At least 50 retirements required")
    for row in data:
        closed = row["closed"]
        if type(closed) is not int or closed != (1 if previous is None else 25 if previous == 1 else previous+25):
            raise ValueError("Missing or repeated retirement sample")
        previous = closed
        counts = dict(row["sizes"])
        if len(row["sizes"]) != len(counts) or any(
            type(k) is not int or not 0 < k <= 4096 or type(n) is not int or n <= 0
            for k, n in counts.items()
        ):
            raise ValueError("Invalid Rust allocation buckets")
        if sum(k*n for k, n in counts.items()) + row["large_bytes"] != row["bytes"]:
            raise ValueError("Inconsistent Rust allocation totals")
        for key in TOTALS:
            values = row.get(key)
            if values is None:
                continue
            if (not isinstance(values, list) or len(values) != 3 or
                    any(type(v) is not int or not 0 <= v < 2**64 for v in values)):
                raise ValueError("Invalid native memory sample")
            if key == "process_heap" and not 0 < values[0] <= values[1]:
                raise ValueError("Invalid default heap allocation")
    result = {}
    for field, labels in TOTALS.items():
        values = [r.get(field) for r in data[1:]]
        missing = sum(v is None for v in values)
        section = {"missing": missing, "metrics": {}}
        result[field] = section
        if missing:
            continue
        # Compare the first and last non-overlapping windows in the second
        # half. A single endpoint can coincide with an allocator page release.
        late = values[len(values)//2:]
        width = min(4, len(late)//2)
        for i, label in enumerate(labels):
            def middle(block):
                return statistics.median(x[i] for x in block)
            section["metrics"][label] = {
                "bytes_delta": values[-1][i] - values[0][i],
                "late_window_samples": width,
                "late_median_delta": middle(late[-width:])-middle(late[:width]) if width else None,
            }
    return result


def check_end(samples, rounds, recoveries):
    # The long-lived process also owns its initial opening, recoveries and
    # final quit. The last two retirements may cross a sample boundary.
    closed = samples[-1]["closed"]
    if not (rounds // 25 * 25 <= closed <= rounds + recoveries + 2):
        raise ValueError("Allocation series is truncated or extends past shutdown")


def self_test():
    samples = [dict(closed=n, sizes=[[64, 2]], bytes=128, large_bytes=0,
                    process_heap=[n, n+1024, 2048], committed_regions=[n*4096, 0, 4096])
               for n in [1, *range(25, 1025, 25)]]
    delta = trends(samples)["committed_regions"]["metrics"]["private"]
    assert delta == {"bytes_delta": 975*4096, "late_window_samples": 4, "late_median_delta": 400*4096}
    for bad in (dict(closed=25), dict(sizes=[[64, 1], [64, 1]]), dict(bytes=1),
                dict(process_heap=[8, 4, 16]), dict(process_heap=[True, 2, 3]),
                dict(committed_regions=[-1, 1, 2]), dict(committed_regions=[1, 2])):
        try:
            trends([*samples[:-1], {**samples[-1], **bad}])
        except ValueError:
            continue
        raise AssertionError("bad sample accepted")
    check_end(samples, 1000, 0)
    for bad in (samples[:-1], samples[:-2]):
        try:
            check_end(bad, 1000, 0)
        except ValueError:
            continue
        raise AssertionError("missing final sample accepted")
    samples[-1]["process_heap"] = None
    assert trends(samples)["process_heap"] == {"missing": 1, "metrics": {}}
    print("Allocation series checks passed")


def report(run, verify=False):
    if not re.fullmatch(r"[0-9]{8}T[0-9]{6}\.[0-9]{7}Z", run):
        raise ValueError("Expected a UTC run ID")
    folder = ROOT / "target" / "resident" / run
    if folder.resolve() != folder or (folder / "failure.json").exists():
        raise ValueError("Incomplete or redirected session")
    meta = json.loads((folder / "session.json").read_text(encoding="utf-8-sig"))
    result = json.loads((folder / "report.json").read_text(encoding="utf-8-sig"))
    profiles = list(rows(folder / "profiles.jsonl"))
    rounds = meta["rounds"]
    if (meta["utc"] != run or type(rounds) is not int or not 100 <= rounds <= 5000 or
            result["reopen"]["rounds"] != rounds or result["reopen"]["focus_restored"] != rounds or
            len(profiles) != meta["launches"] or result["clean_exits"] != len(profiles) or
            not profiles or profiles[-1]["name"] != "perf"):
        raise ValueError("Incomplete retirement or profile evidence")
    host = folder / "lexift-next-native.exe"
    if host.resolve() != host or not 0 < host.stat().st_size < 128 * 1024 * 1024:
        raise ValueError("Expected original test executable")
    with host.open("rb") as file:
        if hashlib.file_digest(file, "sha256").hexdigest().upper() != meta["executable_sha256"]:
            raise ValueError("Mismatched executable")
    profile = profiles[-1]["id"]
    if not re.fullmatch(r"perf-[a-z0-9]{32}", profile):
        raise ValueError("Expected a test profile")
    evidence = ROOT / "target" / "m3" / "profiles" / profile / "allocations.jsonl"
    if evidence.resolve() != evidence or evidence.stat().st_size > 32 * 1024 * 1024:
        raise ValueError("Unexpected sample source")
    data = list(rows(evidence))
    totals = trends(data)
    check_end(data, rounds, meta["recoveries"])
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
        "native": totals,
        "bytes_per_close": (end["bytes"] - begin["bytes"]) / length,
        "large_bytes_delta": end["large_bytes"] - begin["large_bytes"],
        "samples": [{k: v for k, v in r.items() if k != "sizes"} for r in data],
        "changes": changed,
    }
    summary = folder / "allocations.json"
    if verify:
        if json.loads(summary.read_text(encoding="utf-8")) != output:
            raise ValueError("Stored report differs from original samples")
    else:
        with summary.open("x", encoding="utf-8") as stream:
            json.dump(output, stream, indent=2)
    print("Native changes in bytes", json.dumps(totals, separators=(",", ":")))
    print(run, length, f"{output['bytes_per_close']:.1f} live bytes added per retirement")
    print("Changes in allocations over 4096 bytes", output["large_bytes_delta"])
    for item in changed[:12]:
        print(item["size"], item["count_delta"], item["bytes_delta"], item["monotonic"])


if __name__ == "__main__":
    import argparse

    parser = argparse.ArgumentParser()
    parser.add_argument("--audit", action="store_true", help="verify without writing")
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("run", nargs="*")
    args = parser.parse_args()
    if not (args.run or args.self_test):
        parser.error("expected a run ID or --self-test")
    if args.self_test:
        self_test()
    for value in args.run:
        report(value, args.audit)
