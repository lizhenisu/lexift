"""Validate only the fixed, private EDIT versus annotation IME comparison."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
import subprocess
import sys
import zlib

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from verify_caption import ink, mask, original, require, same

ACTIONS = ("escape", "enter", "ctrl-enter", "space")
CTRL = {"Seed-"+word+end for word in ("", "设置", "shezhi") for end in ("", "\n")}


def reference(data, dpi):
    require(len(data) == 4, "EDIT count")
    expected = {}
    for key, row in zip(("escape", "enter", "space"), data[:3], strict=True):
        truth = [name for name in ("chinese", "pinyin", "empty") if row[name] is True]
        require(len(truth) == 1, "ambiguous native behavior")
        same(row, dict(action=key, candidate=True, dismissed=True, dpi=dpi,
                       chinese=truth == ["chinese"], empty=truth == ["empty"],
                       pinyin=truth == ["pinyin"]), "EDIT result")
        expected[key] = {"chinese": "设置", "empty": "", "pinyin": "shezhi"}[truth[0]]
    require(not expected["escape"] and expected["space"] == "设置" and expected["enter"], "fixture IME")
    ctrl = data[3]
    require(type(ctrl["retained"]) is bool, "native Ctrl+Enter")
    value, = [s for s in CTRL if sha256(s.encode()).hexdigest().upper() == ctrl["value_sha256"]]
    same(ctrl, dict(dpi=dpi, action="ctrl-enter", candidate=True, dismissed=True,
                    retained=ctrl["retained"], value_sha256=ctrl["value_sha256"]), "native submission")
    expected["ctrl-enter"] = value
    expected["space"] = "Review\n" + expected["space"]
    return expected


def placement(event, candidate, dpi, key, expected):
    stage = f"{dpi}-ime-{key}"
    for item, fields in ((event, ("relative", "size", "origin")), (candidate, ("anchor", "size", "span", "room"))):
        for field in fields:
            values = item[field]
            require(type(values) is list and len(values) == 2 and all(type(n) is int for n in values), "geometry")
    x, y = event["origin"]
    w, h = event["size"]
    dx, dy = event["relative"]
    pad = 16*dpi//96
    width, height = candidate["size"]
    require(min(x, y) >= 0 and min(w, h) > 0 and x+w <= width and y+h <= height
            and -pad <= dx <= w+pad and -pad <= dy <= h+pad, "inline field")
    require(0 <= x+dx < width and 0 <= y+dy < height and min(candidate["span"]) > 0
            and min(candidate["room"]) >= 0 and type(candidate["inside"]) is bool, "candidate outside work area")
    same(candidate, dict(stage=stage, dpi=dpi, expected=dpi, native_clamp=False,
                         anchor=[x+dx, y+dy], size=[width, height], inside=candidate["inside"],
                         span=candidate["span"], room=candidate["room"]), "IME coordinates")
    same(event, dict(stage=stage, dpi=dpi, action=key, focused=True, dismissed=True, match=True,
                     relative=[dx, dy], origin=[x, y], size=[w, h], length=len(expected),
                     line_break=expected.find("\n")), "composition result")
    return dy


def wording(data, dpi):
    array = np.frombuffer(data, np.uint8).reshape((ink.HEIGHT, ink.WIDTH, 4))
    color = bytes.fromhex(mask.COLORS[dpi][1:]+"ff")
    require(np.all(array[:, :, 3] == 255), "transparent editor output")
    edited = (array != np.frombuffer(color, np.uint8)).any(axis=2)
    y, x = np.nonzero(edited)
    require(80 < len(y) < 19000 and x.min() >= 120 and x.max() < 430
            and y.min() >= 78 and y.max() < 234, "draft or editor leaked")
    solid = (array[:, :, :3] == [217, 71, 43]).all(axis=2)
    rows = np.flatnonzero(solid.any(axis=1))
    require(len(rows) >= 18, "text missing")
    split = np.argmax(np.diff(rows))+1
    require(rows[split]-rows[split-1] >= 4 and min(split, len(rows)-split) >= 8,
            "missing or merged lines")
    for line in (rows[:split], rows[split:]):
        require(solid[line].sum() >= 40 and solid[line].any(axis=0).sum() >= 20, "too little ink")
    return dict(colored=len(y), lines=2, separation=int(rows[split]-rows[split-1]))


def boundary(data, dpi):
    require(len(data) == 3, "missing size check")
    for row, action, length in zip(data, ("cancel", "cancel", "repair"),
                                   (65536, 65537, 65537), strict=True):
        over = length > 65536
        elapsed = row["elapsed_ms"]
        require(type(elapsed) is int and 0 <= elapsed < 5000, "missing or stalled input")
        fields = dict(stage=f"{dpi}-{action}", bytes=length, elapsed_ms=elapsed, focused=True,
                      done=not over, cancel=True, exact=True)
        if over:
            gaps = row["gaps"]
            require(type(gaps) is list and len(gaps) == 2 and all(type(v) is int and 0 <= v <= 96 for v in gaps),
                    "error overlaps input or actions")
            fields.update(gaps=gaps, preserved=True)
        same(row, fields, "boundary or focus")
    return [r["elapsed_ms"] for r in data]


def inspect(stamp, binary):
    def get(name):
        return mask.read_editing(stamp, name)

    setup, args = map(mask.one, (get("setup.json"), get("ink-setup.json")))
    language, suite = setup["locale"], setup["suite"]
    require(suite in ("InkIme", "InkLimit"), "editor mode")
    require(language in ("zh", "en") and re.fullmatch("[A-F0-9]{64}", binary), "identity")
    same(setup, dict(sha=binary, locale=language, suite=suite, source="generated HWND",
                     clipboard="isolated", ambient_conflict=False), "launch")
    reverse, external = args["order_reversed"], args["external"]
    require(type(reverse) is bool and external in ([], [65]), "profile")
    keys = [32, 49, 83, 84, 88, 118] if external else [32, 49, 65, 83, 84, 88]
    same(args, dict(external=external, required=keys, order_reversed=reverse, burst=False), "shortcuts")
    same(mask.one(get("result.json")), dict(status="passed", outputs=4, dpi=[120, 96], suite=suite),
         "incomplete session")
    files = mask.rows(get("ink-images.jsonl"))
    require(len(files) == 4, "outputs")
    if suite == "InkIme":
        edit, events, candidates = [mask.rows(get(k+".jsonl")) for k in
                                    ("native-edit", "composition", "candidate")]
        require(len(edit) == len(events) == len(candidates) == 8, "composition records")
        roles = ("ime", "unicode")
    else:
        checks = mask.rows(get("boundary.jsonl"))
        require(len(checks) == 6, "size checks")
        roles = ("repair", "direct")
    displays = []
    for index, dpi in enumerate((96, 120) if reverse else (120, 96)):
        if suite == "InkIme":
            base = 4*index
            expected = reference(edit[base:base+4], dpi)
            relative = [placement(events[i], candidates[i], dpi, key, expected[key])
                        for i, key in enumerate(ACTIONS, base)]
            require(relative[-1]-relative[0] >= 10*dpi//96, "candidate did not follow second line")
            measures = dict(candidate_y=relative)
        else:
            measures = dict(ack_ms=boundary(checks[index*3:index*3+3], dpi))
        images = []
        for i, role in enumerate(roles, index*2):
            stage = f"{dpi}-{role}-output"
            report, raw = original(get(stage+"-raw.png"), get(stage+".png"), dpi, stage, files[i])
            report.update(wording(raw, dpi))
            images.append(report)
        same(*images, "output changed")
        displays.append(dict(**images[0], **measures))
    return dict(stamp=stamp, suite=suite, program=binary, language=language,
                annotation_busy=bool(external), burst=False, displays=displays)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary")
    parser.add_argument("stamp", nargs="+")
    options = parser.parse_args()
    try:
        require(len(set(options.stamp)) == len(options.stamp) <= 16, "repeated or excessive trials")
        print(json.dumps([inspect(stamp, options.binary) for stamp in options.stamp], allow_nan=False))
    except (OSError, KeyError, TypeError, IndexError, OverflowError, AttributeError, struct.error,
            zlib.error, subprocess.SubprocessError, ValueError):
        parser.exit(1, "Rejected inline composition evidence\n")
