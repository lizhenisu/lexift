"""Verify only the isolated mask witness. Inputs are alpha planes and digests, never OCR text."""
from hashlib import sha256
import importlib.util
import json
import math
import os
from pathlib import Path
import re
import stat
import sys

ROOT = Path(__file__).resolve().parents[2]
SHAPES = ("polygon", "freehand", "windows")
STEPS = ("hole", "bare", "cancel", "blocked", "copy", "view", "undo")
COLORS = {96: "#24465B", 120: "#584676"}
LIMIT = 8_388_608
FILES = {"setup.json", "mask-run.json", "mask-history.jsonl", "mask-events.jsonl", "outputs.jsonl",
         "mask-pair.jsonl", "mask-pair-events.jsonl", "pair-96.png", "pair-120.png", "pair-verified.json",
         "ocr.jsonl", "mask-idle.json", "mask-verified.json", "result.json"}
WITNESS = re.compile(r"(96|120)-(polygon|freehand|windows)-(hole|bare|cancel|blocked|copy|view|undo|retire)-"
                     r"(observation\.json|coverage\.bin)")


class Invalid(ValueError):
    pass


def require(condition, reason):
    if not condition:
        raise Invalid(reason)


def same(left, right, reason):
    require(json.dumps(left, sort_keys=True, allow_nan=False) == json.dumps(right, sort_keys=True, allow_nan=False), reason)


def read(stamp, name):
    require(name in FILES or WITNESS.fullmatch(name), "scope")
    return _screen_evidence(stamp, name)


def read_ink(stamp, name):
    require(name in {"setup.json", "result.json", "ink-setup.json", "ink-images.jsonl",
                     "badges.jsonl", "undo.jsonl", "lines.jsonl"} or
            re.fullmatch(r"(96|120)-(caption-move|typed-dismiss|cursor-output|cadence-output)(-raw)?[.]png", name),
            "scope")
    return _screen_evidence(stamp, name)


def read_editing(stamp, name):
    require(name in {"setup.json", "result.json", "ink-setup.json", "ink-images.jsonl",
                     "composition.jsonl", "candidate.jsonl", "native-edit.jsonl", "boundary.jsonl"} or
            re.fullmatch(r"(96|120)-(ime|unicode|repair|direct)-output(-raw)?[.]png", name), "scope")
    return _screen_evidence(stamp, name)


def read_watermark(stamp, name):
    require(name in {"setup.json", "result.json", "mark-setup.json", "mark-clock.jsonl",
                     "mark-images.jsonl", "mark-options.jsonl", "watermark.jsonl"} or
            re.fullmatch(r"(?:96|120)-watermark-(?:-1|[0-7]|clock|reference)-raw[.]png", name), "scope")
    return _screen_evidence(stamp, name)


def _screen_evidence(stamp, name):
    require(re.fullmatch(r"[0-9]{8}T[0-9]{6}\.[0-9]{7}Z", stamp) and
            re.fullmatch(r"[a-zA-Z0-9.-]+", name) and name not in (".", ".."), "scope")
    path = ROOT
    for part in ("target", "m10", "screen", stamp, name):
        path /= part
        try:
            info = path.lstat()
        except FileNotFoundError:
            if part == "ocr.jsonl":
                return b""
            raise
        require(not stat.S_ISLNK(info.st_mode) and not getattr(info, "st_file_attributes", 0)
                & stat.FILE_ATTRIBUTE_REPARSE_POINT, "links")
        if part != name:
            require(stat.S_ISDIR(info.st_mode), "scope")
    limit = {".bin": LIMIT, ".png": 2097152, ".jsonl": 32768}.get(path.suffix, 4096)
    require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and 0 < info.st_size <= limit, "bounded file")
    with path.open("rb") as stream:
        require(os.path.samestat(info, os.fstat(stream.fileno())), "replaced file")
        raw = stream.read(info.st_size + 1)
    require(len(raw) == info.st_size, "partial file")
    return raw


def unique(pairs):
    obj = dict(pairs)
    require(len(obj) == len(pairs), "duplicate field")
    return obj


def rows(raw):
    return [json.loads(line, object_pairs_hook=unique) for line in raw.decode("utf-8").splitlines()]


def one(raw):
    value, = rows(raw)
    return value


def digest(raw):
    return sha256(raw).hexdigest()


def geometry(card, shape):
    w, h, dpi = card["width"], card["height"], card["dpi"]
    tw, th = 440 * dpi // 96, (102 * dpi + 48) // 96
    tx, ty = (w - tw) // 2, (h - th) // 3
    box = (0, 0, w, h) if shape == "windows" else (tx - 56, ty - 66, tw + 112, th + 132)
    return box, (tx - box[0], ty - box[1], tw, th)


