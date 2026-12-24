"""Review explicitly recorded post-discard resources for an isolated host."""
import json
import re
from statistics import linear_regression, median
import sys

from verify import ROOT, p95, require


def read(folder, name):
    return json.loads((folder / name).read_text(encoding="utf8"))


def page_changes(events, before, after):
    """Use process counters in the gap between the two distinct markers."""
    checkpoints = [event for event in events if event.get("step") in ("headless", "pages")]
    require([event["step"] for event in checkpoints] == ["headless", "pages"], "phase order")
    start, stop = [event["elapsed_ms"] for event in checkpoints]
    sample = before["elapsed_ms"]
    require(all(type(t) is int for t in (start, sample, stop)) and
            0 < start < sample < stop and 1500 <= sample-start <= 3500 and
            4000 <= stop-start <= 8500, "idle checkpoint timing")
    changes = {}
    for field in ("private_bytes", "working_set_bytes", "handles", "threads", "visible"):
        a, b = before[field], after[field]
        require(all(type(x) is int and 0 <= x < 2**63 for x in (a, b)), "idle process sample")
        require((a == b == 0) if field == "visible" else min(a, b) > 0, "idle process occupancy")
        changes[field] = b - a
    return dict(before=before, delta=changes, headless_ms=start, pages_ms=stop)


def check_idle(interval):
    wall, cpu, cores = interval["wall_ms"], interval["cpu_ms"], interval["processors"]
    require(type(cores) is int and cores > 0 and type(wall) in (int, float) and
            14950 <= wall < 120000 and type(cpu) in (int, float) and 0 <= cpu <= wall * cores,
            "CPU counters")
    ratio = interval["percent_machine"]
    require(type(ratio) in (int, float) and abs(ratio - 100 * cpu / wall / cores) < 1e-6, "idle CPU rate")


def compare_summary(actual, stored):
    def canonical(value):
        return json.dumps(value, sort_keys=True, allow_nan=False, separators=(",", ":"))
    require(canonical(actual) == canonical(stored), "changed host report")


def decisions_by_key(rows):
    expected = [("initial-enter", 13), ("escape", 27), ("keep", 13), ("discard", 13)]
    require(len(rows) == len(expected), "decision keyboard coverage")
    for row, (action, key) in zip(rows, expected, strict=True):
        require(row["action"] == action and type(row["key"]) is int and row["key"] == key,
                "wrong decision key")
        require(row["initial"] in ("dialog", "video-keep"), "unsafe initial decision")
        target = "video-" + action if action in ("keep", "discard") else row["initial"]
        require(row["active"] == target and row["preserved"] is (action != "discard") and
                row["reverse"] is (action == "discard"), "wrong decision or lost edit")
    return len(rows)


