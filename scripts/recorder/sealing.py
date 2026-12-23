"""Verify stop checkpoints from the latest recorder probe, in microseconds."""
import argparse
import json
from statistics import median

from compare import load, split
from verify import ROOT, p95, require

PHASES = ("authorize", "tail", "submit", "finalize", "join", "cleanup")


def intervals(items, rows):
    require(len(items) == len(rows) and rows, "incomplete stop observations")
    result = []
    for raw, row in zip(items, rows, strict=True):
        fields = raw.split()
        require(len(fields) == 8 and fields[0] == "seal" and
                all(f.isascii() and f.isdecimal() and 1 <= len(f) <= 10 for f in fields[1:]),
                "invalid stop timing record")
        index, *stamps = map(int, fields[1:])
        require(index == row["clip"] and stamps[-1] == row["sealed_us"] and
                stamps == sorted(stamps) and 0 < stamps[0] and stamps[-1] < 2**32 - 1,
                "wrong record or nonmonotonic clock")
        require(abs(stamps[3] - stamps[2] - row["finalize_us"]) <= 1,
                "finalization clocks disagree")
        spans = [b - a for a, b in zip([0] + stamps[:-1], stamps, strict=True)]
        result.append(dict(row, **dict(zip(PHASES, spans, strict=True))))
    return result


def summarize(rows):
    ordered = sorted(rows, key=lambda r: r["sealed_us"])
    at = p95([r["sealed_us"] for r in rows])
    tail = next(r for r in ordered if r["sealed_us"] == at)
    measures = {}
    for key in (*PHASES, "sealed_us"):
        values = [r[key] for r in rows]
        measures[key] = dict(median=median(values), p95=p95(values), at_total_p95=tail[key])
    return dict(count=len(rows), at_source=tail["audio"], metrics=measures)


def evaluate(runs):
    require(len(runs) == len(set(runs)), "repeated matrix")
    identity = None
    all_rows, seen = [], set()
    for stamp in runs:
        rows, digests = load(stamp)
        require(identity in (None, digests), "different probe or source")
        identity = digests
        text = (ROOT / stamp / "native.log").read_text(encoding="utf8").splitlines()
        items = [s for s in text if s.startswith("seal ")]
        for row in intervals(items, rows):
            fingerprint = tuple(row[k] for k in ("clip", "encoded_us", *PHASES))
            require(fingerprint not in seen, "same trace in both runs")
            seen.add(fingerprint)
            all_rows.append(row)
    return dict(units="us", digest=identity, runs=runs, overall=summarize(all_rows),
                group={name: summarize(v) for name, v in split(all_rows).items()},
                audio={audio: summarize([r for r in all_rows if r["audio"] == audio])
                       for audio in ("Silent", "System")})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runs", nargs="+")
    args = parser.parse_args()
    try:
        print(json.dumps(evaluate(args.runs), allow_nan=False))
    except AssertionError as error:
        parser.exit(1, f"Stop timing failed: {error}\n")
    except (OSError, ValueError, TypeError, KeyError, IndexError, OverflowError):
        parser.exit(1, "Stop timing failed: invalid input\n")
