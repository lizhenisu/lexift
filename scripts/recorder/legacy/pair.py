"""Summarize one pair of verified rc.18/Next matrices without running either program."""
import hashlib
import json
import math
from pathlib import Path
import re
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from measure import layout, load, locked, order
from prepare import checked, digest, identifier, require
from review import assess, cases, resource_cost, validate


def stamp(value):
    require(re.fullmatch(r"[0-9]{8}T[0-9]{6}\.[0-9]{6}Z", value), "report timestamp")
    return value


def rows(path, limit, expected_hash):
    with locked(path) as file:
        data = file.read(limit + 1)
    require(0 < len(data) <= limit and hashlib.sha256(data).hexdigest() == expected_hash,
            "record mismatch")
    return data.decode("utf-8").splitlines()


def verify_clip(native, decoded, index, backend, expected):
    # Do not trust a summary (or a short/repeated decode log) to identify
    # individual recordings. Keep the independent decoder's measurements.
    fixed = dict(native, index=index, backend=backend, movie_sha256=expected,
                 prepare_plus_encoded_us=native["prepare_us"] + native["encoded_us"],
                 **resource_cost(native))
    observed = {"rate", "patch_mae", "patch_mae_p95", "actual_bps", "probe_s", "decode_s"}
    require(set(decoded) == set(fixed) | observed and
            {key: decoded[key] for key in fixed} == fixed, "record pairing")
    require(all(type(decoded[key]) in (int, float) and math.isfinite(decoded[key])
                and decoded[key] >= 0 for key in observed)
            and decoded["actual_bps"] > 0 and decoded["decode_s"] > 0 and decoded["probe_s"] > 0,
            "decode measurements")
    if native["moving"]:
        require(native["fps"] * .9 <= decoded["rate"] <= native["fps"], "update rate")
    else:
        require(decoded["rate"] == 0, "still rate")


def compile_matrix(mode, report, rounds):
    require(mode in ("HdMatrix", "CostMatrix") and report["mode"] == mode
            and report["status"] == "passed" and report["failures"] == []
            and report["unmeasured_cpu"] == [] and "next_adapter_experiment" not in report,
            "completed default matrix required")
    stats = assess(mode, rounds)
    # Serialize tuples as in the original JSON file.
    require(all(report[key] == value for key, value in json.loads(json.dumps(stats, allow_nan=False)).items()),
            "summary disagrees with measurements")
    require(stats["gates"]["status"] == stats["rc18_absolute"]["status"] == "passed"
            and not stats["prepare_plus_encoded"]["failed"], "timing gates")
    data = stats["diagnostic_p95"]
    costs = stats["job_cpu_p95"]
    groups = {}
    for key in data["rc18"]:
        results = {}
        for backend in ("rc18", "next"):
            group = data[backend][key]
            require(group["count"] == (160 if key == "overall" else 20), "sample count")
            results[backend] = {column: group[column] for column in (
                "count", "encoded_us", "prepare_plus_encoded_us", "sealed_us", "min_hz", "patch_mae")}
            results[backend].update(costs[backend][key])
        groups[key] = results
    require(len(groups) == 9, "group coverage")
    return dict(extent=stats["physical_extent"], groups=groups, peaks=stats["job_peak_bytes"],
                session=report["session"], decoded=report["decoded"],
                frames=sum(item["frames"] for batch in rounds for item in batch),
                clips=sum(len(batch) for batch in rounds))


def matrix(root, receipt, mode, session, time):
    home = checked(root / "runs" / identifier(session), folder=True)
    report_path = home / f"review-{stamp(time)}.json"
    report = load(report_path)
    analysis = {p.name: digest(p) for p in (HERE/"review.py", HERE.parent/"verify.py", HERE.parent/"compare.py")}
    require(report["build"] == root.name and report["session"] == session and
            report["executable"] == receipt["executable"] and report["old"] == receipt["old"]
            and report["analysis"] == analysis, "different build or decoder")
    sequence = order(mode)
    plan = load(home/"plan.json")
    capture = load(home/"captured.json")
    require(plan == dict(schema=1, build=root.name, mode=mode, order=sequence, receipt=digest(root/"build.json"))
            and report["captured"] == digest(home/"captured.json")
            and capture["plan"] == digest(home/"plan.json"), "capture identity")
    content = rows(home / f"decoded-{time}.jsonl", 4 << 20, report["decoded"])
    count = len(cases(mode))
    require(len(content) == count * len(sequence), "incomplete decode")
    batches = []
    for index, (arm, backend) in enumerate(zip(capture["rounds"], sequence, strict=True)):
        records = rows(home / f"native-{index}.jsonl", 1 << 20, arm["log"])
        require(arm["backend"] == backend and records[0] == f"ready {backend} {mode} {index}"
                and records[-1] == "retired", "native completion")
        native = validate([json.loads(line) for line in records[1:-1]], mode, backend, cycles=True)
        batch = [json.loads(line) for line in content[index*count:(index+1)*count]]
        for raw, entry, expected in zip(native, batch, arm["clips"], strict=True):
            verify_clip(raw, entry, index, backend, expected)
            with locked(home / str(index) / f"clip-{raw['clip']:03}.mp4") as file:
                require(hashlib.file_digest(file, "sha256").hexdigest() == expected, "changed clip")
        batches.append(batch)
    return dict(compile_matrix(mode, report, batches), report=report_path.name, sha256=digest(report_path))


def pair(build, wide, wide_time, small, small_time):
    require(wide != small, "duplicate session")
    root, receipt = layout(build, before_capture=False)
    require("adapter" not in receipt, "experimental build")
    results = [matrix(root, receipt, *request) for request in (
        ("HdMatrix", wide, wide_time), ("CostMatrix", small, small_time))]
    return dict(schema=1, scope="silent fixture windows only", build=build, old=receipt["old"],
                executable=receipt["executable"], matrices=results,
                frames=sum(m["frames"] for m in results), clips=sum(m["clips"] for m in results))


if __name__ == "__main__":
    if len(sys.argv) != 6:
        raise SystemExit("use BUILD HD_SESSION HD_REVIEW_TIME COST_SESSION COST_REVIEW_TIME")
    try:
        print(json.dumps(pair(*sys.argv[1:]), allow_nan=False, sort_keys=True))
    except (OSError, ValueError, AssertionError, TypeError, KeyError, IndexError) as error:
        raise SystemExit("pair rejected " + type(error).__name__) from None
