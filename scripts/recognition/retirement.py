"""Read only fixed, bounded JSON records from an owned OCR host experiment."""
import json
import math
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from audit import REQUEST, digest, read, require, rows, same

LIMITS = {"setup.json": 2048, "usage.jsonl": 12288, "passes.jsonl": 2048,
          "release.json": 512, "requests.jsonl": 2048, "checks.jsonl": 4096,
          "timing.jsonl": 2048, "retirement.json": 2048, "result.json": 1024, "heap.json": 512}
ORDER = ["initial", "loaded", "extended", *(f"idle-{i}" for i in range(8)),
         "released", "settled", "reloaded"]
SERIES = ("at_ms", "cpu_ticks", "private", "working", "threads", "handles", "gpu_count")
GPU = ("gpu_dedicated", "gpu_shared", "gpu_commit")
PHASES = (("cold", 120), ("again", 96), ("reload", 120))


def integer(number):
    return type(number) is int and 0 <= number < 2**63


def number(value):
    return type(value) in (float, int) and math.isfinite(value) and 0 <= value < 2**63


def memory(samples):
    same([row["label"] for row in samples], ORDER, "sample order")
    prev = None
    for row in samples:
        require(set(row) == {"label", "retry", *GPU, *SERIES}
                and all(integer(row[k]) for k in SERIES)
                and all(row[k] > 0 for k in ("private", "working", "threads", "handles")),
                "incomplete usage")
        if prev:
            require(row["at_ms"] > prev["at_ms"] and row["cpu_ticks"] >= prev["cpu_ticks"],
                    "regressed counter")
        prev = row
        require(row["retry"] is None or re.fullmatch("0x[0-9a-fA-F]{8}", row["retry"]), "counter retry")
        require(all(x is None or number(x) for x in (row[k] for k in GPU))
                and (row["gpu_count"] > 0) == (row["gpu_commit"] is not None), "GPU sample")
    return {s["label"]: s for s in samples}


def heap_trial(blob, action):
    require(action in ("observe", "offer"), "unrecognized heap arm")
    row, = rows(blob)
    require(set(row) == {"action", "duration_ns", "before", "after"}
            and row["action"] == action and integer(row["duration_ns"])
            and (row["duration_ns"] > 0) == (action == "offer"), "heap arm or duration")
    for key in ("before", "after"):
        values = row[key]
        require(type(values) is list and len(values) == 2
                and all(type(part) is list and len(part) == 3 and all(integer(x) for x in part)
                        for part in values), "missing heap or page summary")
        (used, commit, reserve), (private, _, images) = values
        require(0 < used <= commit <= reserve and private > 0 and images > 0, "incomplete heap counts")
    return row

def review(fetch, app, source, final):
    require(digest(app) and digest(source) and app != source, "binary identity")
    setup, = rows(fetch("setup.json"))
    language = setup["language"]
    require(language in ("zh", "en"), "locale")
    arm = {}
    if "heap" in setup:
        arm["heap"] = heap_trial(fetch("heap.json"), setup.pop("heap"))
    same(setup, dict(language=language, cycles=0, owner="controlled", physical_source="fixture HWND",
                     hash=app, source_sha256=source, retirement=True), "test scope")
    same(rows(fetch("requests.jsonl")), [REQUEST]*3, "translation identity")
    passes = rows(fetch("passes.jsonl"))
    timing = rows(fetch("timing.jsonl"))
    checks = rows(fetch("checks.jsonl"))
    latency = {}
    for count, ((phase, dpi), run, obs, test) in enumerate(zip(PHASES, passes, timing, checks, strict=True), 1):
        fields = ("start_ms", "drag_ms", "result_ms", "closed_ms")
        require(all(integer(run[k]) for k in fields)
                and run["start_ms"] < run["drag_ms"] < run["result_ms"] <= run["closed_ms"],
                "recognition clock")
        same(run, dict(phase=phase, dpi=dpi, requests=count, exact=True,
                       **{k: run[k] for k in fields}), "recognition order")
        stage = "retirement-" + phase
        same(test, dict(stage=stage, count=count, code=200, input_match=True, source="AUTO",
                        target="ZH-HANS"), "request confirmation")
        visible = obs["visible_ms"]
        require(number(visible) and 0 < visible <= run["drag_ms"]-run["start_ms"]+1, "visibility")
        same(obs, dict(stage=stage, dpi=dpi, visible_ms=visible), "overlay")
        latency[phase] = run["result_ms"] - run["drag_ms"]
    a, b, c = passes
    release, = rows(fetch("release.json"))
    lo, hi = release["absent_ms"], release["seen_ms"]
    same(release, dict(same_process=True, absent_ms=lo, seen_ms=hi), "same process")
    require(integer(lo) and integer(hi) and b["start_ms"] >= a["closed_ms"]+18000
            and b["closed_ms"] < a["drag_ms"]+120000 and lo >= a["result_ms"]+125000
            and b["drag_ms"]+120000 <= lo <= hi <= b["result_ms"]+130000 and hi-lo <= 1500
            and c["start_ms"] >= hi+3000, "release deadline")
    data = memory(rows(fetch("usage.jsonl")))
    at = lambda name: data[name]["at_ms"]
    require(at("initial") <= a["start_ms"] and a["closed_ms"] <= at("loaded") < b["start_ms"]
            and b["closed_ms"] <= at("extended") and at("idle-7") < lo
            and hi <= at("released") <= at("settled")-3000 and at("settled") <= c["start_ms"]
            and c["closed_ms"] <= at("reloaded"), "resource timing")
    for i in range(8):
        expected = b["closed_ms"]+5000+i*15000
        require(expected <= at(f"idle-{i}") <= expected+2500, "idle sample time")
    summary = dict(**arm, language=language, app=app, source=source, exact=3, latency_ms=latency,
                   absent_after_drag_ms=lo-b["drag_ms"], observed_after_drag_ms=hi-b["drag_ms"],
                   idle_ms=at("idle-7")-at("idle-0"),
                   idle_cpu_ticks=data["idle-7"]["cpu_ticks"]-data["idle-0"]["cpu_ticks"],
                   memory_instances=sum(row["gpu_count"] > 0 for row in data.values()),
                   private_change=data["settled"]["private"]-data["idle-7"]["private"])
    if final:
        same(rows(fetch("retirement.json")), [summary], "summary")
        same(rows(fetch("result.json")), [dict(status="passed", requests=3, user_desktop=False,
                                               idle=False)], "incomplete run")
    return summary


if __name__ == "__main__":
    try:
        op, stamp, host, card = sys.argv[1:]
        require(op in ("--measure", "--verify"), "invalid mode")
        result = review(lambda leaf: read(stamp, leaf, limits=LIMITS), host, card, op == "--verify")
        print(json.dumps(result, allow_nan=False))
    except (OSError, ValueError, KeyError, TypeError, IndexError, OverflowError, RecursionError) as err:
        reason = str(err) if type(err) is ValueError and re.fullmatch(r"[a-zA-Z ]{1,36}", str(err)) else type(err).__name__
        sys.exit("retirement evidence rejected " + reason)
