"""Independently check source markers and report paired decoder timings."""
import json
import re
from statistics import median
import sys

import numpy as np

from verify import BASE, decode, probe, require


def timeline(stamp):
    require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp), "invalid run")
    folder = BASE / stamp
    native = (folder / "native.log").read_text(encoding="utf8").splitlines()
    require(native[-1] == "passed release", "native run did not finish")
    last = (folder / "decode.jsonl").read_text(encoding="utf8").splitlines()[-1]
    long = "passed long=2" in native
    result = json.loads(last)
    if long:
        require(result["passed"] == 2 and len(result["gain"]) == 2, "long verification incomplete")
    else:
        require(result == {"passed": 21, "exact_copies": 2}, "product verification incomplete")
    report = {}
    for fps in ((60,) if long else (30, 60)):
        length = 36_000 if long else fps * 2
        source = folder / "media" / ("long-source.mp4" if long else f"source-{fps}.mp4")
        rows = probe(source, "-select_streams", "v:0", "-show_frames", "-show_entries",
                     "frame=pts_time")["frames"]
        require(len(rows) == length, "wrong frame count")
        indices = np.arange(12) * (length - 1) // 11
        select = "+".join(f"eq(n,{index})" for index in indices)
        # Keep only the 10-bit calibration marks for these twelve samples.
        data = decode(source, "-map", "0:v:0", "-an", "-vf", f"select='{select}',crop=160:32:64:48",
                      "-fps_mode", "passthrough", "-pix_fmt", "gray", "-f", "rawvideo")
        samples = np.frombuffer(data, np.uint8).reshape((12, 32, 160))
        bits = samples[:, 16, 8::16]
        require(np.all((bits < 40) | (bits > 212)), "unclear thumbnail marker")
        decoded = (bits > 127) @ (1 << np.arange(10))
        require(np.array_equal(decoded, indices % 1024), "timeline frame identity")
        for idx in indices:
            require(abs(float(rows[idx]["pts_time"])-idx/fps) <= 0.001, "thumbnail PTS")
        pattern = re.compile(rf"passed timeline fps={fps} round=(\d+) reopened_us=(\d+) reused_us=(\d+)")
        pairs = [tuple(map(int, m.groups())) for line in native if (m := pattern.fullmatch(line))]
        require([number for number, _, _ in pairs] == list(range(1, 11)), "missing benchmark pair")
        require(all(min(a, b) > 0 for _, a, b in pairs), "clock resolution")
        require(native.count(f"passed timeline cancellation fps={fps}") == 1, "cancellation")
        require(native.count(f"passed timeline paused fps={fps}") == 1, "paused player coverage")
        report[fps] = dict(source_indices=indices.tolist(), pairs=len(pairs), paused=True,
                           reopened_median_us=median(a for _, a, _ in pairs),
                           reused_median_us=median(b for _, _, b in pairs),
                           improved=sum(a > b for _, a, b in pairs),
                           cancellation=True)
    with (folder / "timeline.json").open("x", encoding="utf8") as output:
        json.dump(report, output, indent=2)
    print(json.dumps(report))


if __name__ == "__main__":
    timeline(sys.argv[1])
