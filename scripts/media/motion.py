"""Read every real frame from a dense generated 1440p60 source and its edit."""
from fractions import Fraction
import json
from pathlib import Path
import re
import statistics
import sys

import numpy as np

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts" / "recorder"))
from verify import probe, require, stream


def frames(path, first, count, size, origin, fps=60, speed=1):
    tracks = probe(path, "-show_streams")["streams"]
    require(len(tracks) == 1, "silent source and edit")
    v = tracks[0]
    require((v["width"], v["height"]) == size and v["profile"] == "High" and
            v["codec_name"] == "h264" and v["pix_fmt"] == "yuv420p" and
            int(v["nb_frames"]) == count and Fraction(v["avg_frame_rate"]) == fps, "video format")
    items = probe(path, "-show_frames", "-show_entries",
                  "frame=pts,color_range,color_space,color_primaries,color_transfer")["frames"]
    tb = Fraction(v["time_base"])
    require(len(items) == count, "recorded frame count")
    for i, item in enumerate(items):
        require(abs(item["pts"]*tb - Fraction(i, fps)) <= tb, "frame time")
        require(item["color_range"] == "tv" and
                all(item[key] == "bt709" for key in ("color_space", "color_primaries", "color_transfer")),
                "video colors")

    # Retain only small sample grids. Both areas refer to the same original
    # pixels despite the cut's offset and the second compression pass.
    samples = []
    for i, data in enumerate(stream(path, 1024*352, 1, "-map", "0:v", "-vf", f"crop=1024:352:{origin}",
                                    "-an", "-fps_mode", "passthrough", "-pix_fmt", "gray", "-f", "rawvideo")):
        image = np.frombuffer(data, np.uint8).reshape(352, 1024)
        row = image[32, 48+128*np.arange(8)]
        expected = first + i * speed + (speed-1 if i == count-1 else 0)
        require(np.all((row < 55) | (row > 200)) and
                (row > 127) @ (1 << np.arange(8)) == expected, "pixel identity")
        samples.append(image[100::8, 4::8].astype(np.int16))
    require(len(samples) == count, "decoded frame count")
    values = np.stack(samples)
    require(np.min(np.abs(np.diff(values, axis=0)).mean(axis=(1, 2))) > 10, "static motion area")
    return values


def review_matrix(folder, log):
    groups = [f"{quality}-{fps}" for quality in ("high", "standard") for fps in (30, 60)]
    require(log == ["passed group " + group for group in groups] + ["passed release"], "motion export sets")
    media = folder / "media"
    require({p.name for p in media.iterdir()} == set(groups), "motion groups")
    result = []
    for group in groups:
        current = media / group
        names = {"motion.mp4", "motion-cut.mp4", "motion-fast.mp4", "scratch"}
        require({p.name for p in current.iterdir()} == names and not any((current / "scratch").iterdir()),
                "motion scratch leak")
        fps = int(group.split("-")[1])
        original = frames(current / "motion.mp4", 0, 126, (2560, 1440), "64:64", fps)
        for speed, name in ((1, "cut"), (2, "fast")):
            path = current / f"motion-{name}.mp4"
            cut = frames(path, 7, 112//speed, (1920, 1080), "32:48", fps, speed)
            expected = list(range(7, 119, speed))
            expected[-1] = 118
            error = float(np.max(np.abs(original[expected]-cut).mean(axis=(1, 2))))
            require(error < 10, f"decoded crop differs from source in {group} at {speed}x")
            result.append(dict(group=group, speed=speed, frames=len(cut), max_luma_mae=error,
                               bytes=path.stat().st_size))
    report = dict(decoded=len(groups)+len(result), frames=126*len(groups)+sum(i["frames"] for i in result),
                  max_luma_mae=max(i["max_luma_mae"] for i in result))
    with (folder / "motion-matrix.json").open("x", encoding="utf8") as output:
        json.dump(dict(summary=report, outputs=result), output)
    print(json.dumps(report))


def review(stamp, matrix=False):
    require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp), "run ID")
    folder = ROOT / "target" / "m15" / stamp
    log = (folder / "native.log").read_text(encoding="utf8").splitlines()
    if matrix:
        return review_matrix(folder, log)
    head = re.fullmatch(r"passed motion count=(\d+) first=(\d+) elapsed=(\d+) gap=(\d+)", log[0])
    require(head and log[-1] == "passed release", "native playback or retirement failed")
    count, first, elapsed, gap = map(int, head.groups())
    require(114 <= count <= 126 and 2_050_000 <= elapsed <= 2_250_000 and
            count*1_000_000 / elapsed >= 54 and 1 <= gap <= 4, "decoder presentation cadence")
    seeks = [re.fullmatch(r"passed seek index=(\d+) us=(\d+)", line) for line in log[1:-1]]
    require(all(seeks) and [int(s[1]) for s in seeks] ==
            [76, 39, 1, 95, 121, 105, 75, 2, 19, 17, 90, 38, 63, 79, 4, 25], "seek order")
    micros = [int(s[2]) for s in seeks]
    media = folder / "media"
    require({f.name for f in media.iterdir()} == {"motion.mp4", "motion-cut.mp4", "scratch"} and
            not any((media / "scratch").iterdir()), "temporary files retained")
    original = frames(media / "motion.mp4", 0, 126, (2560, 1440), "64:64")
    cut = frames(media / "motion-cut.mp4", 7, 112, (1920, 1080), "32:48")
    error = float(np.max(np.abs(original[7:119]-cut).mean(axis=(1, 2))))
    require(error < 10, "decoded crop differs from source")
    result = dict(source_frames=126, edited_frames=112, max_luma_mae=error, presented=count,
                  preview_hz=count*1_000_000 / elapsed, first_us=first, max_gap=gap, seeks=len(micros),
                  seek_median_us=statistics.median(micros), seek_p95_us=max(micros))
    with (folder / "motion.json").open("x", encoding="utf8") as output:
        json.dump(result, output)
    print(json.dumps(result))


if __name__ == "__main__":
    review(sys.argv[1], "--matrix" in sys.argv[2:])