def strips(obs):
    w, h = obs["width"], obs["height"]
    parts = obs["strips"]
    require(type(parts) is list and 1 <= len(parts) <= 16, "missing detector pass")
    if w >= h or h <= 960:
        same(parts, [[0, h]], "wrong detector extent")
    else:
        # Portrait displays use 960-row windows with a 192-row overlap,
        # optionally followed by bounded re-detections at a clipped line.
        expected = []
        top = 0
        while True:
            expected.append([top, min(h, top + 960)])
            if top + 960 >= h:
                break
            top += 768
        same(parts[:len(expected)], expected, "missing detector strip")
        for a, b in parts[len(expected):]:
            require(type(a) is int and type(b) is int and 0 <= a < b <= h and b - a == 960, "invalid retry strip")


def white_digest(alpha, width, parts, color):
    # Independent integer source-over-paper formula. Precompute all alpha
    # values for each component, then hash the actual strip order in RGB.
    tables = [bytes((v * a + 127) // 255 + 255 - a for a in range(256)) for v in bytes.fromhex(color[1:])]
    result = sha256()
    for a, b in parts:
        for y in range(a, b, 96):
            plane = alpha[y * width:min(b, y + 96) * width]
            rgb = bytearray(len(plane) * 3)
            for index, table in enumerate(tables):
                rgb[index::3] = plane.translate(table)
            result.update(rgb)
    return result.hexdigest()


def check_shape(plane, obs, label, hole):
    width, height = obs["width"], obs["height"]
    require(len(plane) == width * height and digest(plane) == obs["alpha"], "coverage changed")
    tx, ty, tw, th = label
    require(min(tx, ty, width - tx - tw, height - ty - th) >= 40, "cropped test label")
    target = bytes([0 if hole else 255]) * tw
    for y in range(ty, ty + th):
        start = y * width + tx
        require(plane[start:start + tw] == target, "label visibility")
    # Removing 28 px beyond the card, then adding only 15 px, must leave
    # a genuine moat. The outer band must remain covered on all four sides.
    midx, midy = tx + tw // 2, ty + th // 2
    for offset, wanted in ((21, 0), (36, 255)):
        for x, y in ((midx, ty - offset), (midx, ty + th + offset), (tx - offset, midy), (tx + tw + offset, midy)):
            require(plane[width*y+x] == wanted, "wrong ring or outer edge")
    opaque, clear = plane.count(255), plane.count(0)
    partial = len(plane) - opaque - clear
    require(clear > 0 and opaque > 0, "empty or solid mask")
    if obs["shape"] != "windows":
        require(partial > 0, "missing anti-aliased boundary")
    if obs["shape"] == "polygon":
        require(plane[width*3+3] == 0 and plane[width*3+80] == 255, "missing bevel")
        # The diagonal from (0,31) to (47,0) bisects this physical pixel.
        # Fixed-point scan conversion can differ by one 1/256 cell.
        require(abs(2 * plane[15*width+23] - 255) <= 3, "incorrect half-covered pixel")
    if obs["shape"] == "windows":
        # The ordinary opaque source fills its monitor. Window-mode edit
        # rectangles include both physical drag endpoints.
        solid = b"\xff" * width
        cut = solid[:tx-28] + bytes(tw+56) + solid[tx+tw+28:]
        inset = cut[:tx-15] + b"\xff" * (tw+30) + cut[tx+tw+15:]
        for row in range(height):
            expected = cut if ty-28 <= row < ty+th+28 else solid
            if not hole and ty-15 <= row < ty+th+15:
                expected = inset
            require(plane[row*width:(row+1)*width] == expected, "window edit geometry")
    return partial


def check_group(fetch, events, mode, card, shape):
    dpi = card["dpi"]
    (x, y, w, h), label = geometry(card, shape)
    partial = 0
    active = {}
    for step in STEPS if mode == "audit" else ("retire",):
        stem = f"{dpi}-{shape}-{step}"
        held = step in ("cancel", "retire")
        markers = ["started"] + (["held", "cancelled", "release", "returning"] if held else [])
        same(next(events), {"step": step, "dpi": dpi, "shape": shape, "width": w, "height": h,
                            "markers": markers, "retained": mode != "close"}, stem + " ownership")
        obs = one(fetch(stem + "-observation.json"))
        require(all(re.fullmatch("[0-9a-f]{64}", obs[key]) for key in ("alpha", "detector")), stem + " SHA")
        same(obs, {"case": step, "dpi": dpi, "shape": shape, "width": w, "height": h, "x": x, "y": y,
                   "history": [1, 1, 1, 1, 1], "annotation_count": int(step not in ("hole", "bare", "undo")),
                   "correct_text": True, "alpha": obs["alpha"], "detector": obs["detector"], "strips": obs["strips"]},
             stem + " source, text, annotation or history")
        strips(obs)
        if step in ("hole", "bare"):
            plane = fetch(stem + "-coverage.bin")
            partial += check_shape(plane, obs, label, step == "hole")
            if step == "hole":
                require(white_digest(plane, w, obs["strips"], card["color"]) == obs["detector"], stem + " white RGB")
                active["hidden"] = obs["detector"]
            else:
                require(active["hidden"] != obs["detector"], stem + " stale input")
                active["visible"] = [obs[key] for key in ("alpha", "detector", "strips")]
        elif mode == "audit":
            same([obs[key] for key in ("alpha", "detector", "strips")], active["visible"], stem + " changed model input")
    return partial


def copies(dpi, shape):
    prefix = f"{dpi}-ocr-{shape}-"
    def receipt(step):
        return {"stage": prefix + step, "copied_to_fixture": True, "fresh": True,
                "digest_match": True, "system_clipboard": False}
    return [
        receipt("bare"), receipt("copy"), *[receipt("result") for _ in range(3)],
        {"stage": prefix+"result", "passive_no_copy": True, "focus_restored": True, "pin_closed": False},
        receipt("undo"), {"stage": prefix+"undo", "mask": shape, "hole_rejected": True, "preserved": True},
    ]


def replay(fetch, binary, final):
    require(re.fullmatch("[A-F0-9]{64}", binary), "binary")
    setup = one(fetch("setup.json"))
    require(setup["locale"] in ("zh", "en") and type(setup["ambient_conflict"]) is bool, "launch")
    same(setup, {"sha": binary, "locale": setup["locale"], "suite": "OcrMask",
                 "source": "generated HWND", "clipboard": "isolated", "ambient_conflict": setup["ambient_conflict"]}, "isolation")
    run = one(fetch("mask-run.json"))
    mode = run["mode"]
    require(mode in ("audit", "escape", "close") and type(run["reverse"]) is bool
            and re.fullmatch("[A-F0-9]{64}", run["fixture"]), "mode")
    order = [96, 120] if run["reverse"] else [120, 96]
    if mode != "audit":
        order = order[:1]
    require(len(run["cards"]) == 2, "card count")
    cards = {card["dpi"]: card for card in run["cards"]}
    require(set(cards) == set(COLORS), "DPI pair")
    for dpi, card in cards.items():
        w, h = card["width"], card["height"]
        require(type(w) is int and type(h) is int and w >= 800 and h >= 600 and w*h <= LIMIT
                and card["color"] == COLORS[dpi], "fixture card")
    same(rows(fetch("outputs.jsonl")), [{"stage": "mask-history-seed", "transparent": 0, "changed": 0,
                                         "width": 245, "height": 117, "source": 245*117}], "non-isolated image output")
    before, after = rows(fetch("mask-history.jsonl"))
    require(re.fullmatch("[A-F0-9]{64}", before["seed"]), "seed")
    same(before, {"recall": True, "dpi": order[0], "seed": before["seed"]}, "R selection")
    same(after, {"images": 1, "original": True}, "image history")
    events = iter(rows(fetch("mask-events.jsonl")))
    expected = []
    summary = {"mode": mode, "language": setup["locale"], "binary": binary, "dpi": order}
    if mode == "audit":
        partial = 0
        for scale in order:
            for shape in SHAPES:
                partial += check_group(fetch, events, mode, cards[scale], shape)
                expected.extend(copies(scale, shape))
        summary.update(observations=42, partial=partial, cancellations=6, blocked=6)
    else:
        check_group(fetch, events, mode, cards[order[0]], "polygon")
        idle = one(fetch("mask-idle.json"))
        seconds = idle["seconds"]
        require(type(seconds) in (int, float) and math.isfinite(seconds) and 120 <= seconds <= 131, "idle interval")
        same(idle, {"closed": mode == "close", "same_process": True, "seconds": seconds}, "retirement ownership")
        summary.update(observations=1, idle_seconds=seconds)
    require(not list(events), "extra observation")
    same(rows(fetch("ocr.jsonl")), expected, "copy count or ownership")
    if final:
        same(one(fetch("result.json")), {"status": "passed", "suite": "OcrMask", "outputs": 1, "dpi": order}, "final state")
        same(one(fetch("mask-verified.json")), summary, "summary changed")
    return summary


def main(args):
    if args == ["--check"]:
        spec = importlib.util.spec_from_file_location("controls", Path(__file__).with_name("test_mask.py"))
        controls = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(controls)
        return controls.check(sys.modules[__name__])
    flag, stamp, binary = args
    require(flag in ("--verify", "--measure"), "operation")
    return replay(lambda name: read(stamp, name), binary, flag == "--verify")


if __name__ == "__main__":
    try:
        print(json.dumps(main(sys.argv[1:])))
    except Invalid as err:
        sys.exit(f"masked OCR evidence rejected ({err})")
    except (OSError, ValueError, TypeError, KeyError, OverflowError, IndexError, StopIteration, RecursionError):
        sys.exit("masked OCR evidence missing or malformed")
