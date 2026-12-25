"""Validate a balanced comparison of serial and bounded OCR resource checks."""
import argparse
from collections import defaultdict
import json
from pathlib import Path
import re
from statistics import median
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from threads import Q, check, count, counters, stats

ORDERS = ((1,2,3), (2,3,1), (3,1,2), (3,2,1), (1,3,2), (2,1,3))
CASES = ("one", "ten", "twenty-eight", "variable", "korean-enabled")
TIMES = ("verify_us", "reload_us", "warm_us", "cache_us")
FIELDS = {"serial", "extension", "block", "case", "workers", "actual", "exact", "characters",
          "before", "ready", "retired", *TIMES}


def series():
    for ext in (True, False):
        for name in CASES if ext else CASES[:-1]:
            for block, order in enumerate(ORDERS):
                for n in order:
                    yield ext, name, block, n


def budgets(log):
    rows = [line for line in log if line.startswith("verified default ")]
    check(len(rows) == 2, "default mode count")
    records = []
    for line, ext in zip(rows, ("true", "false"), strict=True):
        match = re.fullmatch(r"verified default extension=(true|false) processors=([0-9]+) workers=([1-3]) cached=0",
                             line)
        check(match and match[1] == ext, "default configuration")
        cores, actual = int(match[2]), int(match[3])
        expected = max(1, min(3 if ext == "true" else 2, cores // 4))
        check(count(cores) and actual == expected, "unexpected parallelism")
        records.append(dict(extension=ext == "true", processors=cores, workers=actual))
    return records


def comparison(groups):
    """Compare the same layout and order block, including any slow pairs."""
    results = {}
    for pack in ("base", "both"):
        by_pack = results[pack] = {}
        for limit in (2, 3):
            pairs = [(a, b) for (key, layout, n), serial in groups.items()
                     if key == pack and n == 1
                     for a, b in zip(serial, groups[key, layout, limit], strict=True)]
            check(all(a["block"] == b["block"] for a, b in pairs), "unmatched block")
            data = by_pack[limit] = {"n": len(pairs)}
            for field in ("verify_us", "reload_us", "warm_us"):
                ratios = [100 * (b[field] / a[field] - 1) for a, b in pairs]
                data[field] = dict(faster=sum(p < 0 for p in ratios), minimum=min(ratios),
                                   median=median(ratios), maximum=max(ratios))
            for index, label in enumerate(("serial_ticks", "trial_ticks")):
                ticks = [pair[index]["ready"]["cpu_100ns"] - pair[index]["before"]["cpu_100ns"]
                         for pair in pairs]
                data[label] = sum(ticks) if min(ticks) > 0 else None
    return results


def summarize(items, labels):
    check(len(items) == 162, "incomplete cold runs")
    last = None
    groups = defaultdict(list)
    initial = None
    peak = 0
    for i, (row, (ext, name, block, n)) in enumerate(zip(items, series(), strict=True), 1):
        check(set(row) == FIELDS and count(row["serial"]) and row["serial"] == i and row["case"] == name
              and row["extension"] is ext and count(row["block"],0) and row["block"] == block
              and row["workers"] == n and count(row["workers"]) and count(row["actual"])
              and row["actual"] == (n if ext else min(2,n)), "incorrect sequence")
        label = "one" if name == "korean-enabled" else name
        check(row["exact"] is True and count(row["characters"])
              and row["characters"] == len(labels[label]), "text changed")
        check(all(count(row[k]) for k in TIMES) and row["reload_us"] > row["verify_us"],
              "invalid clock")
        for stage in ("before", "ready", "retired"):
            sample = row[stage]
            counters(sample)
            if last is not None:
                check(all(last[k] <= sample[k] for k in ("peak_commit", "peak_working", "cpu_100ns")),
                      "nonmonotone process sample")
            last = sample
        handles = row["retired"]["handles"]
        if initial is None:
            initial = handles
        peak = max(handles, peak)
        check(peak <= initial + 1, "retired handles increased")
        groups[("both" if ext else "base", name, n)].append(row)
    report = {}
    for (pack, name, n), rows in groups.items():
        check(len(rows) == 6, "unbalanced series")
        duration = {k:stats([row[k] for row in rows]) for k in TIMES}
        cpu = [row["ready"]["cpu_100ns"] - row["before"]["cpu_100ns"] for row in rows]
        duration["cpu_100ns"] = stats(cpu) if min(cpu) > 0 else None
        duration["post_verify_us"] = stats([row["reload_us"] - row["verify_us"] for row in rows])
        duration["private_bytes"] = stats([row["ready"]["private"] for row in rows])
        report.setdefault(pack, {}).setdefault(name, {})[n] = duration
    return dict(groups=report, paired=comparison(groups), cycles=len(items),
                initial_handles=initial, peak_handles=peak,
                peak_commit=last["peak_commit"], peak_working=last["peak_working"])


def review(run, host, trials_only=False):
    files = Q.Evidence(run)
    proof = files.load("build.json")
    check(proof["case"] == run and proof["host"] == host and
          all(re.fullmatch(r"[0-9A-F]{64}", proof[k]) for k in ("host","inputs")), "identity")
    for name in ("build_identity", "cold_inspection"):
        lines = files.read(name+".log").decode("utf-8-sig").splitlines()
        check(lines[-1] == "status=0" and sum(line.startswith("test result: ok. 1 passed; 0 failed;")
                                              for line in lines) == 1, "completion")
    selected = None if trials_only else budgets(lines)
    _, labels = Q.fixtures(files)
    records = files.read("cold.jsonl", 512*1024)
    check(records.endswith(b"\n") and records.count(b"\n") == 162, "missing readings")
    rows = [json.loads(line, object_pairs_hook=Q.unique) for line in records.splitlines()]
    return dict(build=proof, defaults=selected, measurements=summarize(rows, labels),
                evidence_sha256=Q.digest(files.hashes))


if __name__ == "__main__":
    command = argparse.ArgumentParser(description=__doc__)
    command.add_argument("run")
    command.add_argument("--host", required=True)
    command.add_argument("--trials-only", action="store_true", help="historical runs without a default policy")
    args = command.parse_args()
    try:
        print(json.dumps(review(args.run, args.host, args.trials_only), allow_nan=False, separators=(",", ":")))
    except (TypeError, ValueError, OSError, KeyError, IndexError, AttributeError, RecursionError):
        command.exit(1, "Rejected cold OCR evidence\n")
