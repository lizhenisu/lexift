"""Compare the decoded canvas across two synthetic color-chart probe builds."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import sys

import numpy as np

from gif_review import gif_blocks, require
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "recorder"))
from verify import stream


def signature(stamp):
    require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp), "run ID")
    root = Path(__file__).resolve().parents[2] / "target" / "m15" / stamp
    report = json.loads((root / "palette.json").read_text(encoding="utf8"))
    require(report["gif_frames"] == 63 and report["source_frames"] == 126, "chart fixture")
    path = root / "media" / "chart.gif"
    require(path.stat().st_size <= 64*1024*1024, "unexpected size")
    delays = gif_blocks(path.read_bytes())
    require(len(delays) == 63 and sum(delays) == 420, "unexpected timing")
    digest = hashlib.sha256()
    count = 0
    for block in stream(path, 960*540*4, 1, "-map", "0:v:0", "-an",
                        "-fps_mode", "passthrough", "-pix_fmt", "rgba", "-f", "rawvideo"):
        pixels = np.frombuffer(block, np.uint8)
        require(np.all(pixels[3::4] == 255), "unexpected visible transparency")
        digest.update(block)
        count += 1
    require(count == len(delays), "unexpected decoded frame count")
    return root, delays, digest.hexdigest(), path.stat().st_size


def compare(before, after, audit=False):
    _, old_delays, old_digest, old_size = signature(before)
    root, delays, digest, size = signature(after)
    require(delays == old_delays and digest == old_digest, "rendered canvas changed")
    result = dict(before=before, after=after, rgba_sha256=digest, frames=len(delays),
                  bytes_before=old_size, bytes_after=size)
    evidence = root / "palette-comparison.json"
    if audit:
        require(json.loads(evidence.read_text(encoding="utf8")) == result, "comparison mismatch")
    else:
        with evidence.open("x", encoding="utf8") as output:
            json.dump(result, output)
    print(json.dumps(result))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before")
    parser.add_argument("after")
    parser.add_argument("--audit", action="store_true", help="recheck existing comparison, read-only")
    compare(**vars(parser.parse_args()))