def review(stamp, audit=False):
    require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp), "run ID")
    folder = ROOT / "host" / stamp
    setup = read(folder, "setup.json")
    count = setup["cycles"]
    require(1 <= count <= 100 and not setup["scene_proof"], "lifetime mode")
    require(read(folder, "result.json")["status"] == "passed", "native host interactions")
    require(read(folder, "host-decode.json")["frames"] > 0, "final output decode")
    points = [json.loads(line) for line in (folder / "lifetime.jsonl").read_text().splitlines()]
    require([row["round"] for row in points] == list(range(count + 2)), "missing rounds")
    require(not any(row["visible"] for row in points), "remaining visible windows")
    events = [json.loads(line) for line in (folder / "review.jsonl").read_text().splitlines()]
    dialogs = [e for e in events if e["step"] in ("cycle-save-cancel", "save-cancel", "save")]
    require([e["step"] for e in dialogs] ==
            ["cycle-save-cancel"] * (count // 5) + ["save-cancel", "save"], "dialog coverage")
    require(all(e["exited"] and e["code"] == 0 and not e["window"] for e in dialogs),
            "helper retirement")
    require(sum(e["step"] == "ready" for e in events) == count + 1, "recording window count")
    active = points[1:-1]
    times = [p["cycle_ms"] for p in active]
    require(min(times) > 0 and points[0]["cycle_ms"] == points[-1]["cycle_ms"] == 0,
            "cycle timing")
    report = {"cycles": count, "complete_100": count == 100, "dialog_cancelled": count // 5,
              "sound_cycles": count // (2 if setup.get("timing_matrix") else 4), "median_cycle_ms": median(times),
              "p95_cycle_ms": p95(times), "manual_trend_review_required": True}
    keylog = folder / "decision-keys.jsonl"
    if setup.get("decision_keys") or keylog.exists():
        require(setup.get("decision_keys") is True and setup["keys"] is True and count == 1,
                "dedicated decision run")
        report["decision_keys"] = decisions_by_key(
            [json.loads(line) for line in keylog.read_text(encoding="utf8").splitlines()])
    if setup.get("cycle_interruptions"):
        schedule = [(i, phase, close) for i, phase, close in (
            (1, "Colors", False), (2, "Encoding", True), (3, "Encoding", False),
            (50, "Colors", False), (100, "Encoding", True)) if i <= count]
        cancellations = [e for e in events if e["step"] == "cycle-cancel-gif"]
        require([(e["round"], e["phase"], e["close"]) for e in cancellations] == schedule and
                all(e["same_edit"] and not e["published"] for e in cancellations),
                "repeated cancellation did not preserve the edit")
        helpers = [e for e in events if e["step"].startswith("cycle-gif-")]
        require([e["step"] for e in helpers] == [f"cycle-gif-{i}-{phase}" for i, phase, _ in schedule] and
                all(e["exited"] and e["code"] == 0 and not e["window"] for e in helpers),
                "interruption dialog retirement")
        report["gif_cancelled"] = len(cancellations)
        report["close_during_encoding"] = sum(e["close"] for e in cancellations)
    if setup.get("measure_idle"):
        stages = [e["step"] for e in events if e["step"] in ("headless", "pages")]
        require(stages == ["headless", "pages"], "renderer and page retirement")
        idle = read(folder, "idle.json")
        require(idle["visible"] == 0 and idle["wall_ms"] >= 14950, "idle interval")
        require(idle["cpu_ms"] >= 0 and idle["processors"] > 0, "CPU counters")
        report["after_suspension"] = idle
        before = folder / "before-pages.json"
        if "idle_transition" in setup or before.exists():
            require(type(setup.get("idle_transition")) is int and setup["idle_transition"] == 1,
                    "idle observation version")
            check_idle(idle)
            report["release"] = page_changes(events, read(folder, "before-pages.json"), idle)
    for key in ("handles", "windows", "threads", "gdi", "user", "private_bytes",
                "working_set_bytes", "gpu_instances", "gpu_committed_bytes",
                "gpu_shared_bytes", "gpu_dedicated_bytes"):
        values = [p[key] for p in active]
        entry = {"observed": sum(v is not None for v in values),
                 "baseline": points[0][key], "idle": points[-1][key]}
        if None not in values:
            n = min(20, max(1, count // 4))
            start = min(10, count // 10)
            slope = None
            if count >= 4:
                tail = values[-(count // 2):]
                slope = linear_regression(range(len(tail)), tail).slope
            entry.update(early_median=median(values[start:start+n]),
                         late_median=median(values[-n:]), last_half_slope=slope, peak=max(values))
        report[key] = entry
    if audit:
        compare_summary(report, read(folder, "lifetime-review.json"))
    else:
        with (folder / "lifetime-review.json").open("x", encoding="utf8") as out:
            json.dump(report, out, indent=2, allow_nan=False)
    print(json.dumps(report))


if __name__ == "__main__":
    require(len(sys.argv) == 2 or (len(sys.argv) == 3 and sys.argv[2] == "--audit"),
            "expected run ID and optional --audit")
    review(sys.argv[1], len(sys.argv) == 3)
