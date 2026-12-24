"""Replay controlled font choices and the actual 605 x 335 exports for each document."""
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import stat
import sys


def load(name, filename):
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(filename))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


ink = load("ink", "verify_ink.py")
pairs = load("pairs", "pair_image.py")
mask = pairs.mask
require, same = mask.require, mask.same
ROOT = Path(__file__).resolve().parents[2]
WIDTH, HEIGHT = ink.WIDTH, ink.HEIGHT
STRIDE = WIDTH * 4
ROLES = ("text", "number", "watermark")
COLORS = (bytes.fromhex("d9472bff"), bytes.fromhex("256fe3ff"), bytes.fromhex("1d9e71ff"))
ROWS = (0, 112, 224, HEIGHT)
ARIAL, UI, TIMES = "Arial", "Segoe UI", "Times New Roman"
DEFAULT = [ARIAL, UI, TIMES]
STEPS = (
    ("base", DEFAULT, list(ROLES)),
    ("reopen", DEFAULT, []),
    ("text", [TIMES, UI, TIMES], ["text"]),
    ("history", None, []),
    ("number", [TIMES, ARIAL, TIMES], ["number"]),
    ("mark", [TIMES, ARIAL, UI], ["watermark"]),
    ("reset", DEFAULT, list(ROLES)),
    ("alias-zh", ["微软雅黑", UI, TIMES], ["text"]),
    ("alias-en", ["Microsoft YaHei", UI, TIMES], ["text"]),
)
FILES = {"defaults.jsonl", "documents.jsonl", "keys.jsonl", "language.jsonl", "layout.jsonl", "setup.json",
         "profiles.jsonl"} | {phase + ".png" for phase, _, _ in STEPS}


def read(stamp, name):
    require(re.fullmatch(r"[0-9]{8}T[0-9]{6}\.[0-9]{7}Z", stamp) and name in FILES, "scope")
    path = ROOT
    for part in ("target", "m11", "font-docs", stamp, name):
        path /= part
        info = path.lstat()
        require(not stat.S_ISLNK(info.st_mode) and not getattr(info, "st_file_attributes", 0)
                & stat.FILE_ATTRIBUTE_REPARSE_POINT, "links")
        if part != name:
            require(stat.S_ISDIR(info.st_mode), "scope")
    limit = 1572864 if path.suffix == ".png" else 16384
    require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and 0 < info.st_size <= limit, "size")
    with path.open("rb") as stream:
        require(os.path.samestat(info, os.fstat(stream.fileno())), "changed evidence")
        raw = stream.read(info.st_size + 1)
    require(len(raw) == info.st_size, "short read")
    return raw


def setup_checks(config, digest, profile):
    require(re.fullmatch(r"[0-9A-F]{64}", digest), "SHA256")
    lang, dpi, short = config["language"], config["dpi"], config["untouched"]
    require(lang in ("zh", "en") and dpi in (96, 120) and type(short) is bool, "parameters")
    width, height, x, y = config["crop"]
    require(all(type(v) is int for v in (width, height, x, y)) and
            width >= 800 and height >= 640 and x == (width-WIDTH)//2 and y == height-HEIGHT-2,
            "watermark outside monitor crop")
    held = config["external"]
    require(held in ([], [65], [49, 65]), "external keys")
    owned = [32, 49, 65, 83, 84, 88] if not held else (
        [32, 49, 83, 84, 88, 118] if held == [65] else [32, 83, 84, 88, 118])
    same(config, dict(sha=digest, external=held, required=owned, crop=[width,height,x,y], language=lang, dpi=dpi, untouched=short, source="owned-cards",
                      clipboard="isolated", theme="light" if lang == "zh" else "dark",
                      color=mask.COLORS[dpi]), "uncontrolled setup")
    label = "o" + lang + "96"
    require(profile["name"] == label and re.fullmatch(label + "-[0-9a-f]{32}", profile["id"]),
            "unexpected profile")
    return lang, dpi, short


def inputs(lang, short, defaults, switches, keys):
    other = "en" if lang == "zh" else "zh"
    languages = [lang] if short else [lang, other]
    same(defaults, [dict(language=l, role=role, visible=True, unchanged=True)
                    for l in languages for role in (["text"] if short else ROLES)], "changed defaults")
    if not short:
        same(switches, [dict(before=a, after=b, same_window=True, persisted=True)
                        for a, b in [(lang, other), (other, lang)]], "language change")
        same(keys, [dict(language=l, arrows=True, edges=True, page=True, cancel=True,
                         empty_rejected=True, empty_status=True)
                    for l in languages], "navigation")
    else:
        require(not switches and not keys, "short case")
    return other


