"""Deliberately damage only in-memory fixture evidence to audit the checker."""
import json
import re
import subprocess
import sys
import numpy as np

from verify import FINAL, FLAGS, ROOT, changing, check_colors, require, video_stream


def rejected(action, name):
    try:
        action()
    except (AssertionError, ValueError):
        return name
    raise AssertionError("accepted invalid " + name)


def check(stamp):
    require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp), "run ID")
    folder = ROOT / stamp
    item = folder / "clips" / "clip-001.mp4"
    ids, _ = video_stream(item)
    changing(ids, len(ids), 30)
    checks = []
    checks.append(rejected(lambda: video_stream(folder / "clips" / "missing.mp4"), "missing"))
    checks.append(rejected(lambda: changing(ids, len(ids) + 1, 30), "count"))
    repeated = ids.copy()
    repeated[1:-1:2] = ids[:-2:2]
    checks.append(rejected(lambda: changing(repeated, len(ids), 30), "repeated"))
    checks.append(rejected(lambda: changing(ids[:2].tolist() + [FINAL], len(ids), 30), "lost"))
    paused = ids.copy()
    paused[1] = FINAL - 1
    checks.append(rejected(lambda: changing(paused, len(ids), 30), "pause"))
    wrong = ids.copy()
    wrong[1] = ids[2] + 5000
    checks.append(rejected(lambda: changing(wrong, len(ids), 30), "marker"))
    wrong_colors = np.array([[[0, 0, 255], [0, 255, 0], [255, 0, 0], [51, 85, 170]]])
    checks.append(rejected(lambda: check_colors(wrong_colors), "color"))
    # MP4 cannot be decoded fully from a truncated header.
    with item.open("rb") as src:
        result = subprocess.run(["ffmpeg", "-v", "error", "-xerror", "-i", "pipe:0",
                                 "-map", "0:v", "-f", "null", "-"], input=src.read(64),
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                timeout=30, creationflags=FLAGS)
    require(result.returncode != 0, "truncation accepted")
    checks.append("truncated")
    with (folder / "negative.json").open("x", encoding="utf8") as f:
        json.dump({"rejected": checks}, f)
    print("negative tests rejected", len(checks))


if __name__ == "__main__":
    check(sys.argv[1])
