"""Reconstruct an entirely synthetic five-second section without a screen.

From the original moving-card test at frames 14340..14640 we retain only
its 299 increments in units of 5 ms. They preserve the two flashes, GOP
position and the duplicate marker immediately after the worst picture.
"""
from datetime import datetime, timezone
from fractions import Fraction
import hashlib
import json
import os
import re
import subprocess
import sys

import numpy as np

from check_result import checked
from raw import centers, rows
from verify import FLAGS, ROOT, audio_stream, probe, require, video_stream

INCREMENTS = (
    "3253414363414432423634342514247125243434152524523414362344523412525252541434"
    "2372254232522472432524332256160534234343360534234154363232525054452325241443"
    "4622361423506712543232525423632252525342324327324434251427161416224435252342"
    "43254345124354233425423425232453542242524523425252505616142343423721634"
)
STEPS = bytes(int(v) for v in INCREMENTS)


def expected():
    require(len(STEPS) == 299 and max(STEPS) <= 7, "synthetic timing")
    ids = 182638 + np.cumsum([0, *STEPS])
    require(ids[162:165].tolist() == [183176, 183181, 183181] and ids[-1] == 183636,
            "unexpected marker sequence")
    return ids


def inspect(path, stale):
    require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= 32*1024**2,
            "synthetic product")
    tracks = probe(path, "-show_streams")["streams"]
    video, audio = (next(t for t in tracks if t["codec_type"] == name) for name in ("video", "audio"))
    require(len(tracks) == 2 and audio["codec_name"] == "aac" and audio["channels"] == 2 and
            audio["profile"] == "LC" and audio["sample_rate"] == "48000", "synthetic audio format")
    require(video["width"] == 1920 and video["height"] == 1080 and video["profile"] == "High" and
            video["codec_name"] == "h264" and video["pix_fmt"] == "yuv420p" and
            Fraction(video["avg_frame_rate"]) == 60 and Fraction(video["duration"]) == 5, "video format")
    frames = probe(path, "-select_streams", "v:0", "-show_frames", "-show_entries",
                   "frame=pts,key_frame,color_space,color_range,color_transfer,color_primaries")["frames"]
    scale = Fraction(video["time_base"])
    require(len(frames) == 300 and all(abs(f["pts"]*scale - Fraction(i, 60)) <= scale
                                       for i, f in enumerate(frames)), "replay cadence")
    require(all(f["color_range"] == "tv" and f["color_space"] == f["color_transfer"] ==
                f["color_primaries"] == "bt709" for f in frames), "replay color")
    keys = [i for i, f in enumerate(frames) if f["key_frame"]]
    require(keys == list(range(0, 300, 60)), "keyframes differ from original experiment")
    ids, flashes = video_stream(path)
    require(np.array_equal(ids, expected()), "replay markers")
    require(np.flatnonzero(flashes).tolist() == [*range(69, 79), *range(188, 199)], "replay flashes")
    _, count = audio_stream(path, "Mixed", 300, 60)
    report, details = rows(ids, centers(path, 300))
    with path.open("rb") as stream:
        sha = hashlib.file_digest(stream, "sha256").hexdigest().upper()
    report.update(sha256=sha, pcm=count, keys=keys, bitrate=int(video["bit_rate"]), split=stale,
                  first_issue=details[0] if details else None)
    return report


def assess(report):
    if report["split"]:
        first = report["first_issue"]
        require(not report["within_thresholds"] and report["failed_frames"] == 1 and
                first["index"] == 163 and first["identity"] == 183181 and
                first["previous"] == 183176 and first["lag"] == [0]*7 + [1]*3 and
                max(first["residual"]) <= 10 and first["wrong"] == 47, "missing controlled tear or spillover")
    else:
        require(report["within_thresholds"] and not report["failed_frames"] and
                not report["wrong_cells_max"], "corruption without a split source")


def main(digest):
    require(re.fullmatch("[A-F0-9]{64}", digest), "observer digest")
    exe = ROOT / "bin" / f"rows-{digest[:12]}.exe"
    require(all(not entry.is_symlink() and not entry.is_junction()
                for entry in (ROOT.parent, ROOT, exe.parent, exe)), "linked path")
    with exe.open("rb") as stream:
        require(hashlib.file_digest(stream, "sha256").hexdigest().upper() == digest, "different probe")
    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S.%f0Z")
    folder = ROOT / stamp
    folder.mkdir()
    print(stamp, flush=True)
    expected()
    run = subprocess.run([str(exe), stamp], input=STEPS, cwd=ROOT.parents[1],
                         env={**os.environ, "LEXIFT_RECORDING_FIXTURE": "controlled"}, creationflags=FLAGS,
                         stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=150)
    with (folder/"replay.jsonl").open("x", encoding="utf8") as log:
        print(json.dumps(dict(sha256=digest, status=run.returncode)), file=log, flush=True)
        require(not run.returncode and not run.stderr and
                run.stdout.splitlines() == [b"ready whole.mp4", b"ready stale.mp4"], "Windows encoder failed")
        reports = []
        for label in ("whole", "stale"):
            report = inspect(folder/(label+".mp4"), label == "stale")
            print(json.dumps(report), file=log, flush=True)
            print(label, report["failed_frames"], report["max_mean_error"], report["wrong_cells_max"])
            reports.append(report)
        for report in reports:
            assess(report)
        print('{"verified":2}', file=log)


if __name__ == "__main__":
    checked(main, sys.argv[1] if len(sys.argv) == 2 else "")
