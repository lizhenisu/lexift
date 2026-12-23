"""Inspect numeric WGC observations or one generated MP4 at the same 200 points.

Diagnostics never convert a rejected movie into a passed recording. They retain
the original thresholds and separately compare the same rows to prior chart IDs.
"""
import json
import re
import sys

import numpy as np

from check_result import checked
from verify import ROOT, changing, field_levels, require, stream, video_stream


def rows(ids, sums):
    require(sums.shape == (len(ids), 200) and 1 < len(ids) <= 37000 and
            np.all((ids >= 0) & (ids < 1 << 18)) and np.max(sums) <= 3060, "invalid observations")
    levels = np.rint((sums.astype(np.float32)/12-38)/60).astype(np.int16)
    movement = np.count_nonzero(np.diff(levels, axis=0))/((len(ids)-1)*200)
    means, wrong, reference = [], [], []
    for i in range(0, len(ids), 120):
        points = sums[i:i+120]/12
        delta = abs(points-field_levels(ids[i:i+120]))
        means.extend(delta.mean(axis=1).tolist())
        wrong.extend((delta >= 30).sum(axis=1).tolist())
        reference.extend(delta.reshape(-1, 10, 20).mean(axis=2).tolist())
    failed = np.flatnonzero((np.asarray(means) > 10) | (np.asarray(wrong) > 10))
    peak = int(np.argmax(means))
    result = dict(count=len(ids), changing_fraction=movement, max_mean_error=max(means), worst_frame=peak,
                  wrong_cells_max=max(wrong), failed_frames=len(failed),
                  within_thresholds=bool(not len(failed) and movement >= .65))
    fields = []
    for begin in range(0, len(failed), 120):
        batch = failed[begin:begin+120]
        actual = sums[batch].reshape(-1, 10, 20)/12
        scores = []
        for lag in range(9):
            ideal = field_levels((ids[batch]-lag) % (1 << 18)).reshape(-1, 10, 20)
            scores.append(abs(actual-ideal).mean(axis=2))
        scores = np.stack(scores, axis=1)
        # Prefer the current ID for exact ties over all 20 cells.
        lags, residual = scores.argmin(axis=1), scores.min(axis=1)
        for i, frame in enumerate(batch.tolist()):
            fields.append(dict(index=frame, identity=int(ids[frame]),
                               previous=int(ids[frame-1]) if frame else None,
                               mean=means[frame], wrong=wrong[frame], rows=reference[frame],
                               lag=lags[i].tolist(), residual=residual[i].tolist()))
    if fields:
        stale = [r for r in fields if r["lag"][-1] and r["residual"][-1] <= 10]
        result.update(previous_last_row=len(stale),
                      other_than_prior=sum(r["previous"] is not None and
                                           (r["identity"]-r["lag"][-1]) % (1 << 18) != r["previous"]
                                           for r in stale),
                      lag_counts=[sum(r["lag"][-1] == lag for r in stale) for lag in range(1, 9)],
                      before=np.mean([r["rows"] for r in fields], axis=0).tolist(),
                      after=np.mean([r["residual"] for r in fields], axis=0).tolist())
    return result, fields


def capture(log):
    header = log[1].split()
    require(len(header) == 3 and header[0] == "samples" and int(header[2]) > 0, "missing readback")
    require(60 <= int(header[1]) == len(log)-3 <= 8192, "incomplete or unbounded raw observations")
    stamps, ids, values = [], [], []
    for line in log[2:-1]:
        matched = re.fullmatch(r"raw ([0-9]{1,19}) ([0-9]{1,6}) ([0-9A-F]{600})", line)
        require(matched, "unexpected raw record")
        time, identity, record = matched.groups()
        stamps.append(int(time))
        ids.append(int(identity))
        values.append([int(record[i:i+3], 16) for i in range(0, 600, 3)])
    require(stamps[0] > 0 and min(np.diff(stamps)) >= 0, "invalid capture clock")
    seconds = (stamps[-1]-stamps[0])/10_000_000
    require(10 <= seconds < 14, "missing raw time")
    ids = np.asarray(ids, dtype=np.int64)
    steps = np.diff(ids) % (1 << 18)
    require(int(max(steps)) <= 800, "nonmonotonic QPC markers")
    return ids, np.asarray(values, dtype=np.uint16), np.count_nonzero(steps)/seconds


def movie(folder, log):
    lines = [s.split() for s in log if s.startswith("clip ")]
    require((log[0] == "mode Long" and len(lines) == 1) or
            (log[0] == "mode Smoke" and len(lines) == 2), "one full-sized movie required")
    item = lines[-1]
    require(item[2:8] == ["120", "60", "High", "Mixed", "1920", "1080"] and
            1 < int(item[8]) <= 37000, "unexpected generated movie")
    path = folder / "clips" / f"clip-{len(lines):03}.mp4"
    require(not path.is_symlink() and not path.parent.is_junction(), "linked clip")
    ids, _ = video_stream(path)
    require(len(ids) == int(item[8]), "reference count")
    return ids, centers(path, len(ids)), changing(ids, len(ids), 60)


def centers(path, expected):
    require(1 < expected <= 37000, "center budget")
    values, read = [], 0
    for raw in stream(path, 120*100*3, 24, "-map", "0:v:0", "-an",
                      "-vf", "crop=1920:800:0:224,scale=120:100:flags=neighbor",
                      "-fps_mode", "passthrough", "-pix_fmt", "rgb24", "-f", "rawvideo"):
        pixels = np.frombuffer(raw, np.uint8).reshape(-1, 10, 10, 20, 6, 3)
        read += len(pixels)
        require(read <= expected, "extra center samples")
        values.append(pixels[:, :, 4:6, :, 2:4].sum(axis=(2, 4, 5), dtype=np.uint16).reshape(-1, 200))
    require(read == expected, "missing center samples")
    return np.vstack(values)


def main(stamp):
    require(re.fullmatch(r"[0-9]{8}T[0-9]{6}\.[0-9]{7}Z", stamp), "run ID")
    folder = ROOT / stamp
    require(all(not p.is_symlink() and not p.is_junction()
                for p in (ROOT.parent, ROOT, folder, folder/"native.log")), "fixture link")
    require((folder/"dense.txt").read_text() == "v1", "full field required")
    log = (folder/"native.log").read_text(encoding="utf8").splitlines()
    require(log and log[-1] == "passed release", "native run failed")
    direct = log[0] == "mode Raw"
    ids, sums, rate = capture(log) if direct else movie(folder, log)
    info, fields = rows(ids, sums)
    info.update(direct=direct, updates_hz=rate, flip=(folder/"flip.txt").exists())
    with (folder/"row-diagnostics.jsonl").open("x", encoding="utf8") as out:
        for item in [*fields, info]:
            out.write(json.dumps(item)+"\n")
    print(json.dumps(info))
    require(rate >= (60 if direct else 54), "insufficient source movement")
    require(info["within_thresholds"], "moving background inconsistency")


if __name__ == "__main__":
    checked(main, sys.argv[1] if len(sys.argv) == 2 else "")