def check_layout(rows, lang, other, crop, dpi):
    width, height, x, y = crop

    def bounds(box):
        require(type(box) is list and len(box) == 4 and all(type(n) is int for n in box), "bounds")
        left, top, w, h = box
        require(w > 0 and h > 0 and 0 <= left <= width-w and 0 <= top <= height-h, "clipped")
        return left, top, left+w, top+h

    def separate(a, b):
        return a[2]+3 <= b[0] or b[2]+3 <= a[0] or a[3]+3 <= b[1] or b[3]+3 <= a[1]

    require(len(rows) == 2*len(ROLES), "missing layout")
    for row, (language, role) in zip(rows, ((l, r) for l in (lang, other) for r in ROLES), strict=True):
        require(row["role"] == role and row["language"] == language, "layout order")
        size = bounds(row["capture-size"])
        bar = bounds(row["annotation-toolbar"])
        entry = bounds(row["anno-value"])
        area = bounds([x, y, WIDTH, HEIGHT])
        require(type(row["single"]) is bool and type(row["previous"]) is bool and
                row["previous"] is row["next"] and not (row["single"] and row["next"]), "unneeded paging")
        require(size[2]-size[0] >= 60 and size[3]-size[1] >= 20 and
                separate(size, bar) and separate(size, area) and separate(bar, area), "occluded")
        require(abs(x-size[2]-8*dpi/96) <= 1 and abs(size[1]-y-8*dpi/96) <= 1, "floating size label")
        require(bar[0] <= entry[0] < entry[2] <= bar[2] and
                bar[1] <= entry[1] < entry[3] <= bar[3], "input outside toolbar")


def check_step(row, expected, digest, lang, other, dpi):
    phase, families, change = expected
    item = dict(phase=phase, language=other if phase == "base" else lang, hash=digest, fresh=True)
    if phase == "history":
        item.update(row=1, editor_dpi=216-dpi)
    else:
        item.update(families=families, change=change)
    same(row, item, "wrong document, digest or tool")


def bands(pixels, dpi, crop=None):
    require(len(pixels) == HEIGHT * STRIDE and pixels[3::4] == b"\xff" * (HEIGHT * WIDTH),
            "raster dimensions or alpha")
    bg = bytes.fromhex(mask.COLORS[dpi][1:] + "ff")
    data = []
    for role, start, end, pigment in zip(ROLES, ROWS[:-1], ROWS[1:], COLORS, strict=True):
        block = pixels[start*STRIDE:end*STRIDE]
        require(block[:STRIDE] == block[-STRIDE:] == bg*WIDTH, "ink reached boundary")
        colored = [i // 4 for i in range(0, len(block), 4) if block[i:i+4] == pigment]
        require(len(colored) >= 90 and all(color not in block for color in COLORS if color != pigment),
                "missing or crossed ink")
        xx = [i % WIDTH for i in colored]
        yy = [i // WIDTH + start for i in colored]
        require(max(xx)-min(xx) >= 65 and max(yy)-min(yy) >= 10, "missing caption or glyphs")
        if role == "watermark":
            # Include anti-aliased edges. The physical centre and bottom
            # margin come from the source display, not the editor's caret box.
            w, h, left, top = crop if crop is not None else (WIDTH, HEIGHT+2, 0, 0)
            ink = [i//4 for i in range(0,len(block),4) if block[i:i+4] != bg]
            xs = [i % WIDTH for i in ink]
            centre = left + (min(xs) + max(xs) + 1)/2
            margin = h - top - start - max(ink)//WIDTH - 1
            require(abs(centre - w/2) <= 1 and abs(margin - 16*dpi/96) <= 1, "watermark alignment")
        else:
            require(8 < min(xx) < 140 and max(xx) < 540, "misplaced field")
        data.append(block)
    return data


def compare(images):
    same(list(images), [step[0] for step in STEPS], "step order")
    base = images["base"]
    for repeat in ("reopen", "history", "reset"):
        require(base == images[repeat], "an existing document changed")
    require(images["alias-zh"] == images["alias-en"], "aliases rendered differently")
    results = {}
    for old, new, target in (("base", "text", 0), ("text", "number", 1), ("number", "mark", 2),
                             ("reset", "alias-zh", 0)):
        diffs = [sum(x[i:i+4] != y[i:i+4] for i in range(0, len(x), 4)) if x != y else 0
                 for x, y in zip(images[old], images[new], strict=True)]
        require(len(diffs) == 3 and diffs[target] >= 90 and sum(diffs) == diffs[target],
                "wrong tool changed")
        results[new] = diffs[target]
    return results


def measure(stamp, digest):
    one = lambda name: mask.one(read(stamp, name))
    records = lambda name: mask.rows(read(stamp, name + ".jsonl"))
    setup = one("setup.json")
    lang, dpi, short = setup_checks(setup, digest, one("profiles.jsonl"))
    other = inputs(lang, short, records("defaults"), [] if short else records("language"),
                   [] if short else records("keys"))
    report = dict(sha=digest, language=lang, dpi=dpi, defaults=1 if short else 6, images=0)
    if not short:
        check_layout(records("layout"), lang, other, setup["crop"], dpi)
        report["layouts"] = len(ROLES)*2
        docs = records("documents")
        require(len(docs) == len(STEPS), "incomplete documents")
        images = {}
        for row, expected in zip(docs, STEPS, strict=True):
            phase = expected[0]
            png = read(stamp, phase + ".png")
            check_step(row, expected, hashlib.sha256(png).hexdigest().upper(), lang, other, dpi)
            pairs.inflate(png, WIDTH, HEIGHT)
            images[phase] = bands(ink.decode(png), dpi, setup["crop"])
        report.update(images=len(images), changed_pixels=compare(images))
    return report


if __name__ == "__main__":
    if len(sys.argv) != 4 or sys.argv[1] != "--measure":
        raise SystemExit("usage: font_docs.py --measure STAMP SHA256")
    try:
        print(json.dumps(measure(*sys.argv[2:]), sort_keys=True))
    except (ArithmeticError, KeyError, OSError, ValueError, TypeError, mask.Invalid) as exc:
        raise SystemExit(f"Font evidence rejected ({type(exc).__name__})") from None
