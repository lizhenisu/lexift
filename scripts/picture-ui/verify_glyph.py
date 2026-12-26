"""Verify image editor and pin text using fixed source pixels and an independent decoder."""
import argparse
from functools import lru_cache
from hashlib import sha256
from itertools import product
import json
import math
from pathlib import Path
import re
import struct
import subprocess
import sys
import zlib

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import pixels
sys.path.insert(0, str(HERE.parent / "distribution"))
from source import ROOT, STAMP, regular, require
sys.path.insert(0, str(HERE.parent / "screenshot"))
from pair_image import inflate
from verify_ink import decode

CASES = {"glyph", "glyphTurn", "glyphIme", "glyphImeTurn", "glyphPin", "glyphPinIme",
         "glyphLimit", "glyphLimitTurn", "glyphPinLimit", "glyphDefault", "glyphPinDefault"}
HASH = re.compile(r"[0-9A-F]{64}")


def load(path, bound=262144):
    path = regular(path)
    count = path.stat().st_size
    require(0 < count <= bound, "input size")
    with path.open("rb") as handle:
        data = handle.read(count + 1)
    require(len(data) == count, "changed input")
    return data


def rows(path, max_count):
    lines = load(path, 2_000_000).splitlines()
    require(1 <= len(lines) <= max_count, "record count")
    values = [json.loads(line) for line in lines]
    require(all(isinstance(value, dict) for value in values), "invalid row")
    return values


@lru_cache(maxsize=2)
def reference(turned):
    pixels.transform("shrink-turn" if turned else "source")
    w, h = pixels.PNG.WIDTH, pixels.PNG.HEIGHT
    raw = b"".join(pixels.PNG.expected(x, y) for y in range(h) for x in range(w))
    return w, h, raw


def fetch(folder, name, digest, width, height):
    require(HASH.fullmatch(digest), "digest format")
    data = load(folder / (name + ".png"), 2_000_000)
    require(sha256(data).hexdigest().upper() == digest, "wrong file")
    inflate(data, width, height)
    return decode(data, width, height)


