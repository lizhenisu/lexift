"""Check one smoke run or repeated 96/120-DPI pairs of 40-cycle timing runs.

Two pairs provide 20 samples per combination. Add --reference and the same
number of matching reference runs to enforce the relative P95 thresholds.
"""
import argparse
from fractions import Fraction
import json
import re
from statistics import median

from compare import gates, publish, split
from quit_checks import check_bindings
from verify import ROOT, p95, require


def read(stamp, seen=None):
    require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp), "run ID")
    folder = ROOT / "host" / stamp

    def load(filename):
        return json.loads((folder / filename).read_text(encoding="utf8"))

    setup = load("setup.json")
    require(setup.get("timing_matrix") is True and setup["scene_proof"] is False and
            re.fullmatch("[A-Fa-f0-9]{64}", setup["sha256"]), "dedicated measurement mode")
    count = setup["cycles"]
    result = load("result.json")
    require(count in (4, 40) and result["status"] == "passed", "native interactions")
    check_bindings(setup, result)
    lifetime = load("lifetime-review.json")
    require(load("host-decode.json")["frames"] > 0 and lifetime["cycles"] == count and
            lifetime["sound_cycles"] == count//2,
            "independent decode and retirement first")
    raw = (folder / "recording-timing.jsonl").read_text(encoding="utf8").splitlines()
    require(len(raw) == count, "timing row count")
    events = [json.loads(line) for line in raw]
    rows = align(events, count, setup["dpi"])
    if seen is None:
        seen = set()
    for event in events:
        trace = tuple(event[k] for k in ("start_before", "finish_before", "encoded_100ns", "sealed_100ns"))
        require(trace not in seen, "repeated input measurement")
        seen.add(trace)
    return folder, setup, rows


PHASES = ("input_to_control", "control_to_writer", "writer_to_permit", "permit_to_grant",
          "grant_to_first_frame", "frame_to_submit", "submit_to_encoded")


def align(events, count, dpi):
    require(count in (4, 40) and len(events) == count and dpi in (96, 120), "timing shape")
    rows = []
    previous = 0
    for i, row in enumerate(events):
        g = 4*i//count
        fps = 30 if g < 2 else 60
        require(row["round"] == i+1 and row["dpi"] == dpi and row["fps"] == fps
                and row["standard"] is (g % 2 == 0) and row["system_sound"] is (i % 2 == 1),
                "matrix assignment")
        frequency = row["qpc_frequency"]
        require(frequency == events[0]["qpc_frequency"] and all(type(row[k]) is int and row[k] > 0
                for k in ("qpc_frequency", "start_before", "start_after", "finish_before", "finish_after",
                          "encoded_100ns", "sealed_100ns")), "counter frequency or timestamps")

        def ts(name):
            return Fraction(10_000_000 * row[name], frequency)

        start, start_ack = ts("start_before"), ts("start_after")
        stop, stop_ack = ts("finish_before"), ts("finish_after")
        encoded, sealed = row["encoded_100ns"], row["sealed_100ns"]
        require(previous < start <= start_ack < stop and start < encoded < stop <= stop_ack and stop < sealed,
                "stale or inverted timestamps")
        require(("opening_100ns" in row) == ("opening_100ns" in events[0]), "partial opening trace")
        detail = {}
        if "opening_100ns" in row:
            markers = row["opening_100ns"]
            require(type(markers) is list and len(markers) == len(PHASES)-1 and
                    all(type(v) is int and v > 0 for v in markers), "invalid opening trace")
            bounds = [start, *markers, encoded]
            require(bounds == sorted(bounds), "out of order opening trace")
            detail = dict(opening_ms={k: float((b-a)/Fraction(10000)) for k, a, b in
                                      zip(PHASES, bounds[:-1], bounds[1:], strict=True)})
        previous = max(sealed, stop_ack)
        rows.append(dict(**detail, dpi=dpi, fps=fps, quality="standard" if row["standard"] else "high",
                         system=row["system_sound"], start_ms=float((encoded-start)/10000),
                         start_lower_ms=max(0., float((encoded-start_ack)/10000)),
                         stop_ms=float((sealed-stop)/10000),
                         stop_lower_ms=max(0., float((sealed-stop_ack)/10000))))
    return rows


