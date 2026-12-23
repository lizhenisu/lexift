"""Feed real damaged derivatives of a controlled WGC clip to the full inspector."""
from datetime import datetime, timezone
import json
import re
import subprocess
import sys

import numpy as np

from verify import FLAGS, ROOT, inspect, require, stream

WIDTH, HEIGHT = 640, 360
FRAME = WIDTH * HEIGHT * 3 // 2


def ordinary(path):
    return not (path.is_symlink() or path.is_junction())


def transcode(path, raw):
    # One selected short video, no prompts, no overwrite, no user devices.
    require(0 < len(raw) <= FRAME * 90 and len(raw) % FRAME == 0, "raw frame budget")
    args = ["ffmpeg", "-v", "error", "-nostdin", "-n", "-f", "rawvideo",
            "-pixel_format", "yuv420p", "-video_size", "640x360", "-framerate", "30",
            "-i", "pipe:0", "-an", "-vf",
            "setparams=range=limited:color_primaries=bt709:color_trc=bt709:colorspace=bt709",
            "-c:v", "libx264", "-threads", "2",
            "-preset", "fast", "-profile:v", "high", "-crf", "12", "-bf", "0",
            "-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709",
            "-color_trc", "bt709", "-fps_mode", "passthrough", str(path)]
    result = subprocess.run(args, input=raw, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE,
                            creationflags=FLAGS, timeout=45)
    require(result.returncode == 0 and not result.stderr, "encode derivative")


def review(stamp):
    require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp), "run ID")
    source = ROOT / stamp
    item = source / "clips" / "clip-001.mp4"
    require(all(ordinary(p) for p in (ROOT.parent, ROOT, source, source / "clips", item,
                                        source / "native.log", source / "decode.jsonl")), "fixture link")
    log = (source / "native.log").read_text(encoding="utf8").splitlines()
    require(log[0] == "mode Matrix" and log[-1] == "passed release" and
            (source / "decode.jsonl").read_text(encoding="utf8").splitlines()[-1] == '{"passed": 80}',
            "first run the complete independent Matrix review")
    fields = next(line.split() for line in log if line.startswith("clip 1 "))
    require(fields[:8] == ["clip", "1", "96", "30", "Standard", "Silent", "640", "360"]
            and 45 <= int(fields[8]) <= 90 and item.is_file() and item.stat().st_size <= 32 * 1024 * 1024,
            "controlled input shape")
    folder = source / datetime.now(timezone.utc).strftime("file-negatives-%Y%m%dT%H%M%S.%fZ")
    folder.mkdir()
    print(folder.name)

    def grade(label, expected=None):
        path = item if label == "original" else folder / (label + ".mp4")
        try:
            inspect((path, fields, False))
        except AssertionError as error:
            observed = str(error)
        else:
            observed = None
        with (folder / "checks.jsonl").open("a", encoding="utf8") as out:
            out.write(json.dumps(dict(case=label, expected=expected, observed=observed)) + "\n")
        require(observed == expected, "unexpected verdict for " + label)

    grade("original")
    raw = bytearray()
    for block in stream(item, FRAME, 1, "-an", "-fps_mode", "passthrough",
                        "-pix_fmt", "yuv420p", "-f", "rawvideo"):
        require(len(raw)+len(block) <= 90*FRAME, "input frame budget")
        raw.extend(block)
    count = int(fields[8])
    require(len(raw) == count * FRAME, "short input")
    transcode(folder / "control.mp4", raw)
    grade("control")
    grade("missing", "probe")
    with item.open("rb") as source_file, (folder / "truncated.mp4").open("xb") as truncated:
        truncated.write(source_file.read(64))
    grade("truncated", "probe")
    transcode(folder / "count.mp4", raw[:-FRAME])
    grade("count", "cadence")
    for label, expected in [("color", "color or partial update"),
                            ("replay", "backward or skipped identity"),
                            ("slow", "dynamic updates")]:
        copy = raw.copy()
        view = np.frombuffer(copy, np.uint8).reshape(count, FRAME)
        if label == "color":
            view[count // 2, WIDTH*HEIGHT:] = 128
        elif label == "replay":
            view[8] = view[1]
        else:
            for i in range(1, count-1, 2):
                view[i] = view[i-1]
        transcode(folder / (label + ".mp4"), copy)
        grade(label, expected)
        del view, copy
    print("Original and re-encoded control accepted, six damaged inputs rejected at the expected stages")


if __name__ == "__main__":
    review(sys.argv[1])
