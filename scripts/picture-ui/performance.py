"""Verify a bounded, controlled image timing run and summarize its observations.

The launch-to-controls, desktop readback, GPUI next-frame notification and
injected cancellation are different clocks. Keep them separate in the output.
"""
from functools import lru_cache
import hashlib
import json
from math import ceil, isfinite
from pathlib import Path
import re
from statistics import median
import sys


ROOT = Path(__file__).resolve().parents[2] / "target/m12/ui"
SIZES = {(1000, 1000), (4000, 2000), (5000, 4000),
         (8000, 5000), (600, 16000), (600, 32768)}
PHASES = ("queued", "compute", "computed", "install", "render", "next_frame")
DURATIONS = ("queue_us", "calculate_us", "install_us", "draw_us", "next_frame_us")


def require(condition):
    if not condition:
        raise ValueError("invalid measurement")


def number(value):
    require(type(value) in (float, int) and isfinite(value) and value >= 0)
    return value


def read(folder, name, count):
    path = folder / name
    require(path.resolve(strict=True) == path and path.is_file())
    limit = min(8 * 1024 * 1024, 4096 * count)
    with path.open("rb") as stream:
        raw = stream.read(limit + 1)
    require(0 < len(raw) <= limit)
    rows = raw.decode("utf-8-sig").splitlines()
    require(len(rows) <= count)
    parsed = [json.loads(line) for line in rows]
    require(all(isinstance(row, dict) for row in parsed))
    return parsed


def single(rows, field):
    item, = (row for row in rows if field in row)
    return item


def quantiles(milliseconds):
    data = sorted(number(value) for value in milliseconds)
    if not data:
        return None
    return {"n": len(data), "median_ms": median(data),
            "p95_ms": data[ceil(.95 * len(data)) - 1]}


def aggregate(samples, field):
    return quantiles(number(sample[field]) / 1000 for sample in samples if field in sample)


def verify_timing(sample):
    measured = sample["times_us"]
    require(measured["operation"] == sample["operation"])
    require(number(measured["queued"]) == measured[sample["operation"]])
    for a, b, delta in zip(PHASES, PHASES[1:], DURATIONS):
        require((b in measured) == (delta in sample))
        if b in measured:
            require(number(sample[delta]) == number(measured[b]) - number(measured[a]))
    require(("next_frame" in measured) == ("through_gpui_us" in sample))
    if "next_frame" in measured:
        require(number(sample["through_gpui_us"]) == measured["next_frame"] - measured["queued"])
    require("failed" not in measured)
    require("cancelled" not in measured or "install" not in measured)
    require("superseded" not in measured or "compute" not in measured)
    if "delay" in measured:
        require(measured["compute"] <= measured["delay"] <= measured["cancel"])
        require(number(sample["cancel_us"]) == measured["cancelled"] - measured["cancel"])


def rendering(rows):
    require(1 <= len(rows) <= 512)
    epochs = [row["epoch"] for row in rows]
    require(all(type(x) is int and x > 0 for x in epochs) and sorted(set(epochs)) == epochs)
    require({row["operation"] for row in rows} <= {"scene", "viewport", "drawing", "change"})
    for sample in rows:
        verify_timing(sample)
    result = {}
    for kind in sorted({r["operation"] for r in rows}):
        group = [r for r in rows if r["operation"] == kind]
        latency = (*DURATIONS, "through_gpui_us")
        result[kind] = {
            "requests": len(group),
            "superseded": sum("superseded" in r["times_us"] for r in group),
            "cancelled": sum("cancelled" in r["times_us"] for r in group),
            "measures": {name[:-3]: aggregate(group, name) for name in latency},
        }
    return result


