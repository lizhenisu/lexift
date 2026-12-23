"""Real muted Windows preview decoder versus independent generated file PTS.

The sink acknowledges each decoded frame in this process. This measurement
does not include GPU presentation, a physical display or an audio device.
"""
import json
from pathlib import Path
import re
import sys

import numpy as np

from long import examine, pulse_times, require


def observe(rows, totals, duration_us, onset, uncertainty):
    require(rows.ndim == 2 and rows.shape == (totals, 6) and
            32400 <= totals <= 36000, "observed frame count")
    index, identity, pts, before, after, pulse = rows.T
    require(index[0] == 0 and index[-1] == 35999 and np.all(np.diff(index) > 0), "presentation order")
    require(np.array_equal(index % 1024, identity) and
            np.max(np.abs(pts-index*10_000_000/60)) <= 1, "actual decoded frame or PTS")
    require(np.all(after >= before) and np.all(before[1:] >= after[:-1]), "receipt clock")
    require(np.array_equal(pulse, ((index % 120) >= 60) & ((index % 120) < 72)), "visual pulse identity")
    rising = np.flatnonzero(np.diff(pulse) > 0)+1
    require(len(rising) == len(onset) == len(uncertainty) == 300, "complete pulse pairing")
    # The renderer clock starts after accepting the first frame. Use
    # both sides of each acknowledgement as an observation interval.
    earliest = (before[rising]-after[0])/1000
    latest = (after[rising]-before[0])/1000
    low, high = earliest - onset - uncertainty, latest - onset + uncertainty
    peak = float(np.max(np.maximum(np.abs(low), np.abs(high))))
    drift = float(max(abs(high[-1]-low[0]), abs(high[0]-low[-1])))
    elapsed_s = (duration_us-after[0])/1e6
    require(abs(elapsed_s - 600) <= .25 and totals/elapsed_s >= 54, "decoder clock or rate")
    timing_error = (before-before[0])/1000 - index*(1000/60)
    return dict(received=totals, dropped=36000-totals, hz=totals/elapsed_s,
                first_us=int(before[0]), elapsed_s=elapsed_s,
                largest_index_step=int(np.max(np.diff(index))), pairs=len(rising),
                first_ms=[float(low[0]), float(high[0])],
                last_ms=[float(low[-1]), float(high[-1])],
                peak_upper_ms=peak, drift_upper_ms=drift,
                absolute_frame_error_p95_ms=float(np.percentile(np.abs(timing_error), 95)),
                absolute_frame_error_max_ms=float(np.max(np.abs(timing_error))),
                measured_sink="muted decoder acknowledgement", physical_endpoints=False)


def verify(stamp):
    require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp), "time ID")
    folder = Path(__file__).resolve().parents[2] / "target" / "m15" / stamp
    log = (folder / "native.log").read_text(encoding="utf8").splitlines()
    match = re.fullmatch(r"passed preview count=(\d+) end=(\d+)", log[-2])
    require(match and log[-1] == "passed release", "retirement")
    totals, end_us = map(int, match.groups())
    source = folder / "media" / "long-source.mp4"
    require(not any((folder / "media" / "scratch").iterdir()), "retained private file")
    inputs = examine(source, False)
    onset, error, _, _ = pulse_times(source, 36000, False)
    samples = np.loadtxt(folder / "preview-clock.csv", dtype=np.int64, delimiter=",")
    result = observe(samples, totals, end_us, onset, error)
    with (folder / "clock.json").open("x", encoding="utf8") as report:
        json.dump(dict(source=inputs, acknowledgement=result), report, indent=2)
    print(json.dumps(result))
    require(result["peak_upper_ms"] <= 50 and result["drift_upper_ms"] <= 20, "software clock")


if __name__ == "__main__":
    verify(sys.argv[1])
