"""Re-decode each controlled movie and check the 24 recording ink scenarios."""
import argparse
from contextlib import redirect_stdout
import io
from itertools import product
import json
import re

from check_result import checked
from effects import HOST, digest, verified_file
from verify import ROOT, require

VARIANTS = {
    ("Commit", False, False, False), ("Cancel", False, False, False),
    ("Commit", True, False, False), ("Cancel", True, False, False),
    ("Cancel", True, True, False), ("Commit", True, False, True),
}
CELLS = set(product(("zh", "en"), (96, 120), VARIANTS))


def inspect(stamp, sha):
    require(re.fullmatch(r"[0-9]{8}T[0-9]{6}\.[0-9]{7}Z", stamp), "run ID")
    folder = ROOT / "host" / stamp
    setup = json.loads(verified_file(folder / "setup.json", 32768).read_text(encoding="utf8"))
    variant = tuple(setup[k] for k in ("ink_probe", "finish_paused", "repeat_drawing", "reject_switch"))
    cell = (setup["language"], setup["dpi"], variant)
    profile = setup["profile"]
    require(cell in CELLS and all(type(v) is bool for v in variant[1:]) and
            re.fullmatch("[0-9a-f]{32}", profile) and setup["source"] == "guarded synthetic rear HWND" and
            setup["sha256"] == sha and setup.get("ink_affinity", 17) == 17 and setup["fps"] == 60 and
            setup["audio"] is False and setup["switch_proof"] is True, "wrong test scope")
    path = verified_file(folder / "drawing-paths.jsonl", 16384)
    points = [json.loads(row) for row in path.read_text(encoding="utf-8-sig").splitlines()]
    require([p["when"] for p in points] == ["before", "activated"] and
            all(p["dpi"] == cell[1] and p["tool"] == "drawing-keys" for p in points) and
            points[-1]["plane_focus"] is True, "missing gesture confirmation")
    src = verified_file(folder / "video.mp4", 64 * 1024 * 1024)
    before = digest(src)
    with redirect_stdout(io.StringIO()):
        result = HOST["review"](stamp, audit=True)
    require(before == digest(src) and result["frames"] == result["encoded_ink"]["decoded"] and
            result["ink"]["marker"] == result["last_encoded_id"] and result["dynamic_hz"] >= 54,
            "media changed or missing observations")
    return cell, profile, before, result


def summarize(rows):
    require(len(rows) == len(CELLS) and {r[0] for r in rows} == CELLS and
            all(len({r[i] for r in rows}) == len(rows) for i in (1, 2)), "missing or reused trial")
    results = [r[3] for r in rows]
    return dict(runs=len(rows), frames=sum(r["frames"] for r in results),
                min_hz=min(r["dynamic_hz"] for r in results),
                min_steps=min(r["encoded_ink"]["stroke_steps"] for r in results),
                maximum_stroke=max(r["encoded_ink"]["stroke_pixels"] for r in results),
                text_commits=sum(r["encoded_ink"]["text_frames"] > 0 for r in results),
                rejected=sum(r["ink"]["mode"] == "Rejected" for r in results),
                real_desktop=False, physical_pointer=False, real_audio=False)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--sha256", required=True)
    p.add_argument("runs", nargs=len(CELLS))
    args = p.parse_args()
    require(re.fullmatch("[0-9A-F]{64}", args.sha256) and len(set(args.runs)) == len(CELLS),
            "invalid trial set")
    print(json.dumps(summarize([inspect(stamp, args.sha256) for stamp in args.runs])))


if __name__ == "__main__":
    checked(main)