@lru_cache(maxsize=6)
def reference(width, height):
    """Hash the expected decoded straight RGBA, at most one row at a time."""
    require((width, height) in SIZES)
    digest = hashlib.sha256()
    for a, b in (("3B6BD8FF", "1FA688FF"), ("F4B245FF", "D64967FF")):
        line = (bytes.fromhex(a) * (width // 2) + bytes.fromhex(b) * (width // 2))
        for _ in range(height // 2):
            digest.update(line)
    return digest.hexdigest().upper()


def validate_fit(row, dpi, width, height):
    scale = min(1, (row["canvas_width"] - dpi / 2) / width,
                (row["canvas_height"] - dpi / 2) / height)
    require(abs(row["expected_scale"] - scale) < 1e-8)
    require(abs(row["shown_percent"] / 100 - scale) <= .005 + 2 / max(width, height))
    lower = max(1, width * scale / 2 - 3) * max(1, height * scale / 2 - 3)
    upper = (width * scale / 2 + 3) * (height * scale / 2 + 3)
    for key in ("covered", "quadrants"):
        require(len(row[key]) == 4 and all(lower <= x <= upper for x in row[key]))


def summarize_view(checks, samples, memory, dpi, width, height):
    start = single(checks, "opened_ms")
    require([start["width"], start["height"]] == [width, height])
    press = single(checks, "zoom_inputs")
    require(press["zoom_inputs"] == 24)
    fitted, restored = [row for row in checks if "covered" in row]
    for row in fitted, restored:
        validate_fit(row, dpi, width, height)
    require(fitted["shown_percent"] == restored["shown_percent"])
    opened = single(checks, "first_read")
    require(opened["settled_read"] == fitted["covered"] and 2 <= opened["samples"] <= 6)
    require(len(opened["first_read"]) == 4 and min(opened["first_read"]) >= 240)
    saved = single(checks, "full_rgba")
    require(saved["sampled"] == 16 and saved["full_rgba"].upper() == reference(width, height))
    require(saved["decoder"] == ("WIC" if height == 32768 else "GDI+"))
    if width * height > 8388608 or max(width, height) > 8192:
        require(any(r["operation"] == "viewport" and "next_frame_us" in r for r in samples))
    phases = {"open", "published", "closed"}
    half = half_readback = None
    edits = [row for row in samples if row["operation"] == "change"]
    edit_times = {}
    if width == 8000:
        blocked = single(checks, "rejected_by_budget")
        require(blocked["rejected_by_budget"] and blocked["original_preserved"] and not edits)
    else:
        resized = single(checks, "acknowledged_ms")
        require([resized["width"], resized["height"]] == [width // 2, height // 2])
        half = number(resized["acknowledged_ms"])
        half_readback = number(resized["through_readback_ms"])
        require(half <= half_readback and len(edits) == 2)
        # The controlled sequence applies one resize, followed by Ctrl+Z.
        # Keep these as two measurements, never a blended edit latency.
        for name, row in zip(("half", "undo"), edits):
            require("install_us" in row)
            edit_times[name] = {key[:-3]: row[key] / 1000
                                for key in (*DURATIONS, "through_gpui_us") if key in row}
        phases.add("half")
    require({m["point"] for m in memory} == phases and len(memory) == len(phases))
    resources = []
    for record in memory:
        # Missing GPU counters are explicitly unknown, never converted to zero.
        metrics = {k: number(record[k]) for k in ("handles", "threads", "gdi", "user",
                                                "private", "working", "peak")}
        for key in ("dedicated", "shared"):
            metrics[key] = number(record[key]) if key in record else None
        resources.append(dict(point=record["point"], **metrics))
    return dict(fit_percent=fitted["shown_percent"], opened_ms=number(start["opened_ms"]),
                settled_readback_ms=number(opened["settled_ms"]),
                first_wheel_uia_ms=number(press["first_wheel_uia_ms"]),
                reset_uia_ms=number(press["reset_uia_ms"]),
                reset_readback_ms=number(press["reset_readback_ms"]),
                publish_ms=number(saved["published_ms"]), verified_pixels=width * height,
                half_ms=half, half_readback_ms=half_readback, edits_ms=edit_times,
                rejected_by_budget=half is None, resources=resources)


def summarize_case(tag, name, checks, timings, memory):
    fields = re.fullmatch(r"(en|zh)-(96|120)-(\d+)x(\d+)", tag)
    require(fields)
    locale, dpi, w, h = fields.groups()
    width, height = int(w), int(h)
    require((width, height) in SIZES)
    group = [r for r in checks if r["test"].startswith(tag + "/")]
    jobs = [r for r in timings if r["test"].startswith(tag + "/")]
    resources = [r for r in memory if r["test"].startswith(tag + "/")]
    require(single(group, "closed")["closed"] is True)
    final = single(group, "retired_us")
    require(final["bounded"] and final["requests"] == len(jobs))
    require(final["painted"] == sum("next_frame_us" in t for t in jobs) > 0)
    result = dict(locale=locale, dpi=int(dpi), size=[width, height], timing=rendering(jobs),
                  release_ms=number(final["retired_us"]) / 1000)
    if name == "renderCancel":
        require(final["cancelled"])
        injected = single(group, "injected_delay")
        delayed, = (j for j in jobs if "delay" in j["times_us"])
        require(delayed["operation"] == "change" and "install" not in delayed["times_us"])
        result.update(cancel_ms=number(delayed["cancel_us"]) / 1000,
                      hidden_ms=number(injected["hidden_ms"]),
                      destroyed_ms=number(injected["destroyed_ms"]))
        require(result["hidden_ms"] <= result["destroyed_ms"])
    else:
        require(not any("delay" in j["times_us"] for j in jobs))
        result.update(summarize_view(group, jobs, resources, int(dpi), width, height))
    return result


def summarize(stamp, expected):
    require(re.fullmatch(r"[0-9]{8}T[0-9]{6}\.[0-9]{7}Z", stamp))
    folder = ROOT / stamp
    require(folder.resolve(strict=True) == folder and folder.is_dir())
    session, = read(folder, "session.json", 1)
    status, = read(folder, "result.json", 1)
    require(session["release_sha256"].upper() == expected)
    require(session["synthetic"] is True and session["clipboard"] is False)
    require(status["status"] == "passed" and status["clipboard"] is False)
    case, = session["cases"]
    require(case in {"large", "renderCancel"})
    records = read(folder, "checks.jsonl", 1024)
    timings = read(folder, "timings.jsonl", 12288)
    resources = [] if case == "renderCancel" else read(folder, "resources.jsonl", 128)
    tags = list(dict.fromkeys(row["test"].split("/")[0] for row in timings))
    require(status["profiles"] == len(tags) and 1 <= len(tags) <= 24)
    return dict(utc=stamp, scenario=case,
                results=[summarize_case(t, case, records, timings, resources) for t in tags])


def grouped(runs):
    """Pool actual per-launch samples for one workload, locale, DPI and size."""
    groups = {}
    for run in runs:
        for row in run["results"]:
            key = (run["scenario"], row["locale"], row["dpi"], *row["size"])
            groups.setdefault(key, []).append(row)
    summaries = []
    for (scenario, locale, dpi, width, height), rows in sorted(groups.items()):
        fields = ("opened_ms", "settled_readback_ms", "first_wheel_uia_ms",
                  "reset_uia_ms", "reset_readback_ms", "publish_ms",
                  "half_ms", "half_readback_ms", "release_ms")
        if scenario == "renderCancel":
            fields = ("cancel_ms", "hidden_ms", "destroyed_ms", "release_ms")
        measures = {field[:-3]: quantiles(r[field] for r in rows if r[field] is not None)
                    for field in fields}
        edit_summary = {}
        for edit in ("half", "undo"):
            times = [r["edits_ms"][edit] for r in rows if edit in r.get("edits_ms", {})]
            if not times:
                continue
            require(len(times) == len(rows))
            edit_summary[edit] = {field: quantiles(t[field] for t in times if field in t)
                                  for field in sorted(set().union(*times))}
        summaries.append(dict(scenario=scenario, locale=locale, dpi=dpi, size=[width, height],
                              launches=len(rows), measures=measures, edits=edit_summary))
    return summaries


def test():
    labels = [{"x": value} for value in (4000, 1000, 2000, 2000)]
    require(aggregate(labels, "x") == {"n": 4, "median_ms": 2, "p95_ms": 4})
    require(aggregate(labels[:2], "x")["median_ms"] == 2.5)
    require(aggregate(labels, "missing") is None)
    require(quantiles(range(1, 21)) == {"n": 20, "median_ms": 10.5, "p95_ms": 19})
    example = dict(locale="en", dpi=96, size=[1000, 1000], cancel_ms=2, hidden_ms=3,
                   destroyed_ms=4, release_ms=6)
    cases = [example, dict(example, cancel_ms=12), dict(example, dpi=120)]
    primary, secondary = grouped([dict(scenario="renderCancel", results=cases)])
    require(primary["measures"]["cancel"] == {"n": 2, "median_ms": 7, "p95_ms": 12})
    require(secondary["launches"] == 1 and "opened" not in secondary["measures"])
    timing = dict(operation="scene", queue_us=42, times_us=dict(queued=18, scene=18,
                                                             compute=60, operation="scene"))
    verify_timing(timing)
    for bad in [dict(timing, queue_us=41), dict(timing, next_frame_us=1)]:
        try:
            verify_timing(bad)
        except ValueError:
            continue
        raise ValueError("invalid timing accepted")


if __name__ == "__main__":
    try:
        if sys.argv[1:] == ["--check"]:
            test()
            print("Verified timing invariants and quantiles")
        else:
            sha, *runs = sys.argv[1:]
            require(re.fullmatch(r"[a-fA-F0-9]{64}", sha))
            require(1 <= len(runs) <= 32 and len(set(runs)) == len(runs))
            data = [summarize(run, sha.upper()) for run in runs]
            print(json.dumps(dict(sha256=sha.upper(), runs=data, groups=grouped(data)),
                             allow_nan=False))
    except (OSError, ValueError, KeyError, TypeError, OverflowError, RecursionError):
        sys.exit("Invalid or incomplete controlled image measurement")