def measure(raw, original, w, ime, family="微软雅黑"):
    require(len(raw) == len(original) and len(raw) % (w*4) == 0, "shape")
    xmin, ymin, xmax, ymax = w, len(original) // (w*4), 0, 0
    changed = peak = red = 0
    error = coverage = 0.
    for i in range(0, len(raw), 4):
        px = raw[i:i+4]
        if original[i:i+4] == px:
            continue
        r, g, b, a = px
        require(original[i:i+4] == bytes((59, 107, 216, 255)) and 59 <= r <= 217 and a == 255,
                "unexpected background")
        alpha = (r-59) / 158
        error = max(error, abs(g-107+36*alpha), abs(b-216+173*alpha))
        coverage += alpha
        red += int(r > 184 and g < 115 and b < 110)
        changed += 1
        peak = max(peak, r)
        y, x = divmod(i//4, w)
        xmin, xmax = min(xmin, x), max(xmax, x)
        ymin, ymax = min(ymin, y), max(ymax, y)
    width, height = xmax-xmin+1, ymax-ymin+1
    expected = 292 if ime else (251.6329113924049 if family == "Segoe UI" else 274)
    require(changed <= 2600 and peak >= 210 and (ime or red >= 110) and error <= 2.1
            and abs(coverage-expected) <= expected*.05 and 64 <= width <= 132 and 16 <= height <= 31
            and abs(xmin-29) <= 9 and abs(ymin-38) <= 9, "ink bounds or coverage")
    return dict(changed=changed, left=xmin, top=ymin, width=width, height=height, red=red,
                pixels=len(raw)//4, peak=peak, coverage=coverage, max_channel_error=error)


def boundary(checks, tag, pin, repair):
    values = [v for v in checks if "limit" in v]
    require(len(values) == (3 if repair else 0), "size control count")
    for i, v in enumerate(values):
        expected = tag + ("/boundary-repair" if i == 2 else "/boundary-cancel")
        require(v["test"] == expected and v["limit"] == 65536 + int(i > 0) and v["focus"] is True
                and v["apply"] is (i == 0) and v["pin"] is pin and type(v["ack_ms"]) is int
                and 0 <= v["ack_ms"] <= 3800, "size or focus")
        if i:
            require(v["preserved"] is True and len(v["gaps"]) == 2
                    and all(type(n) is int and 0 <= n <= 96 for n in v["gaps"]), "invalid draft")
    return [v["ack_ms"] for v in values]


def check_origin(raw, canvas, placement, width, height, dpi):
    # The fixed source ends with an opaque green patch on both axes.
    # Find both edges in the independently decoded client image.
    w, h = canvas
    x, y = placement
    require(len(raw) == w*h*4 and 0 < x < w-width and 0 < y < h-height, "visible source")
    require(abs(2*x-(w-width)) <= 2 and abs(2*y-(h-height+6*dpi/96)) <= 2, "centered source")

    def green(x, y):
        start = (w*y+x)*4
        return all(abs(a-b) <= 5 for a, b in zip(raw[start:start+4], (31,166,136,255), strict=True))

    right, bottom = x+width, y+height
    for k in range(-8, -4):
        require(green(right-1, bottom+k) and not green(right, bottom+k), "right edge")
    for k in range(-20, -4):
        require(green(right+k, bottom-1) and not green(right+k, bottom), "bottom edge")


def layout(folder, events, tag, dpi, width, height):
    origin, = [v for v in events if v.get("test") == tag+"/origin"]
    strip, = [v for v in events if v.get("test") == tag+"/ink-strip"]
    for item, keys in ((origin, ("x", "y", "dx", "dy", "dpi", "width", "height")),
                       (strip, ("dpi", "height", "mark_pixels", "tool_pixels", "gap", "footer_gap",
                                "band", "past"))):
        require(all(type(item.get(key)) is int for key in keys)
                and item["dpi"] == dpi and item["height"] == height, "invalid layout")
    require(origin["width"] == width and max(abs(origin["dx"]), abs(origin["dy"])) <= 1, "origin")
    require(strip.get("pencil_on") is True and strip.get("text_on") is True
            and min(strip["mark_pixels"], strip["tool_pixels"]) >= 20*(dpi/96)**2, "selected tools")
    require(min(strip["gap"], strip["footer_gap"]) >= 0
            and (strip["band"], strip["past"]) == (64, 0), "tool obstruction")
    png = load(folder / (tag+"-source.png"), 2_000_000)
    require(sha256(png).hexdigest().upper() == origin["client_sha256"], "changed client")
    w, h = struct.unpack(">II", png[16:24])
    require(320 <= w <= 3840 and 240 <= h <= 2160 and w*h <= 4_000_000, "client dimensions")
    check_origin(decode(png, w, h), (w, h), (origin["x"], origin["y"]), width, height, dpi)


def validate(row, case, language, dpi, checks, folder):
    tag = f"{language}-{dpi}-{case}"
    turned, ime = case.endswith("Turn"), "Ime" in case
    pin, repair = "Pin" in case, "Limit" in case
    require(row["case"] == tag and row["pin"] is pin and row["repair"] is repair
            and row["ime"] is ime and re.fullmatch(f"p{language}{dpi}-[a-f0-9]{{32}}", row["profile"]),
            "profile")
    events = [v for v in checks if v.get("test", "").startswith(tag + "/")]
    ack = boundary(events, tag, pin, repair)
    initial = "微软雅黑" if language == "zh" else "Segoe UI"
    font = initial if case.endswith("Default") else "微软雅黑"
    chosen, = [v for v in events if v["test"] == tag + "/font"]
    require(chosen["initial"] == initial and chosen["selected"] == row["font"] == font,
            "unexpected default or reference font")
    anchor, = [v for v in events if "input_dx" in v]
    require(anchor["test"] == tag + "/reedit" and anchor["ime"] is ime and anchor["unicode"] is not ime
            and all(type(anchor[k]) is int and abs(anchor[k]) <= 2 for k in ("input_dx", "input_dy")),
            "anchor")
    require(any(v.get("closed") is True and v["test"] == tag+"/shutdown" for v in events), "exit")
    if pin:
        require(any(v["test"] == tag+"/pin-return" and v["passive"] is True
                    and v["same_window"] is True for v in events), "pin role")
    if ime:
        require(any(v.get("ime_committed") is True and v["test"] == tag+"/ime-space" for v in events)
                and any(v.get("chinese_layout") is True for v in events), "system composition")
    path = regular(ROOT / "target/m3/profiles" / row["profile"], folder=True)
    hashes = row["sha256"]
    w, h, source = reference(turned)
    layout(folder, events, tag, dpi, w, h)
    require(fetch(path, "fixture", hashes["fixture"], 400, 240) == reference(False)[2], "fixture")
    require(fetch(path, "copied", hashes["copied"], w, h) == source, "baseline")
    final = fetch(path, "ink", hashes["ink"], w, h)
    require(final == fetch(path, "crop", hashes["crop"], w, h), "redo pixels")
    actual = measure(final, source, w, ime, font)
    witness, = [v for v in events if v["test"] == tag+"/measure"]
    require(all(math.isclose(witness[k], n, rel_tol=0, abs_tol=1e-8) for k, n in actual.items()),
            "native measurement")
    return dict(case=case, language=language, font=font, dpi=dpi, turned=turned, ime=ime, pin=pin, repair=repair,
                rgba=sha256(final).hexdigest(), coverage=round(actual["coverage"], 3), ack_ms=ack,
                dx=anchor["input_dx"], dy=anchor["input_dy"])


def axes(items, allowed):
    require(isinstance(items, list) and 0 < len(items) == len(set(items)) and set(items) <= allowed,
            "session axes")
    return items


def run(stamp, sha, profiles):
    require(re.fullmatch(STAMP, stamp) and HASH.fullmatch(sha), "run ID")
    folder = regular(ROOT / "target/m12/ui" / stamp, folder=True)
    session = json.loads(load(folder / "session.json"))
    require(session["synthetic"] is True and session["clipboard"] is False
            and session["release_sha256"] == sha, "launch")
    axes_used = (axes(session["languages"], {"zh", "en"}), axes(session["dpis"], {96, 120}),
                 axes(session["cases"], CASES))
    items = list(product(*axes_used))
    summary = json.loads(load(folder / "result.json"))
    require(summary == dict(status="passed", clipboard=False, profiles=len(items)), "incomplete run")
    records = rows(folder / "glyph.jsonl", 36)
    checks = rows(folder / "checks.jsonl", 1024)
    results = []
    for row, (language, dpi, case) in zip(records, items, strict=True):
        require(row["profile"] not in profiles, "reused profile")
        results.append(validate(row, case, language, dpi, checks, folder))
        profiles.add(row["profile"])
    return results


def compare(items):
    by_mode = {}
    for item in items:
        key = (item["font"], item["dpi"], item["turned"], item["ime"])
        require(by_mode.setdefault(key, item["rgba"]) == item["rgba"], "different text outcomes")
    return items


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sha")
    parser.add_argument("stamp", nargs="+")
    options = parser.parse_args()
    try:
        require(1 <= len(options.stamp) == len(set(options.stamp)) <= 12, "duplicate runs")
        seen = set()
        report = compare([r for s in options.stamp for r in run(s, options.sha, seen)])
        print(json.dumps(report, allow_nan=False, separators=(",", ":")))
    except (OSError, ValueError, TypeError, KeyError, IndexError, struct.error, OverflowError,
            subprocess.SubprocessError, zlib.error):
        parser.exit(1, "Invalid editor or pin glyph evidence\n")
