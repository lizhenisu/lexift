"""Compare matched reference/current 80-clip matrices on one host.

Supply pairs in order: REF1 CUR1 [REF2 CUR2 ...]. Two distinct runs per
build provide the 20 samples per display/frame-rate/quality combination.
"""
import argparse
from datetime import datetime, timezone
from fractions import Fraction
import json
import math
import re
from statistics import median

from verify import ROOT, p95, require


MINIMUM = 20
LIMITS_US = {"encoded_us": 750000, "sealed_us": 2000000}


def positive(value):
    return type(value) in (int, float) and math.isfinite(value) and value > 0


def split(rows):
    groups = {}
    for row in rows:
        key = f"{row['dpi']}-{row['fps']}-{row['quality']}"
        groups.setdefault(key, []).append(row)
    return groups


def gates(rows, limits, reference=None, *, full=True):
    """Recompute nearest-rank P95 from raw rows, never from group summaries.

    One short matrix still has a valid overall gate. Report every
    undersampled group, even if no threshold was exceeded in that group.
    """
    groups = split(rows)
    previous = split(reference) if reference is not None else None
    if previous is not None:
        require(groups.keys() == previous.keys(), "unpaired groups")
    failures, observations = [], []

    def assess(key, current, baseline):
        require(baseline is None or len(current) == len(baseline), "unpaired samples")
        eligible = full and len(current) >= MINIMUM
        estimates = {}
        over_limit = []
        over_ten = []
        for metric, limit in limits.items():
            values = [row[metric] for row in current]
            require(values and all(map(positive, values)), "invalid current durations")
            latest = p95(values)
            estimate = dict(p95=latest, limit=limit)
            if latest > limit:
                over_limit.append(metric)
            if baseline is not None:
                original = [row[metric] for row in baseline]
                require(all(map(positive, original)), "invalid reference durations")
                prior = p95(original)
                # 110/100 is permitted. Do not compare a rounded percentage.
                ratio = Fraction(str(latest)) / Fraction(str(prior))
                estimate.update(reference_p95=prior, change_percent=float((ratio-1)*100))
                if ratio > Fraction(11, 10):
                    over_ten.append(metric)
            estimates[metric] = estimate
        if not eligible:
            observations.append(key)
        elif over_limit or over_ten:
            failures.append(key)
        return dict(count=len(current), metrics=estimates, over_limit=over_limit,
                    over_10_percent=over_ten,
                    passed=not (over_limit or over_ten) if eligible else None)

    overall = assess("overall", rows, reference)
    details = {key: assess(key, data, previous[key] if previous is not None else None)
               for key, data in groups.items()}
    status = "failed" if failures else "observation" if observations else "passed"
    return dict(status=status, minimum=MINIMUM, relative=reference is not None, overall=overall,
                groups=details, failed=failures, observation_only=observations)


def publish(folder, name, report, write):
    # Failed reviews are evidence too. Never replace a previous analysis.
    if write:
        stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S.%fZ")
        path = folder / f"{name}-{stamp}.json"
        with path.open("x", encoding="utf8") as stream:
            json.dump(report, stream, indent=2, allow_nan=False)
        print(path.name)
    checks = report["gates"]
    print(json.dumps(checks if write else report, allow_nan=False))
    require(not checks["failed"], "P95 threshold exceeded in " + ", ".join(checks["failed"]))
    return report


