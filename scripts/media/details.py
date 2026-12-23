"""Calibrate small moving 2 by 4 cells on original and re-encoded MP4s."""
from fractions import Fraction
import json
import re
import sys
import numpy as np

from verify import BASE, decode, probe, require


def review(stamp):
    require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp), "fixture ID")
    folder = BASE / stamp
    require((folder / "native.log").read_text(encoding="utf8").splitlines()[-1] == "passed release",
            "native completion")
    output = []
    for size in (16, 34):
        for fps in (30, 60):
            for quality in ("standard", "high"):
                for mode in ("source", "trim"):
                    start = int(mode == "trim")
                    sequence = np.arange(start, fps*3-start)
                    timestamp = sequence*200//fps
                    expected = 73808+timestamp+(timestamp >= 230)*316
                    name = f"{mode}-{size}-{fps}-{quality}.mp4"
                    src = folder / "media" / name
                    streams = probe(src, "-show_streams")["streams"]
                    v = streams[0]
                    require(len(streams) == 1 and v["codec_name"] == "h264" and v["profile"] == "High" and
                            v["width"] == v["height"] == size and int(v["nb_frames"]) == len(sequence) and
                            Fraction(v["avg_frame_rate"]) == fps and v["color_space"] == "bt709" and
                            v["color_range"] == "tv", "profile or cadence")
                    raw = decode(src, "-an", "-fps_mode", "passthrough", "-pix_fmt", "rgb24", "-f", "rawvideo")
                    frames = np.frombuffer(raw, np.uint8).reshape(len(sequence), size, size, 3)
                    cells = frames[:, 2:14, 2:14].reshape(-1, 3, 4, 6, 2, 3).mean(axis=(2, 4, 5))
                    values = cells.reshape(-1, 18)
                    contrast = np.min(np.abs(values-127.5), axis=1)
                    ids = (values > 127.5) @ (1 << np.arange(18))
                    output.append(dict(file=name, frames=len(sequence), bps=int(v["bit_rate"]),
                                       minimum_contrast=float(np.min(contrast)),
                                       weak=int(np.count_nonzero(contrast < 52)),
                                       wrong=int(np.count_nonzero(expected != ids))))
    summary = dict(products=len(output), frames=sum(row["frames"] for row in output),
                   minimum_contrast=min(row["minimum_contrast"] for row in output),
                   weak=sum(row["weak"] for row in output), wrong=sum(row["wrong"] for row in output))
    with (folder / "details.json").open("x", encoding="utf8") as out:
        json.dump(dict(summary=summary, output=output), out, indent=2)
    print(json.dumps(summary))
    require(summary["weak"] == summary["wrong"] == 0, "weak or wrong moving cell")


if __name__ == "__main__":
    review(sys.argv[1])
