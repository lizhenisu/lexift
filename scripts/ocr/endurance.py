"""Bounded replay for the dedicated dual-reader lifetime run."""
import argparse
import json
from pathlib import Path
import re
from statistics import linear_regression, median
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from threads import Q, check, count, counters, stats

SIZE = 1000


def trend(series):
    return dict(blocks=[median(series[n:n+100]) for n in range(0, SIZE, 100)],
                late_slope=linear_regression(range(500), series[-500:]).slope,
                last_min=min(series[-100:]), last_max=max(series[-100:]), peak=max(series))


def summarize(items, chars):
    check(len(items) == SIZE and count(chars), "cycle coverage")
    last = None
    elapsed = 0
    for i, item in enumerate(items, 1):
        check(set(item) == {"cycle", "loaded", "retired", "elapsed_us", "load_us", "warm_us", "exact", "characters"}
              and count(item["cycle"]) and i == item["cycle"] and item["exact"] is True
              and count(item["characters"]) and item["characters"] == chars, "cycle identity")
        for name in ("loaded", "retired"):
            current = item[name]
            counters(current)
            if last is not None:
                check(all(current[f] >= last[f] for f in ("cpu_100ns", "peak_commit", "peak_working")),
                      "invalid process counters")
            last = current
        check(all(count(item[k]) for k in ("elapsed_us", "load_us", "warm_us"))
              and item["elapsed_us"] - elapsed >= item["load_us"] + item["warm_us"] - 1,
              "invalid interval")
        elapsed = item["elapsed_us"]
    handles = [row["retired"]["handles"] for row in items]
    check(max(handles) <= handles[0]+1, "retired handle increase")
    result = {name: {key: trend([row[name][key] for row in items]) for key in ("private", "working", "handles")}
              for name in ("loaded", "retired")}
    return dict(cycles=SIZE, elapsed_us=elapsed, series=result,
                sampled_cpu_ticks=last["cpu_100ns"] - items[0]["loaded"]["cpu_100ns"],
                load_us=stats([row["load_us"] for row in items]),
                warm_us=stats([row["warm_us"] for row in items]))


def review(run, program):
    evidence = Q.Evidence(run)
    receipt = evidence.load("build.json")
    check(receipt["case"] == run and receipt["host"] == program and
          all(re.fullmatch("[A-F0-9]{64}", receipt[k]) for k in ("host", "inputs")), "identity")
    for key in ("build_identity", "endurance"):
        log = evidence.read(key+".log").decode("utf-8-sig").splitlines()
        check(log[-1] == "status=0" and sum(line.startswith("test result: ok. 1 passed; 0 failed;")
                                            for line in log) == 1, "completion")
    _, labels = Q.fixtures(evidence)
    data = evidence.read("endurance.jsonl", 1024*1024)
    check(data.endswith(b"\n") and data.count(b"\n") == SIZE, "incomplete measurements")
    rows = [json.loads(line, object_pairs_hook=Q.unique) for line in data.splitlines()]
    return dict(build=receipt, measurements=summarize(rows, len(labels["one"])),
                evidence_sha256=Q.digest(evidence.hashes))


if __name__ == "__main__":
    command = argparse.ArgumentParser(description=__doc__)
    command.add_argument("run")
    command.add_argument("--host", required=True)
    args = command.parse_args()
    try:
        print(json.dumps(review(args.run, args.host), allow_nan=False, separators=(",", ":")))
    except (TypeError, ValueError, OSError, KeyError, IndexError, AttributeError, RecursionError):
        command.exit(1, "Rejected OCR lifetime evidence\n")
