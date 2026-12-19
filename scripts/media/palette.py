"""Bounded, independent 1440p MP4 to 960x540 GIF verification."""
import json
from fractions import Fraction
from pathlib import Path
import re
import sys

import numpy as np

from gif_review import gif_blocks
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "recorder"))
from verify import probe, require, stream


def inspect(path, gif):
    count = 63 if gif else 126
    fps = 15 if gif else 30
    tracks = probe(path, "-show_streams")["streams"]
    require(len(tracks) == 1, "unexpected sound")
    v = tracks[0]
    require(v["codec_name"] == ("gif" if gif else "h264"), "wrong codec")
    require((v["width"], v["height"]) == ((960, 540) if gif else (2560, 1440)), "scaled extent")
    require(int(v["nb_frames"]) == count, "container count")
    if gif:
        require(path.stat().st_size <= 64*1024*1024, "oversized chart")
        timing = gif_blocks(path.read_bytes())
        ticks = [(i*100 + 7)//15 for i in range(64)]
        require(timing == np.diff(ticks).tolist() and sum(timing) == 420, "GIF duration")
    else:
        require(v["profile"] == "High" and v["color_range"] == "tv" and
                v["color_space"] == "bt709" and v["pix_fmt"] == "yuv420p", "source color")
    frames = probe(path, "-select_streams", "v:0", "-show_frames",
                   "-show_entries", "frame=pts")["frames"]
    base = Fraction(v["time_base"])
    require(len(frames) == count, "decoded count")
    for i, row in enumerate(frames):
        require(abs(row["pts"]*base - Fraction(i, fps)) <= base, "frame timestamp")
    filters = [] if gif else ["-vf", "scale=960:540:flags=area"]
    for block in stream(path, 960*540*3, 1, "-map", "0:v:0", "-an", *filters,
                        "-fps_mode", "passthrough", "-pix_fmt", "rgb24", "-f", "rawvideo"):
        yield np.frombuffer(block, np.uint8).reshape(540, 960, 3)


def identity(image, expected):
    bits = image[34, 42 + np.arange(8)*48, 0]
    require(np.all((bits < 30) | (bits > 220)), "marker quality")
    number = (bits > 128) @ (1 << np.arange(8))
    require(number == expected, "marker index")
    colors = image[384, [120, 360, 600, 840]].astype(int)
    reference = np.array([[255, 0, 0], [0, 255, 0], [0, 0, 255], [105, 105, 105]])
    require(np.max(abs(colors-reference)) <= 18, "color swatches")
    bar = np.flatnonzero(np.all(image[486] > 210, axis=1))
    center = (16 + (expected * 58) % (2560 - 112) + 40) * 3/8
    require(28 <= len(bar) <= 32 and abs(np.mean(bar)+.5-center) <= 2, "motion bar")


def ramp(image):
    # Average whole spatial dither cells. Checking individual pixels alone
    # rewards hard quantization boundaries at the expense of a smooth ramp.
    x = image[96:184].mean(axis=(0, 2))
    return x.reshape(-1, 4).mean(axis=1)


def review(stamp):
    require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp), "run ID")
    folder = Path(__file__).resolve().parents[2] / "target" / "m15" / stamp
    lines = (folder / "native.log").read_text(encoding="utf8").splitlines()
    require(lines[-2:] == ["passed palette source=126 samples=60 frames=63", "passed release"],
            "incomplete source")
    root = folder / "media"
    require(not any((root / "scratch").iterdir()), "leased scratch file")
    source = iter(inspect(root / "chart.mp4", False))
    result = iter(inspect(root / "chart.gif", True))
    previous = None
    gray_error = []
    rgb_error = []
    shimmer = []
    ramp_error = []
    ramp_steps = []
    ramp_levels = []
    current = 0
    for ix in range(126):
        frame = next(source)
        identity(frame, ix)
        if (ix % 2 or ix == 124) and ix != 125:
            continue
        gif = next(result)
        identity(gif, ix)
        current += 1
        diff = np.abs(frame.astype(np.int16) - gif)
        gray_error.append(float(np.mean(diff[80:190])))
        rgb_error.append(float(np.mean(diff[220:320])))
        luma = ramp(gif)
        ramp_error.append(float(np.mean(np.abs(luma - ramp(frame)))))
        ramp_steps.append(float(np.max(np.abs(np.diff(luma)))))
        ramp_levels.append(len(np.unique(np.rint(luma))))
        if previous is not None:
            delta = gif[80:320].astype(np.int16) - previous
            shimmer.append(float(np.mean(np.abs(delta))))
        previous = gif[80:320].copy()
    require(next(source, None) is None and next(result, None) is None and current == 63,
            "extra display frames")
    report = dict(source_frames=126, gif_frames=63, palette_samples=60,
                  max_gray_mae=max(gray_error), max_color_mae=max(rgb_error),
                  max_temporal_mae=max(shimmer), max_ramp_mae=max(ramp_error),
                  largest_ramp_step=max(ramp_steps), min_ramp_levels=min(ramp_levels))
    with (folder / "palette.json").open("x", encoding="utf8") as output:
        json.dump(report, output)
    print(json.dumps(report))
    require(report["max_gray_mae"] <= 8 and report["max_color_mae"] <= 14, "gradient error")
    require(report["max_temporal_mae"] <= 3, "static area drift")
    require(report["max_ramp_mae"] <= 1.8 and report["largest_ramp_step"] <= 6 and
            report["min_ramp_levels"] >= 135, "visible grayscale banding")


if __name__ == "__main__":
    review(sys.argv[1])
