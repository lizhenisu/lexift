"""Check the complete set of receipts after the temporary movies were discarded."""
import argparse
from itertools import product
import json
from math import isfinite
import re

from effects import HERE, check_paths, check_setup, digest, verified_file
from verify import ROOT, require

CELLS = set(product(("zh", "en"), (96, 120), (30, 60), (False, True)))


def inspect(stamp, sha, card):
    require(re.fullmatch(r"[0-9]{8}T[0-9]{6}\.[0-9]{7}Z", stamp), "invalid run id")
    folder = ROOT / "host" / stamp

    def read(name, lines=False):
        file = verified_file(folder / (name + (".jsonl" if lines else ".json")), 32768)
        data = file.read_text(encoding="utf-8-sig")
        return [json.loads(row) for row in data.splitlines()] if lines else json.loads(data)

    require(not any(p.suffix.lower() not in {".jsonl", ".json"} or p.is_symlink() or
                    not p.is_file() for p in folder.iterdir()), "unexpected output")
    setup, result = read("setup"), read("result")
    profile = setup["profile"]
    require(re.fullmatch("[0-9a-f]{32}", profile), "bad test profile")
    check_setup(setup, read("effect-layers", True), read("review", True), profile, sha)
    check_paths(read("drawing-paths", True), setup["dpi"])
    require(result["status"] == "passed" and result["decoded"] is True and
            result["scope"] == "dynamic recording ink" and result["source"] == setup["source"] and
            result["record_keys_released"] == 2 and result["host_keys_released"] > 0 and
            len(set(result["released_keys"])) == result["host_keys_released"] and
            all(result[key] is False for key in ("system_clipboard", "audio", "video_published")),
            "incomplete retirement")
    cell = (setup["language"], setup["dpi"], setup["fps"], setup["finish_paused"])
    report, slot, clock = read("effects"), read("effect-slot"), read("effect-clock")
    check_receipt(cell, result, report, slot, clock)
    require(setup["card_sha256"] == card == report["card"], "different test card")
    return cell, profile, report


def check_receipt(cell, result, report, slot, clock):
    _, _, fps, paused = cell
    require(type(paused) is bool and cell in CELLS and
            all((row["language"], row["dpi"], row["fps"], row["ending_paused"]) == cell
                and row["ending_paused"] is paused for row in (result, report)), "wrong configuration")
    frames = report["frames"]
    require(report["status"] == "passed" and slot["fps"] == fps and type(frames) is int and
            98 * fps // 60 <= frames == slot["frames"] <= 8 * fps and
            re.fullmatch("[A-F0-9]{64}", report["sha256"]), "unverified export")
    counts = report["counts"]
    require(len(counts) == 6 and all(type(x) is int and x >= 0 for x in counts) and
            sum(counts) == frames and counts[0] >= fps // 5 and counts[2] >= fps // 3 and
            0 < counts[-1] <= (1 if paused else fps) and
            sum(counts[:4]) + fps // 2 <= report["resumed_index"] <= sum(counts[:5]) - fps // 2,
            "incomplete stage observations")
    require(report["stroke_min"] > 0 and 0 <= report["mosaic_peak"] <= 24 and
            0 <= report["lens_peak"] <= 24 and isfinite(report["visible_hz"]) and
            report["visible_hz"] >= fps * 0.9, "missing effect or cadence")
    hz = clock["frequency"]
    require(hz > 0 and clock["pid"] == slot["pid"] > 0 and slot["request"] > 0 and
            0 < clock["trigger"] * 10_000_000 // hz <= slot["fresh"] <= slot["source"] <=
            slot["sealed"] <= clock["preview"] * 10_000_000 // hz and
            report["fresh_to_source_ms"] == (slot["source"] - slot["fresh"]) / 10_000 and
            report["final_marker"] == slot["marker"] and
            report["pts_100ns"] == slot["pts"] == (frames - 1) * 10_000_000 // fps, "stale final frame")


def summarize(rows):
    require(len(rows) == len(CELLS) and {cell for cell, _, _ in rows} == CELLS and
            len({profile for _, profile, _ in rows}) == len(rows) and
            len({report["sha256"] for _, _, report in rows}) == len(rows), "missing or duplicate trial")
    return dict(runs=len(rows), decoded_frames=sum(r["frames"] for _, _, r in rows),
                min_hz={f: min(r["visible_hz"] for cell, _, r in rows if cell[2] == f) for f in (30, 60)},
                worst_mosaic=max(r["mosaic_peak"] for _, _, r in rows),
                worst_lens=max(r["lens_peak"] for _, _, r in rows),
                real_desktop=False, physical_pointer=False, real_audio=False, retained_movie=False)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--sha256", required=True)
    p.add_argument("runs", nargs=len(CELLS))
    args = p.parse_args()
    require(re.fullmatch("[A-F0-9]{64}", args.sha256), "host digest")
    card = digest(verified_file(HERE / "EffectsCard.cs", 65536))
    print(json.dumps(summarize([inspect(s, args.sha256, card) for s in args.runs])))
