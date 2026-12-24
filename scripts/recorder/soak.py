"""Reconcile allocation totals and OS samples in a private, retired recorder."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import stat
from statistics import linear_regression, median

ROOT = Path(__file__).resolve().parents[2]
EVIDENCE = ROOT / "target/m14"
IDLE = [2, 15, 45, 75, 105, 135]
SHUTDOWN = [2, 15]
TAGS = ["baseline"] + ["cancel"] * 20 + ["seal"] * 500 + ["idle"] * len(IDLE) + ["shutdown"] * len(SHUTDOWN)
COUNTS = ("rust_bytes", "large_bytes", "large_count", "heap_used", "heap_commit",
          "heap_reserved", "region_private", "region_mapped", "region_image")
SYSTEM = ("private_bytes", "working_set_bytes", "handles", "threads", "windows", "visible", "gdi", "user")
GPU = ("gpu_instances", "gpu_committed_bytes", "gpu_shared_bytes", "gpu_dedicated_bytes")
KEYS = frozenset((*SYSTEM, *GPU, "round", "phase", "wall_ms", "cpu_ticks"))


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def bounded(path, limit):
    for folder in path.relative_to(ROOT).parents:
        info = (ROOT / folder).lstat()
        require(stat.S_ISDIR(info.st_mode) and
                not getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT, "folder")
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and
            not getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT and
            0 < info.st_size <= limit, "file")
    with path.open("rb") as stream:
        data = stream.read(limit + 1)
    require(len(data) == info.st_size, "file changed")
    return data


def unique(parts):
    require(len(dict(parts)) == len(parts), "duplicate field")
    return dict(parts)


def counter(value):
    return type(value) is int and 0 <= value < 2**63


def native_row(line, index):
    fields = line.split(" ")
    require(len(fields) == len(COUNTS) + 3 and fields[:2] == ["soak-bytes", str(index)], "count identity")
    require(all(re.fullmatch("-1|0|[1-9][0-9]{0,18}", v) for v in fields[2:]), "counters")
    age, *values = map(int, fields[2:])
    require(counter(age) and all(v == -1 or counter(v) for v in values), "counter range")
    rust, large, objects = values[:3]
    require(rust > 0 and 0 <= large <= rust and objects >= 0 and large >= 4097 * objects and
            (large == 0) == (objects == 0), "allocation totals")
    for start in (3, 6):
        triple = values[start:start+3]
        if triple == [-1] * 3:
            values[start:start+3] = [None] * 3
        elif start == 3:
            require(0 < triple[0] <= triple[1] <= triple[2], "heap totals")
        else:
            require(triple[0] > 0 and triple[1] >= 0 and triple[2] > 0, "region totals")
    return {"elapsed_ms": age, **dict(zip(COUNTS, values, strict=True))}


def read_samples(lines, samples):
    require(len(lines) == 2 * len(TAGS) + 2 and lines[0] == "mode Soak" and
            lines[-1] == "passed release" and len(samples) == len(TAGS), "complete run")
    points = []
    for index, (tag, item) in enumerate(zip(TAGS, samples, strict=True)):
        require(lines[2 * index + 2] == f"retired {index} {tag}", "checkpoint")
        info = native_row(lines[2 * index + 1], index)
        require(type(item) is dict and item.keys() == KEYS and counter(item["round"]) and
                item["round"] == index and item["phase"] == tag, "OS identity")
        require(all(counter(item[k]) for k in (*SYSTEM, "wall_ms", "cpu_ticks")) and
                item["visible"] == 0 and min(item[k] for k in SYSTEM[:4]) > 0, "OS counters")
        require(all(item[k] is None or counter(item[k]) for k in GPU), "GPU counters")
        if points:
            previous = points[-1]
            require(item["wall_ms"] > previous["wall_ms"] and item["cpu_ticks"] >= previous["cpu_ticks"],
                    "monotonic OS observations")
            if tag in ("cancel", "seal"):
                require(info["elapsed_ms"] > previous["elapsed_ms"], "retirement clock")
        points.append({**item, **info})
    for start, checkpoints in ((521, IDLE), (521 + len(IDLE), SHUTDOWN)):
        for offset, seconds in enumerate(checkpoints):
            point = points[start + offset]
            actual = point["wall_ms"] - points[start - 1]["wall_ms"]
            age = point["elapsed_ms"]
            require(seconds * 1000 - 5 <= age <= seconds * 1000 + 3000 and
                    age - 300 <= actual <= age + 3000, "quiet interval")
    return points


def summarize(points):
    sealed = points[21:521]
    tail = points[521:]
    results = {}
    for key in (*COUNTS, *SYSTEM, *GPU):
        values = [p[key] for p in sealed]
        stats = dict(observed=sum(v is not None for v in values),
                     baseline=points[0][key], quiet=[p[key] for p in tail])
        if None not in values:
            stats.update(peak=max(values), batches=[median(values[i:i+100]) for i in range(0, 500, 100)],
                         late_slope_per_cycle=linear_regression(range(250), values[-250:]).slope)
        results[key] = stats
    before, after = tail[len(IDLE)-2:len(IDLE)]
    cpu_pct = (after["cpu_ticks"]-before["cpu_ticks"]) / (100 * (after["wall_ms"]-before["wall_ms"]))
    return dict(samples=len(points), cancellations=20, finalized=len(sealed), idle_s=IDLE,
                after_shutdown_s=SHUTDOWN, last_idle_cpu_pct=cpu_pct, metrics=results,
                review_required=True)


def compare_report(recorded, recomputed):
    # Python considers True equal to 1. Keep numeric and logical types distinct.
    def canonical(report):
        return json.dumps(report, sort_keys=True, allow_nan=False, separators=(",", ":"))
    require(canonical(recorded) == canonical(recomputed), "changed report")


def extract_optimization(lines, requested):
    if not requested:
        require(lines and lines[0] == "mode Soak", "ordinary probe")
        return lines, None
    slot = 1 + 2 * (521 + IDLE.index(75))
    require(len(lines) == 2 * len(TAGS) + 3 and lines[0] == "mode SoakTrim" and
            lines[slot - 1] == "retired 523 idle", "optimization position")
    match = re.fullmatch(r"soak-optimize ([1-9][0-9]{4}) (0|[1-9][0-9]{0,6})", lines[slot])
    require(match, "expected one optimization")
    elapsed, cost = map(int, match.groups())
    require(64995 <= elapsed <= 68000 and cost <= 3000000, "optimization time")
    return ["mode Soak", *lines[1:slot], *lines[slot+1:]], dict(at_ms=elapsed, duration_us=cost)


def review(stamp, expected, audit=False, optimized=False):
    require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp) and re.fullmatch("[A-F0-9]{64}", expected), "input")
    base = EVIDENCE / stamp
    probe = EVIDENCE / "bin" / ("probe-" + expected[:12] + ".exe")
    require(sha256(bounded(probe, 16 << 20)).hexdigest().upper() == expected and
            bounded(base / "probe.sha256", 64) == expected.encode(), "probe")
    card = sha256(bounded(Path(__file__).with_name("Surface.cs"), 256 << 10)).hexdigest().upper()
    require(bounded(base / "source.sha256", 64) == card.encode(), "source")
    for path in (base / "clips", base / "clips/scratch"):
        info = path.lstat()
        require(stat.S_ISDIR(info.st_mode) and
                not getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT, "scratch")
    require(list((base / "clips").iterdir()) == [base / "clips/scratch"] and
            not any((base / "clips/scratch").iterdir()), "leftover media")
    raw = bounded(base / "native.log", 512 << 10)
    os_data = bounded(base / "lifetime.jsonl", 1 << 20)
    decoded = [json.loads(x, object_pairs_hook=unique) for x in os_data.splitlines()]
    lines, operation = extract_optimization(raw.decode("ascii").splitlines(), optimized)
    result = summarize(read_samples(lines, decoded))
    if operation is not None:
        result["optimized"] = operation
    result.update(stamp=stamp, probe=expected, source=card, native_sha256=sha256(raw).hexdigest(),
                  os_sha256=sha256(os_data).hexdigest())
    output = base / "soak-review.json"
    if audit:
        compare_report(json.loads(bounded(output, 1 << 20), object_pairs_hook=unique), result)
    else:
        with output.open("x", encoding="utf-8") as stream:
            json.dump(result, stream, indent=2, allow_nan=False)
    print(stamp, "observed", result["samples"], "review memory trends separately")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stamp")
    parser.add_argument("--sha256", required=True)
    parser.add_argument("--audit", action="store_true", help="recompute an existing report without writing")
    parser.add_argument("--optimized", action="store_true", help="require the isolated default heap experiment")
    options = parser.parse_args()
    try:
        review(options.stamp, options.sha256, options.audit, options.optimized)
    except (ValueError, OSError, TypeError, KeyError, IndexError, RecursionError, OverflowError):
        parser.exit(1, "Unverified recorder memory series\n")
