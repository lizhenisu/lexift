"""Replay only bounded, synthetic region evidence. Never opens the model or a profile."""
from hashlib import sha256
import importlib.util
import json
import math
import os
from pathlib import Path
import re
import stat
import struct
import sys
import zlib

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("pixels", ROOT / "scripts/capture-style/results.py")
PIXELS = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(PIXELS)
COLORS = {
    96: (bytes.fromhex("24465bff"), bytes.fromhex("c27334ff")),
    120: (bytes.fromhex("584676ff"), bytes.fromhex("57724fff")),
}
PAPER = b"\xff" * 4
REQUEST = {"input": sha256(b"Morning light").hexdigest(), "source": "AUTO", "target": "ZH-HANS", "status": 200}
STEPS = [
    (1, "held", 1), (1, "hotkey", 0), (1, "stale-return", 0),
    (2, "held", 2), (2, "close", 0), (3, "held", 3), (2, "stale-return", 3),
    (3, "current-return", None), (3, "translated", 0),
]
SIZE = {"input-1.png": 262144, "input-2.png": 262144, "setup.json": 1024,
        "requests.jsonl": 4096, "timing.jsonl": 2048, "region.jsonl": 8192,
        "slots.jsonl": 1024, "result.json": 1024, "verified.json": 1024}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def read(stamp, leaf, *, limits=SIZE):
    require(re.fullmatch(r"[0-9]{8}T[0-9]{6}\.[0-9]{7}Z", stamp) and leaf in limits, "scope")
    path = ROOT
    for part in ("target", "m9", "recognition", stamp, leaf):
        path /= part
        try:
            info = path.lstat()
        except FileNotFoundError:
            if part == "requests.jsonl":
                return b""
            raise
        require(not stat.S_ISLNK(info.st_mode) and not getattr(info, "st_file_attributes", 0) &
                stat.FILE_ATTRIBUTE_REPARSE_POINT, "links")
        if part != leaf:
            require(stat.S_ISDIR(info.st_mode), "folder")
    require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and info.st_size <= limits[leaf], "file size")
    with path.open("rb") as stream:
        require(os.path.samestat(info, os.fstat(stream.fileno())), "file changed")
        data = stream.read(info.st_size + 1)
    require(len(data) == info.st_size, "partial file")
    return data


def unique(pairs):
    value = dict(pairs)
    require(len(value) == len(pairs), "duplicate field")
    return value


def rows(data):
    return [json.loads(line, object_pairs_hook=unique) for line in data.decode("utf-8").splitlines()]


def same(actual, expected, message):
    # In Python True == 1. Do not let integers replace boolean assertions.
    require(json.dumps(actual, sort_keys=True, allow_nan=False) ==
            json.dumps(expected, sort_keys=True, allow_nan=False), message)


def digest(value):
    return type(value) is str and re.fullmatch("[A-F0-9]{64}", value)


def geometry(mode, area):
    require(area["axis"] in ("x", "y") and type(area["negative"]) is bool, "axes")
    gap = mode == "gap"
    missing = area["missing"]
    require(missing in (("low-start", "high-start", "low-end", "high-end") if gap else ("none",)), "corner")
    low, high = (clip["dpi"] for clip in area["clips"])
    require({low, high} == {96, 120}, "DPI")
    transpose = area["axis"] == "y"
    width, height, seam = (160, 112, 80) if gap else (379, 113, 160)
    clips = []
    for dpi, side, u, w in ((low, "low", 0, seam), (high, "high", seam, width - seam)):
        v = 40 if missing == side + "-start" else 0
        h = height - 40 if missing.startswith(side) else height
        x, y, cw, ch = (v, u, h, w) if transpose else (u, v, w, h)
        clips.append({"dpi": dpi, "x": x, "y": y, "w": cw, "h": ch})
    if transpose:
        width, height = height, width
    same(area, {"axis": area["axis"], "missing": missing, "negative": area["negative"],
                "width": width, "height": height, "clips": clips}, "card intersections")
    return clips