def load(stamp):
    require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp), "fixture ID")
    folder = ROOT / stamp

    def text(name):
        return (folder / name).read_text(encoding="utf8").strip()

    native = text("native.log").splitlines()
    require(native[0] == "mode Matrix" and native[-1] == "passed release", "native completion")
    data = [json.loads(line) for line in text("decode.jsonl").splitlines()]
    require(len(data) == 82 and data[-1] == {"passed": 80}, "incomplete independent results")
    require(sorted(json.loads(text("negative.json"))["rejected"]) ==
            sorted(["missing", "count", "repeated", "lost", "pause", "marker", "color", "truncated"]),
            "negative controls")
    rows = data[:80]
    require([row["clip"] for row in rows] == list(range(1, 81)), "missing clip")
    samples = [line.split() for line in native if line.startswith("clip ")]
    fields = {"clip": 1, "dpi": 2, "fps": 3, "quality": 4, "audio": 5, "width": 6, "height": 7,
              "frames": 8, "submitted_us": 13, "encoded_us": 14, "sealed_us": 15, "finalize_us": 16}
    require(len(samples) == 80 and all(len(line) == 21 and all(
            str(row[name]) == line[pos] for name, pos in fields.items())
            for row, line in zip(rows, samples)), "native measurement mismatch")
    require(all(row["width"] == 640 and row["height"] == 360 and
                row["fps"]*.9 <= row["rate"] <= row["fps"] for row in rows), "content policy")
    for dpi in (96, 120):
        for fps in (30, 60):
            for quality in ("Standard", "High"):
                audio = [r["audio"] for r in rows if (r["dpi"], r["fps"], r["quality"]) == (dpi, fps, quality)]
                require(audio == ["Silent", "System"] * 5, "matrix shape or audio alternation")
    for metric, source in (("first_encoded_p95_us", "encoded_us"), ("stop_to_sealed_p95_us", "sealed_us")):
        require(p95([row[source] for row in rows]) == data[-2][metric] <= LIMITS_US[source],
                "inconsistent or failed overall P95")
    digests = [text(name + ".sha256") for name in ("probe", "source")]
    require(all(re.fullmatch(r"[A-F0-9]{64}", digest) for digest in digests), "missing build or source hash")
    return rows, digests


def statistics(before, after, field):
    a = [row[field] for row in before]
    b = [row[field] for row in after]
    require(a and len(a) == len(b) and all(map(positive, a+b)), "paired durations")
    return dict(median=[median(a), median(b)], p95=[p95(a), p95(b)], maximum=[max(a), max(b)],
                median_change_percent=(median(b)-median(a))*100/median(a),
                p95_change_percent=(p95(b)-p95(a))*100/p95(a),
                median_paired_delta=median(y-x for x, y in zip(a, b, strict=True)))


def compare(before, after, *additional, write=True):
    runs = (before, after, *additional)
    require(len(runs) % 2 == 0 and len(set(runs)) == len(runs), "distinct paired runs required")
    fields = ("clip", "dpi", "fps", "quality", "audio", "width", "height", "target_bps")
    a, b, seen, probes = [], [], set(), None
    for left, right in zip(runs[::2], runs[1::2]):
        baseline, old = load(left)
        current, new = load(right)
        require(old[1] == new[1], "different source program")
        pair = (old[0], new[0], old[1])
        require(probes is None or probes == pair, "mixed builds or source program")
        probes = pair
        for rows in (baseline, current):
            for r in rows:
                trace = (r["clip"], r["submitted_us"], r["encoded_us"], r["sealed_us"], r["finalize_us"])
                require(trace not in seen, "duplicated native measurements")
                seen.add(trace)
        for x, y in zip(baseline, current, strict=True):
            require(all(x[name] == y[name] for name in fields), "unpaired operations")
        a.extend(baseline)
        b.extend(current)

    def summary(x, y):
        return {field: statistics(x, y, field)
                for field in ("submitted_us", "encoded_us", "sealed_us", "finalize_us")}

    checks = gates(b, LIMITS_US, a)
    old_groups = split(a)
    by_group = {key: summary(old_groups[key], rows) for key, rows in split(b).items()}
    report = dict(reference=before, current=after, pairs=list(zip(runs[::2], runs[1::2])),
                  probes=list(probes[:2]), source=probes[2], overall=summary(a, b), groups=by_group,
                  review_over_10_percent=checks["overall"]["over_10_percent"], gates=checks)
    return publish(ROOT / runs[-1], "comparison", report, write)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference")
    parser.add_argument("current")
    parser.add_argument("additional", nargs="*")
    parser.add_argument("--read-only", action="store_true", help="print the report without writing a file")
    args = parser.parse_args()
    try:
        compare(args.reference, args.current, *args.additional, write=not args.read_only)
    except AssertionError as error:
        parser.exit(1, f"Matrix review failed: {error}\n")
    except (OSError, ValueError, TypeError, KeyError, IndexError, OverflowError):
        parser.exit(1, "Matrix review failed: unreadable or inconsistent evidence\n")
