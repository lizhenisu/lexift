"""Match each input bracket with its own observed native encoder times."""
from fractions import Fraction
import json
import re
from statistics import median
import sys

from verify import ROOT, p95, require


def read(stamp):
    require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp), "run ID")
    folder = ROOT / "host" / stamp

    def load(filename):
        return json.loads((folder / filename).read_text(encoding="utf8"))

    setup = load("setup.json")
    require(setup.get("timing_matrix") and not setup["scene_proof"], "dedicated measurement mode")
    count = setup["cycles"]
    require(count in (4, 40) and load("result.json")["status"] == "passed", "native interactions")
    require(load("host-decode.json")["frames"] > 0 and load("lifetime-review.json")["cycles"] == count,
            "independent decode and retirement first")
    raw = (folder / "recording-timing.jsonl").read_text(encoding="utf8").splitlines()
    require(len(raw) == count, "timing row count")
    return folder, setup, align([json.loads(line) for line in raw], count, setup["dpi"])


def align(events, count, dpi):
    rows = []
    previous = 0
    for i, row in enumerate(events):
        g = 4*i//count
        fps = 30 if g < 2 else 60
        require(row["round"] == i+1 and row["dpi"] == dpi and row["fps"] == fps
                and row["standard"] == (g % 2 == 0) and row["system_sound"] == (i % 2 == 1),
                "matrix assignment")
        frequency = row["qpc_frequency"]
        require(frequency > 0, "counter frequency")

        def ts(name):
            return Fraction(10_000_000 * row[name], frequency)

        start, start_ack = ts("start_before"), ts("start_after")
        stop, stop_ack = ts("finish_before"), ts("finish_after")
        encoded, sealed = row["encoded_100ns"], row["sealed_100ns"]
        require(previous < start <= start_ack and start <= encoded < stop <= stop_ack and stop <= sealed,
                "stale or inverted timestamps")
        previous = sealed
        rows.append(dict(dpi=dpi, fps=fps, quality="standard" if row["standard"] else "high",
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


def review(stamps):
    require(len(stamps) in (1, 2), "one smoke or two physical screens")
    samples = [read(stamp) for stamp in stamps]
    folder, setup, _ = samples[0]
    rows = [row for _, _, groups in samples for row in groups]
    summary = summarize(rows)
    full = len(samples) == 2
    if full:
        require({s["dpi"] for _, s, _ in samples} == {96, 120} and
                all(s["sha256"] == setup["sha256"] and s["cycles"] == 40 for _, s, _ in samples),
                "matching build and 80-cycle coverage")
    grouped = {}
    for dpi in sorted({row["dpi"] for row in rows}):
        for fps in (30, 60):
            for quality in ("standard", "high"):
                data = [row for row in rows if (row["dpi"], row["fps"], row["quality"]) == (dpi, fps, quality)]
                grouped[f"{dpi}-{fps}-{quality}"] = summarize(data)
    result = dict(summary=summary, runs=stamps, group=grouped, complete_80=full, upper_bound=True)
    with (folder / ("timing-both.json" if full else "timing-one.json")).open("x", encoding="utf8") as output:
        json.dump(result, output, indent=2)
    print(json.dumps(summary))
    if full:
        require(summary["input_to_first"]["p95_ms"] <= 750, "first encoded P95")
        require(summary["input_to_sealed"]["p95_ms"] <= 2000, "stop to sealed P95")


if __name__ == "__main__":
    review(sys.argv[1:])