def verify_pixels(raw, area, clips, palette):
    width, height, pixels = PIXELS.decode(raw)
    require((width, height) == (area["width"], area["height"]), "PNG dimensions")
    # Construct the expected byte array from the two independent physical
    # intersections. Uncovered pixels must be opaque white (OCR paper).
    expected = bytearray(PAPER * (width * height))
    for clip in clips:
        stripe = COLORS[clip["dpi"]][palette] * clip["w"]
        for y in range(clip["y"], clip["y"] + clip["h"]):
            start = 4 * (width * y + clip["x"])
            expected[start:start + len(stripe)] = stripe
    require(pixels == expected, "wrong first-frame color, edge, alpha or gap")


def replay(fetch, binary, final):
    require(digest(binary), "expected binary SHA-256")
    setup, = rows(fetch("setup.json"))
    language, mode, dpi = setup["language"], setup["audit"], setup["dpi"]
    late = mode == "late"
    require(mode in ("late", "gap", "seam") and language in ("zh", "en")
            and dpi in ((96, 120) if late else (0,)) and digest(setup["fixture"]), "launch")
    same(setup, {"owner": "controlled", "physical_source": "fixture HWND", "cycles": 0, "audit": mode,
                 "language": language, "dpi": dpi, "fixture": setup["fixture"], "hash": binary}, "identity")
    slots = sorted(rows(fetch("slots.jsonl")), key=lambda row: row["id"])
    expected_slots = []
    for i in range(1, 4 if late else 3):
        files = ["input.png"]
        if late:
            files = ["cancelled", "held", "release", "stale-return"] if i < 3 else ["current-return", "held", "release"]
        expected_slots.append({"id": i, "files": files})
    same(slots, expected_slots, "worker observations")
    same(rows(fetch("requests.jsonl")), [REQUEST] if late else [], "translation count or payload")
    events = rows(fetch("region.jsonl"))
    summary = {"mode": mode, "language": language, "requests": int(late), "binary": binary}
    if late:
        expected = []
        for i, phase, active in STEPS:
            step = {"id": i, "phase": phase}
            if active is not None:
                step.update(active=active, requests=int(phase == "translated"), foreground=True)
            expected.append(step)
        same(events, expected, "cancellation, progress ownership or request order")
        summary.update(dpi=dpi, stale=2, during_reopen=1)
        scales = [dpi] * 3
    else:
        require(len(events) == 2, "both directions required")
        area = events[0]["area"]
        clips = geometry(mode, area)
        scales = [c["dpi"] for c in clips]
        for index, event in enumerate(events):
            raw = fetch(f"input-{index+1}.png")
            same(event, {"id": index + 1, "area": area, "from": scales[index], "to": scales[1-index],
                         "before": index, "after": 1-index, "empty": True, "requests": 0,
                         "hash": sha256(raw).hexdigest().upper()}, "freeze and source transition")
            verify_pixels(raw, area, clips, index)
        summary.update(axis=area["axis"], negative=area["negative"], missing=area["missing"],
                       pixels_per_crop=area["width"] * area["height"], white_per_crop=3200 if mode == "gap" else 0)
    timing = rows(fetch("timing.jsonl"))
    require(len(timing) == len(scales), "overlay count")
    for index, (obs, scale) in enumerate(zip(timing, scales), 1):
        ms = obs["visible_ms"]
        require(type(ms) in (float, int) and math.isfinite(ms) and ms > 0, "missing visibility timing")
        phase = "recognize" if late else "freeze"
        same(obs, {"stage": f"audit-{index}-{phase}", "dpi": scale, "visible_ms": ms}, "initial overlay DPI")
    if final:
        same(rows(fetch("result.json")), [{"status": "passed", "requests": int(late),
                                           "user_desktop": False, "idle": False}], "unfinished run")
        same(rows(fetch("verified.json")), [summary], "verification summary")
    return summary


def main(args):
    if args == ["--check"]:
        tests = importlib.util.spec_from_file_location("test_audit", Path(__file__).with_name("test_audit.py"))
        module = importlib.util.module_from_spec(tests)
        tests.loader.exec_module(module)
        return module.check(sys.modules[__name__])
    operation, stamp, binary = args
    require(operation in ("--measure", "--verify"), "operation")
    return replay(lambda leaf: read(stamp, leaf), binary, operation == "--verify")


if __name__ == "__main__":
    try:
        print(json.dumps(main(sys.argv[1:])))
    except (OSError, ValueError, KeyError, TypeError, IndexError, RecursionError, OverflowError, struct.error, zlib.error):
        sys.exit("region evidence rejected")
