"""Independent, content-free review of the balanced OCR thread comparison."""
import argparse
from collections import defaultdict
import json
from math import ceil
from pathlib import Path
import runpy
from statistics import median
from types import SimpleNamespace

Q = SimpleNamespace(**runpy.run_path(str(Path(__file__).with_name("quality.py"))))
check = Q.require
ORDERS = ((2, 3, 4), (3, 4, 2), (4, 2, 3), (4, 3, 2), (3, 2, 4), (2, 4, 3))
NAMES = ("one", "ten", "twenty-eight", "variable", "tall", "repeated", "mixed")
COUNTERS = ("cpu_100ns", "handles", "private", "working", "peak_commit", "peak_working")


def count(x, minimum=1):
    return type(x) is int and minimum <= x < 2**63


def counters(sample):
    check(sample.keys() == set(COUNTERS) and all(count(n) for n in sample.values()), "counters")
    check(sample["peak_working"] >= sample["working"] and sample["peak_commit"] >= sample["private"],
          "process peaks")


def stats(values):
    return dict(n=len(values), median=median(values), p95=sorted(values)[ceil(.95*len(values))-1],
                maximum=max(values))


def summarize(result, reference):
    check(result.keys() == {"available", "rows"} and count(result["available"], 4), "processors")
    rows = result["rows"]
    check(len(rows) == 18, "incomplete series")
    measurements = defaultdict(lambda: defaultdict(list))
    processes = defaultdict(list)
    previous = 0
    for i, row in enumerate(rows):
        block = i//3
        threads = row["threads"]
        check(row.keys() == {"block", "threads", "groups", "loaded", "retired", "idle_us", "idle_cpu_100ns"}
              and count(row["block"], 0) and row["block"] == block and count(threads)
              and threads == ORDERS[block][i%3], "order")
        counters(row["loaded"])
        counters(row["retired"])
        check(count(row["idle_us"], 499000) and count(row["idle_cpu_100ns"], 0), "quiet counters")
        check(row["retired"]["cpu_100ns"] >= row["loaded"]["cpu_100ns"] + row["idle_cpu_100ns"],
              "inconsistent CPU intervals")
        check(len(row["groups"]) == len(NAMES), "missing shape")
        total_cpu = 0
        for name, group in zip(NAMES, row["groups"], strict=True):
            check(group.keys() == {"id", "chars", "first_us", "exact", "wall_us", "cpu_100ns"}
                  and group["id"] == name and group["exact"] is True
                  and count(group["chars"]) and group["chars"] == reference[name], "changed recognition")
            check(count(group["first_us"]) and count(group["cpu_100ns"])
                  and len(group["wall_us"]) == 4 and all(count(v) for v in group["wall_us"]), "duration")
            total_cpu += group["cpu_100ns"]
            measurements[threads][name].append(group)
        check(row["loaded"]["cpu_100ns"] >= previous + total_cpu, "CPU time reused")
        previous = row["retired"]["cpu_100ns"]
        processes[threads].append(row)
    report = {}
    for threads, samples in processes.items():
        cases = {}
        for name, groups in measurements[threads].items():
            check(len(groups) == 6, "incomplete balance")
            warm = [us/1000 for g in groups for us in g["wall_us"]]
            cases[name] = dict(warm_ms=stats(warm), initial_ms=stats([g["first_us"]/1000 for g in groups]),
                               cpu_ms_per_call=sum(g["cpu_100ns"] for g in groups)/(10000*len(warm)))
        report[threads] = dict(cases=cases,
            idle_cpu_ms=sum(r["idle_cpu_100ns"] for r in samples)/10000,
            idle_wall_ms=sum(r["idle_us"] for r in samples)/1000,
            retired_handles=[r["retired"]["handles"] for r in samples],
            retired_private_mib=[r["retired"]["private"]/2**20 for r in samples],
            loaded_private_mib=[r["loaded"]["private"]/2**20 for r in samples])
    return report


def review(run, host, active):
    evidence = Q.Evidence(run)
    receipt = evidence.load("build.json")
    check(receipt["case"] == run and receipt["host"] == host and len(host) == 64 and
          all(c in "0123456789ABCDEF" for c in host), "program identity")
    for tag in ("build_identity", "spinning_comparison" if active else "thread_comparison"):
        log = evidence.read(tag+".log").decode("utf-8-sig")
        check(log.splitlines()[-1] == "status=0" and "test result: ok. 1 passed; 0 failed;" in log,
              "incomplete process")
    _, labels = Q.fixtures(evidence)
    expected = {k: len(v) for k,v in labels.items()}
    example, = [r for r in evidence.load("corpus/calibration.json") if r["file"] == "calibration-12-34.png"]
    expected["mixed"] = len(example["text"])
    series = summarize(evidence.load("spinning.json" if active else "threads.json"), expected)
    return dict(build=receipt, intra_spinning=active, measurements=series, evidence_sha256=Q.digest(evidence.hashes))


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("run")
    cli.add_argument("--host", required=True)
    cli.add_argument("--active", action="store_true", help="compare the Spinning run")
    args = cli.parse_args()
    try:
        print(json.dumps(review(args.run, args.host, args.active), allow_nan=False, separators=(",", ":")))
    except (KeyError, IndexError, ValueError, TypeError, OSError, AttributeError, RecursionError):
        cli.exit(1, "Rejected OCR timing evidence\n")
