"""Verify the 60-second GIF policy and actual odd-width rasters independently."""
import json
import math
from fractions import Fraction
from pathlib import Path
import re
import sys

import numpy as np

from gif_review import gif_blocks
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "recorder"))
from verify import probe, require, stream


def verify(path, ids, size, elapsed):
    gif = path.suffix == ".gif"
    portrait = path.name == "portrait.mp4"
    w, h = size
    tracks = probe(path, "-show_streams")["streams"]
    require(len(tracks) == 1, "unexpected audio")
    video = tracks[0]
    require((video["width"], video["height"]) == size, "output dimensions")
    require(video["codec_name"] == ("gif" if gif else "h264"), "video format")
    require(int(video["nb_frames"]) == len(ids), "container frames")
    if gif:
        require(path.stat().st_size <= 64*1024*1024, "unexpected GIF size")
        delays = gif_blocks(path.read_bytes())
        ticks = math.floor(elapsed * 100 + Fraction(1, 2))
        points = [min((i*100+7)//15, ticks-2) for i in range(len(ids))] + [ticks]
        require(delays == np.diff(points).tolist() and min(delays) >= 2, "GIF frame boundaries")
    else:
        require(video["profile"] == "High" and video["color_space"] == "bt709"
                and video["color_range"] == "tv", "source format")
    clock = Fraction(video["time_base"])
    rows = probe(path, "-select_streams", "v:0", "-show_frames", "-show_entries", "frame=pts")["frames"]
    require(len(rows) == len(ids), "partial frame decode")
    fps = 15 if gif else 30
    for ix, row in enumerate(rows):
        require(abs(row["pts"]*clock-Fraction(ix, fps)) <= clock, "presentation time")
    xs = 8 + np.arange(12)*16
    y = 16
    if path.name == "odd.gif":
        xs = np.rint(xs*w/804).astype(int)
        y = round(16*h/1080)
    cursor = 0
    for block in stream(path, w*h*3, 16 if w < 800 else 1, "-map", "0:v:0", "-an",
                        "-fps_mode", "passthrough", "-pix_fmt", "rgb24", "-f", "rawvideo"):
        images = np.frombuffer(block, np.uint8).reshape(-1, h, w, 3)
        bits = images[:, y, xs, 0]
        require(np.all((bits < 36) | (bits > 220)), "ambiguous source code")
        numbers = (bits > 127) @ (1 << np.arange(12))
        require(numbers.tolist() == ids[cursor:cursor+len(numbers)], "wrong selected frame")
        column = 796 if portrait else w-1
        edge = images[:, h//2, column, :]
        require(np.max(edge[:, :2]) < 36 and np.min(edge[:, 2]) > 215, "red contamination")
        if portrait:
            outside = images[:, h//2, 816, :]
            require(np.min(outside[:, 0]) > 215 and np.max(outside[:, 2]) < 36, "missing guard color")
        cursor += len(numbers)
    require(cursor == len(ids), "partial pixel decode")
    result = dict(name=path.name, frames=cursor, size=size, first=ids[0], last=ids[-1])
    if gif:
        result.update(duration_cs=sum(delays), last_delay_cs=delays[-1])
    return result


def review(stamp):
    require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp), "run ID")
    root = Path(__file__).resolve().parents[2] / "target" / "m15" / stamp
    log = (root / "native.log").read_text(encoding="utf8").splitlines()
    require(log[-2:] == ["passed limits rejected=3 accepted=6 odd=1", "passed release"], "probe did not complete")
    media = root / "media"
    require(not any((media/"scratch").iterdir()) and len(list(media.iterdir())) == 10, "output leak")
    report = [verify(media/"source.mp4", list(range(3601)), (192, 96), Fraction(3601, 30))]
    for label, speed in (("normal", 1), ("faster", Fraction(3, 2)), ("double", 2)):
        require(not (media/f"rejected-{label}.gif").exists(), "overlong GIF published")
        for suffix, excess in (("exact", 0), ("short", 1)):
            length = int(1800*speed)-excess
            duration = Fraction(length, 30)/speed
            ids = [1+math.floor(i*2*speed) for i in range(math.ceil(duration*15))]
            ids[-1] = length
            report.append(verify(media/f"{label}-{suffix}.gif", ids, (192, 96), duration))
    report.append(verify(media/"portrait.mp4", list(range(11)), (832, 1080), Fraction(11, 30)))
    report.append(verify(media/"odd.gif", [0, 2, 4, 6, 8, 10], (715, 960), Fraction(11, 30)))
    with (root / "limits.json").open("x", encoding="utf8") as output:
        json.dump(report, output)
    print(json.dumps(dict(decoded=len(report), frames=sum(x["frames"] for x in report),
                          durations=[x["duration_cs"] for x in report if "duration_cs" in x])))


if __name__ == "__main__":
    review(sys.argv[1])