def summarize(rows):
    def report(name):
        values = [row[name] for row in rows]
        return dict(median_ms=median(values), p95_ms=p95(values), max_ms=max(values))
    return dict(count=len(rows), input_to_first=report("start_ms"), input_to_sealed=report("stop_ms"))


def matrix(stamps, seen):
    require(stamps and (len(stamps) == 1 or len(stamps) % 2 == 0), "one run or complete screen pairs")
    samples = [read(stamp, seen) for stamp in stamps]
    folder, first, _ = samples[0]
    rows, conditions = [], {}
    for index, (_, setup, data) in enumerate(samples):
        dpi = setup["dpi"]
        if len(samples) > 1:
            require(setup["sha256"] == first["sha256"] and setup["cycles"] == 40 and
                    (index % 2 == 0 or samples[index-1][1]["dpi"] != dpi),
                    "matching build and complete 96/120 DPI pairs required")
        # Preserve intentional differences between the two screens, but do
        # not mix languages, appearance or fixtures on any single screen.
        profile = {k: setup.get(k) for k in ("cycles", "language", "theme", "source", "fixture_version",
                                             "audio", "synthetic_input", "drawing", "motion",
                                             "busy_bindings", "busy_annotation", "host_keys", "external_keys")}
        require(conditions.setdefault(dpi, profile) == profile, "mixed timing profiles")
        rows.extend(data)
    return folder, first["sha256"], rows, conditions


def opening(stamp):
    """One same-run decomposition. This is never a substitute for the timing gates."""
    _, digest, rows, _ = matrix([stamp], set())
    require(all("opening_ms" in r for r in rows), "counter details unavailable")

    def stages(part):
        result = dict(samples=len(part), total=summarize(part)["input_to_first"])
        for phase in PHASES:
            points = [r["opening_ms"][phase] for r in part]
            result[phase] = dict(median_ms=median(points), p95_ms=p95(points))
        return result

    return dict(session=stamp, sha256=digest, dpi=rows[0]["dpi"], overall=stages(rows),
                frame_rate={fps: stages([r for r in rows if r["fps"] == fps]) for fps in (30, 60)},
                audio={mode: stages([r for r in rows if r["system"] == enabled])
                       for mode, enabled in (("silent", False), ("system", True))})


def review(stamps, reference=None, *, write=True):
    all_runs = [*stamps, *(reference or [])]
    require(len(all_runs) == len(set(all_runs)), "distinct timing runs required")
    seen = set()
    folder, digest, rows, conditions = matrix(stamps, seen)
    full = len(stamps) >= 2
    baseline = reference_digest = None
    if reference is not None:
        require(len(reference) == len(stamps), "unpaired run count")
        _, reference_digest, baseline, original = matrix(reference, seen)
        require(conditions == original, "reference timing profile mismatch")
    grouped = {key: summarize(data) for key, data in split(rows).items()}
    checks = gates(rows, {"start_ms": 750, "stop_ms": 2000}, baseline, full=full)
    result = dict(summary=summarize(rows), runs=stamps, group=grouped, complete_80=full, upper_bound=True,
                  sha256=digest, reference=reference, reference_sha256=reference_digest,
                  profiles=conditions, gates=checks)
    return publish(folder, "timing-both" if full else "timing-one", result, write)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runs", nargs="+")
    parser.add_argument("--reference", nargs="+", help="matched baseline runs for comparison")
    parser.add_argument("--read-only", action="store_true", help="print the report without writing a file")
    parser.add_argument("--opening", action="store_true", help="read the opening counters for one run")
    args = parser.parse_args()
    try:
        if args.opening:
            require(len(args.runs) == 1 and not args.reference, "expected one run without a baseline")
            print(json.dumps(opening(args.runs[0]), allow_nan=False))
        else:
            review(args.runs, args.reference, write=not args.read_only)
    except AssertionError as error:
        parser.exit(1, f"Host timing failed: {error}\n")
    except (OSError, ValueError, TypeError, KeyError, IndexError, OverflowError):
        parser.exit(1, "Host timing failed: unreadable or inconsistent evidence\n")
