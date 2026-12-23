"""Compare completed 80-clip controlled matrices made on one host."""
from datetime import datetime, timezone
import json
import re
from statistics import median
import sys

from verify import ROOT, p95, require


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
    require(all(row["rate"] >= row["fps"]*.9 for row in rows), "insufficient content changes")
    for metric, source in (("first_encoded_p95_us", "encoded_us"), ("stop_to_sealed_p95_us", "sealed_us")):
        require(p95([row[source] for row in rows]) == data[-2][metric], "inconsistent P95")
    digests = [text(name + ".sha256") for name in ("probe", "source")]
    require(all(re.fullmatch(r"[A-F0-9]{64}", digest) for digest in digests), "missing build or source hash")
    return rows, digests


def statistics(before, after, field):
    a = [row[field] for row in before]
    b = [row[field] for row in after]
    require(a and len(a) == len(b) and min(a+b) > 0, "paired durations")
    return dict(median=[median(a), median(b)], p95=[p95(a), p95(b)], maximum=[max(a), max(b)],
                median_change_percent=(median(b)/median(a)-1)*100,
                p95_change_percent=(p95(b)/p95(a)-1)*100,
                median_paired_delta=median(y-x for x, y in zip(a, b, strict=True)))


def compare(before, after):
    require(before != after, "two different runs required")
    a, old = load(before)
    b, new = load(after)
    require(old[1] == new[1], "different source program")
    groups = {}
    for x, y in zip(a, b, strict=True):
        fields = ("clip", "dpi", "fps", "quality", "audio", "width", "height", "target_bps")
        require(all(x[name] == y[name] for name in fields), "unpaired operations")
        key = f"{x['dpi']}-{x['fps']}-{x['quality']}"
        groups.setdefault(key, []).append((x, y))
    require(len(groups) == 8 and all(len(v) == 10 for v in groups.values()), "matrix shape")

    def summary(x, y):
        return {field: statistics(x, y, field)
                for field in ("submitted_us", "encoded_us", "sealed_us", "finalize_us")}

    overall = summary(a, b)
    by_group = {key: summary(*zip(*pairs, strict=True)) for key, pairs in groups.items()}
    regressed = [k for k in ("encoded_us", "sealed_us") if overall[k]["p95_change_percent"] > 10.]
    report = dict(reference=before, current=after, probes=[old[0], new[0]], source=old[1], overall=overall,
                  groups=by_group, review_over_10_percent=regressed)
    path = ROOT / after / datetime.now(timezone.utc).strftime("comparison-%Y%m%dT%H%M%S.%fZ.json")
    with path.open("x", encoding="utf8") as stream:
        json.dump(report, stream, indent=2)
    print(path.name)
    print(json.dumps(overall))
    require(not regressed, "review P95 change above ten percent in " + ",".join(regressed))


if __name__ == "__main__":
    compare(*sys.argv[1:])
