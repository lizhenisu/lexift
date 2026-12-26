"""Verify the original 605 x 335 exports, input order and two-line number labels."""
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
import verify_ink as ink
from pair_image import inflate, mask

require, same = mask.require, mask.same
STEMS = dict(InkOrder="typed-dismiss", InkCaption="caption-move", InkPointer="cursor-output",
             InkCadence="cadence-output")


def line_events(suite, display_order, burst):
    for dpi in display_order:
        if suite == "InkCaption":
            yield dict(stage=f"{dpi}-caption-new", length=10, exact=True, lineBreak=6, burst=burst)
        if suite == "InkOrder":
            for i in range(12):
                n = len(f"Note {i}")
                yield dict(stage=f"{dpi}-typed-{i}", length=(n+4, n+2, 3)[i % 3],
                           exact=True, lineBreak=n if i % 3 == 0 else -1)


def caption(pixels, dpi):
    image = np.frombuffer(pixels, dtype=np.uint8).reshape(ink.HEIGHT, ink.WIDTH, 4)
    require(np.all(image[:, :, 3] == 255), "transparent output")
    rgb = image[:, :, :3].astype(np.int16)
    dirty = np.any(rgb != list(bytes.fromhex(mask.COLORS[dpi][1:])), axis=2)
    # Reject even a faded remnant of the old badge or a transient control.
    require(not dirty[:80].any() and not dirty[190:].any() and
            not dirty[:, :192].any() and not dirty[:, 410:].any(), "stray paint")
    blue = np.all(abs(rgb - ink.BLUE) <= 5, axis=2)
    box = rgb[52:202, 260:508]
    red = np.all(abs(box - (217, 71, 43)) <= 5, axis=2)
    white = np.all(abs(box - 255) <= 5, axis=2)
    letters = np.flatnonzero(red.any(axis=1))
    first, last = letters[letters+52 < 130], letters[letters+52 >= 130]
    require(len(first) >= 8 and len(last) >= 8 and last[0]-first[-1] >= 6, "missing line separation")
    span = int(last[-1]-first[0])
    require(span*96 >= 32*dpi, "collapsed caption")
    for band in (first, last):
        require(int(red[band].sum()) >= 32 and int(white[band].sum()) >= 24 and
                np.count_nonzero(red[band].any(axis=0)) >= 26, "unpainted row")
    guide = blue[160:185, 265:410].sum(axis=1).max()
    require(guide >= 60*dpi//96, "guide not visible")
    count = int(blue[96:166, 198:268].sum())
    require(count >= 300 and int(blue[115:145, 219:245].sum()) > 440, "number missing")
    return dict(stage=f"{dpi}-caption-move", old=0, badge=count, fill=int(red.sum()),
                outline=int(white.sum()), span=span)


def original(raw, rendered, dpi, stage, row):
    digest = sha256(raw).hexdigest().upper()
    same(row, dict(stage=stage, sha=digest, fresh=True), "copy identity")
    inflate(raw, ink.WIDTH, ink.HEIGHT)
    pixels = ink.decode(raw)
    require(pixels == ink.decode(rendered), "GDI+ round trip")
    return dict(dpi=dpi, sha256=digest, rgba=sha256(pixels).hexdigest()), pixels


def inspect(stamp, binary):
    def get(name):
        return mask.read_ink(stamp, name)

    setup, args = map(mask.one, (get("setup.json"), get("ink-setup.json")))
    suite, lang = setup["suite"], setup["locale"]
    require(re.fullmatch("[0-9A-F]{64}", binary) and suite in STEMS and lang in ("en", "zh"), "identity")
    same(setup, dict(sha=binary, locale=lang, suite=suite, clipboard="isolated",
                     source="generated HWND", ambient_conflict=False), "launch")
    external, reverse, burst = args["external"], args["order_reversed"], args["burst"]
    require(external in ([], [65]) and type(reverse) is bool and type(burst) is bool
            and (not burst or suite == "InkCaption"), "input mode")
    required = [32, 49, 83, 84, 88, 118] if external else [32, 49, 65, 83, 84, 88]
    same(args, dict(external=external, required=required, order_reversed=reverse, burst=burst), "shortcuts")
    same(mask.one(get("result.json")), dict(status="passed", outputs=2, dpi=[120, 96], suite=suite), "incomplete")
    order = [96, 120] if reverse else [120, 96]
    steps = list(line_events(suite, order, burst))
    if steps:
        same(mask.rows(get("lines.jsonl")), steps, "input sequence")
    if suite == "InkCaption":
        undo = [dict(stage=f"{dpi}-caption-move", action=action, undo=True, redo=action == "undo")
                for dpi in order for action in ("undo", "redo")]
        same(mask.rows(get("undo.jsonl")), undo, "replayed edit")
    records = mask.rows(get("ink-images.jsonl"))
    badges, outputs = [], []
    for dpi, row in zip(order, records, strict=True):
        stage = f"{dpi}-{STEMS[suite]}"
        image, pixels = original(get(stage+"-raw.png"), get(stage+".png"), dpi, stage, row)
        if suite == "InkOrder":
            base = bytes.fromhex(mask.COLORS[dpi][1:]+"ff")
            require(pixels == base*(ink.WIDTH*ink.HEIGHT), "cancelled text visible")
        if suite == "InkCaption":
            image["geometry"] = caption(pixels, dpi)
            badges.append(image["geometry"])
        outputs.append(image)
    if badges:
        same(mask.rows(get("badges.jsonl")), badges, "geometry differs from GDI+")
    if not steps:
        trial = ink.inspect(stamp, binary)
        same([entry["dpi"] for entry in trial["displays"]], order, "input order")
        for item, extra in zip(outputs, trial["displays"], strict=True):
            require(item["sha256"] == extra["sha256"].upper(), "capture changed")
            item["observed"] = extra
    return dict(stamp=stamp, suite=suite, language=lang, program=binary, annotation_busy=bool(external),
                burst=burst, inputs=len(steps), displays=outputs)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary")
    parser.add_argument("stamp", nargs="+")
    opt = parser.parse_args()
    try:
        require(len(set(opt.stamp)) == len(opt.stamp) <= 32, "repeated or excess runs")
        data = [inspect(stamp, opt.binary) for stamp in opt.stamp]
        print(json.dumps(data, allow_nan=False, separators=(",", ":")))
    except (OSError, KeyError, ValueError, TypeError, AttributeError, IndexError, struct.error, OverflowError,
            zlib.error, subprocess.SubprocessError) as exc:
        parser.error("Drawing export rejected ("+type(exc).__name__+")")
