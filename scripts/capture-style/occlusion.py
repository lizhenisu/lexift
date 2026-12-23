"""Read only the synthetic S20 test folder. Recompute visibility per pixel."""

from hashlib import sha256
import importlib.util
import json
import os
from pathlib import Path
import re
import stat
import struct
import sys
import zlib

BASE = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("outputs", BASE / "results.py")
OUTPUTS = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(OUTPUTS)

# The fixture creates these surfaces independently, in two different processes.
# These constants are the recipe, not samples read from the application.
BACK = bytes.fromhex("2276bfff")
FRONT = bytes.fromhex("f29a3aff")
FRAME = bytes.fromhex("3ec392ff")
PAPER = bytes.fromhex("23324aff")
CLEAR = bytes(4)
DISPLAYS = (96, 120)
WIDTH, HEIGHT = 460, 240


def require(ok):
    if not ok:
        raise ValueError("missing or inconsistent occlusion evidence")


def load(token, leaf):
    require(re.fullmatch(r"[0-9a-f]{32}", token))
    require(re.fullmatch(r"(?:setup\.json|events\.txt|seam\.png|(?:96|120)-(?:back|both|drag|children|"
                         r"pair-(?:gdi|wgc|print)|(?:wgc|print)-(?:back|both|restored|drag))\.png)", leaf))
    path = BASE.parents[1]
    for part in ("target", "m10", "style", "occlusion", token, leaf):
        path /= part
        info = path.lstat()
        require(not stat.S_ISLNK(info.st_mode))
        require(not getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT)
        if part != leaf:
            require(stat.S_ISDIR(info.st_mode))
    require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1)
    require(0 < info.st_size <= (524288 if leaf.endswith(".png") else 4096))
    with path.open("rb") as stream:
        require(os.path.samestat(info, os.fstat(stream.fileno())))
        data = stream.read(info.st_size + 1)
    require(len(data) == info.st_size)
    return data


def tinted(under):
    return bytes([round((128 * c + 127 * d) / 255) for c, d in zip((204, 64, 104), under[:3], strict=True)] + [255])


def reference():
    # Direct tests in local sample coordinates. No region splitting, hit-testing,
    # z-order observations, cutout list or binary metadata from the product.
    back = bytearray()
    both = bytearray()
    drag = bytearray()
    amber, blue = map(tinted, [FRONT, BACK])
    for y in range(HEIGHT):
        for x in range(WIDTH):
            overlay = 58 <= x < 232 and 92 <= y < 184
            hole = 282 <= x < 318 and 166 <= y < 196
            tool = 260 <= x < 344 and 146 <= y < 222 and not hole
            front = 148 <= x and 18 <= y < 178
            owner = FRONT if front else BACK if x < 360 else PAPER
            if x < 360:
                back.extend(BACK if not (overlay or tool or front) else CLEAR)
            both.extend(CLEAR if overlay or tool or owner == PAPER else owner)
            if overlay:
                drag.extend(amber if front else blue)
            else:
                drag.extend(FRAME if tool else owner)
    require(back[3::4].count(255) == 40648 and both[3::4].count(255) == 81088)
    return {"back": back, "both": both, "drag": drag}


def mismatches(result, drag):
    # Treat GDI's alternative rounding only as a one-code-point difference
    # *inside* the translucent sheet. Alpha and every other byte are exact.
    require(len(result) == len(drag) == WIDTH * HEIGHT * 4)
    bad = 0
    for offset in range(0, len(result), 4):
        a = result[offset:offset + 4]
        b = drag[offset:offset + 4]
        if a == b:
            continue
        y, x = divmod(offset // 4, WIDTH)
        if 58 <= x < 232 and 92 <= y < 184 and a[3] == 255:
            if all(abs(p - q) <= 1 for p, q in zip(a[:3], b[:3], strict=True)):
                continue
        bad += 1
    return bad


def image(token, name, width=WIDTH, height=HEIGHT):
    w, h, rgba = OUTPUTS.decode(load(token, name + ".png"))
    require((w, h) == (width, height))
    return rgba


def seam(parts, missing):
    require(len(parts) == 2)
    outline = bytearray(104 * 84 * 4)
    area = 0
    for left, top, right, bottom in parts:
        require(0 <= left < right <= 104 and 0 <= top < bottom <= 84)
        area += (right - left) * (bottom - top)
        for y in range(top, bottom):
            start = 4 * (104 * y + left)
            end = 4 * (104 * y + right)
            require(not any(outline[start:end]))
            outline[start:end] = PAPER * (right - left)
    require(0 < missing == 104 * 84 - area)
    return outline


def verify(token, expected):
    require(re.fullmatch(r"[0-9A-F]{64}", expected))
    setup = json.loads(load(token, "setup.json"))
    require(setup["sha"] == expected and setup["token"] == token)
    require(setup["synthetic"] is True and setup["desktop_dc"] is False and setup["system_clipboard"] is False)
    require(re.fullmatch(r"[0-9A-F]{64}", setup["manifest"]))
    lines = load(token, "events.txt").decode("ascii").splitlines()
    require(lines.pop(0) == "guard blocked 18")
    child = {}
    if lines[0].startswith("children "):
        for dpi in DISPLAYS:
            t, scale, state, *rgb = lines.pop(0).split()
            require(t == "children" and int(scale) == dpi and state in ("true", "false"))
            child[dpi] = (state == "true", bytes(map(int, rgb)))
    source = lines.pop(0)
    if child:
        good = all(accepted for accepted, _ in child.values())
        require(source == ("pixels child-client" if good else "pixels gdi-composite child-omission"))
    else:
        require(source in ("pixels gdi-composite create-window", "pixels gdi-composite alpha"))
    ref = reference()
    reports = []
    for dpi in DISPLAYS:
        prefix, scale, negative, *flags = lines.pop(0).split()
        require(prefix == "selected" and int(scale) == dpi and negative in ("true", "false") and flags == ["true"] * 3)
        counts = {"dpi": dpi, "negative": negative == "true"}
        for label, pixels in ref.items():
            actual = image(token, f"{dpi}-{label}", 360 if label == "back" else WIDTH)
            if label == "drag":
                require(mismatches(actual, pixels) == 0)
            else:
                require(actual == pixels)
            counts[label] = {"visible": actual[3::4].count(255), "sha256": sha256(actual).hexdigest()}
        if child:
            first = image(token, f"{dpi}-children")
            bad = mismatches(first, ref["drag"])
            off = (123 * WIDTH + 90) * 4
            require(child[dpi] == (not bad, first[off:off + 3]))
            if not bad and source == "pixels child-client":
                require(first == actual)
            counts["child_mismatches"] = bad
        reports.append(counts)
    missing = finish(token, lines, "passed")
    return {"token": token, "sha": expected, "source": source, "gap_pixels": missing,
            "physical_hits": 18, "screens": reports}


def finish(token, lines, ending):
    parts = []
    while lines[0].startswith("clip "):
        parts.append(tuple(map(int, lines.pop(0).split()[1:])))
    name, count, missing = lines.pop(0).split()
    require(name == "seam" and int(count) == len(parts))
    if parts:
        require(image(token, "seam", 104, 84) == seam(parts, int(missing)))
    else:
        require(missing == "0")
    require(lines == ["order disjoint true", "order overlap false",
                      "moved far true", "moved near false", "moved front false",
                      "inconsistent 1 recovered", ending])
    return int(missing)


def pair_counts(actual, expected):
    """Classify missing translucent children separately from unknown pixels."""
    wrong = mismatches(actual, expected)
    omitted = 0
    for y in range(92, 184):
        for x in range(58, 232):
            i = (y * WIDTH + x) * 4
            base = FRONT if x >= 148 and y < 178 else BACK
            omitted += actual[i:i + 4] == base
    require(0 <= omitted <= wrong <= WIDTH * HEIGHT)
    return wrong, omitted


def pair_sample(token, fields, expected):
    _, dpi, path, state, *counts = fields
    name = f"{dpi}-pair-{path}"
    if state == "sample":
        raw = image(token, name)
        wrong, omitted = pair_counts(raw, expected)
        require(counts == [str(wrong), str(omitted)] and wrong == omitted)
        return {"result": "matched" if not wrong else "child-omission",
                "checked_pixels": WIDTH * HEIGHT, "mismatches": wrong,
                "missing_glass": omitted, "sha256": sha256(raw).hexdigest()}
    # Never accept orphan images or a report asserting success without pixels.
    try:
        load(token, name + ".png")
    except FileNotFoundError:
        pass
    else:
        raise ValueError("unexpected readback")
    if state == "unavailable":
        require(path == "wgc" and counts == ["wgc-unsupported"])
        return {"result": "unavailable", "reason": counts[0], "checked_pixels": 0}
    if state == "failed":
        require(len(counts) == 1 and re.fullmatch(path + r"-[a-z-]{1,28}", counts[0])
                and counts[0] != "wgc-unsupported")
        return {"result": "failed", "reason": counts[0], "checked_pixels": 0}
    require(state == "withheld" and len(counts) == 2 and all(n.isdecimal() for n in counts))
    wrong, omitted = map(int, counts)
    require(0 <= omitted < wrong <= WIDTH * HEIGHT and omitted <= 16008)
    return {"result": "withheld", "reported_mismatches": wrong,
            "reported_missing_glass": omitted, "checked_pixels": 0}


def verify_pair(token, digest):
    require(re.fullmatch(r"[0-9A-F]{64}", digest))
    setup = json.loads(load(token, "setup.json"))
    require(setup["sha"] == digest and setup["token"] == token and setup["layer_pair"] is True)
    require(setup["synthetic"] is True and setup["desktop_dc"] is False and setup["system_clipboard"] is False)
    require(re.fullmatch(r"[0-9A-F]{64}", setup["manifest"]))
    events = load(token, "events.txt").decode("ascii").splitlines()
    require(len(events) == 5 and events[-1] == "pair retired")
    expected = reference()["drag"]
    screens = []
    for dpi in DISPLAYS:
        row = {"dpi": dpi}
        for method in ("gdi", "wgc"):
            fields = events.pop(0).split()
            require(fields[:3] == ["pair", str(dpi), method])
            row[method] = pair_sample(token, fields, expected)
        screens.append(row)
    return {"token": token, "sha": digest, "source": "own-parent-card",
            "desktop_dc": False, "monitor_composition": "not-tested",
            "gdi_matched": all(s["gdi"]["result"] == "matched" for s in screens),
            "wgc_matched": all(s["wgc"]["result"] == "matched" for s in screens),
            "screens": screens}


def selected(token, name, row, lines, expected):
    labels = ("back", "both", "restored", "drag")
    if row["result"] != "matched":
        # No synthesized or substituted output is admissible on a failed path.
        for label in labels:
            try:
                load(token, f"{name}-{label}.png")
            except FileNotFoundError:
                continue
            raise ValueError("unexpected selection for failed source")
        return
    fields = lines.pop(0).split()
    require(len(fields) == 6 and fields[:2] == ["selected", name] and
            fields[2] in ("true", "false") and fields[3:] == ["true"]*3)
    row["negative"] = fields[2] == "true"
    for label in labels:
        source = "back" if label == "restored" else label
        width = 360 if source == "back" else WIDTH
        actual = image(token, f"{name}-{label}", width)
        if label == "drag":
            # Even within the allowed +/-1 glass rounding, a drag must keep
            # the same bytes returned by this specific native readback.
            require(mismatches(actual, expected["drag"]) == 0 and
                    sha256(actual).hexdigest() == row["sha256"])
        else:
            require(actual == expected[source])
        row[label] = actual[3::4].count(255)


def verify_scene(token, digest):
    require(re.fullmatch(r"[0-9A-F]{64}", digest))
    setup = json.loads(load(token, "setup.json"))
    require(set(setup) == {"token", "sha", "manifest", "synthetic", "desktop_dc",
                           "system_clipboard", "layer_scene", "print_flags"})
    require(setup["sha"] == digest and setup["token"] == token and setup["layer_scene"] is True
            and setup["synthetic"] is True and setup["desktop_dc"] is False
            and setup["system_clipboard"] is False and type(setup["print_flags"]) is int
            and setup["print_flags"] == 3 and re.fullmatch(r"[0-9A-F]{64}", setup["manifest"]))
    lines = load(token, "events.txt").decode("ascii").splitlines()
    require(lines.pop(0) == "guard blocked 18")
    expected = reference()
    screens = []
    for dpi in DISPLAYS:
        row = {"dpi": dpi}
        for method in ("wgc", "print"):
            fields = lines.pop(0).split()
            require(fields[:3] == ["pair", str(dpi), method])
            row[method] = pair_sample(token, fields, expected["drag"])
        screens.append(row)
    require(lines.pop(0) == "pair retired" and lines.pop(0) == "scene stable 14")
    for row in screens:
        for method in ("wgc", "print"):
            selected(token, f"{row['dpi']}-{method}", row[method], lines, expected)
        if "negative" in row["wgc"] and "negative" in row["print"]:
            require(row["wgc"]["negative"] == row["print"]["negative"])
    gap = finish(token, lines, "scene retired")
    return {"token": token, "sha": digest, "source": "own-parent-card",
            "desktop_dc": False, "monitor_composition": "not-tested",
            "top_level_pixels": "not-tested", "physical_hits": 18,
            "seam_source": "opaque-clients", "gap_pixels": gap,
            "wgc_matched": all(s["wgc"]["result"] == "matched" for s in screens),
            "print_matched": all(s["print"]["result"] == "matched" for s in screens),
            "screens": screens}


def controls():
    # Cheap rejection controls with no screen access, files or subprocesses.
    require(tinted(BACK) == b"\x77\x5b\x93\xff" and tinted(FRONT) == b"\xdf\x6d\x51\xff")
    require(PAPER == bytes((35, 50, 74, 255)))
    plane = bytearray(WIDTH * HEIGHT * 4)
    plane[3::4] = b"\xff" * (WIDTH * HEIGHT)
    sample = plane.copy()
    sample[(123 * WIDTH + 90) * 4] = 1
    sample[(123 * WIDTH + 93) * 4] = 2
    sample[(123 * WIDTH + 92) * 4 + 3] = 254
    sample[0] = 1
    require(mismatches(sample, plane) == 3)
    expected = reference()["drag"]
    changed = expected.copy()
    require(pair_counts(changed, expected) == (0, 0))
    for y in range(92, 184):
        for x in range(58, 232):
            i = (y * WIDTH + x) * 4
            changed[i:i + 4] = FRONT if x >= 148 and y < 178 else BACK
    require(pair_counts(changed, expected) == (16008, 16008))
    changed[0] ^= 1
    require(pair_counts(changed, expected) == (16009, 16008))
    changed = expected.copy()
    center = (123 * WIDTH + 90) * 4
    changed[center] += 1
    require(pair_counts(changed, expected) == (0, 0))
    changed[center] += 1
    require(pair_counts(changed, expected) == (1, 0))
    changed[center:center + 4] = expected[center:center + 4]
    changed[center + 3] -= 1
    require(pair_counts(changed, expected) == (1, 0))
    parts = [(0, 0, 52, 84), (52, 42, 104, 84)]
    require(seam(parts, 2184)[3::4].count(0) == 2184)
    for invalid in ([parts[0], (51, 42, 103, 84)], [(1, 0, 52, 84), parts[1]]):
        try:
            seam(invalid, 2184)
        except ValueError:
            continue
        raise ValueError("bad seam accepted")
    return {"checked": True}


if __name__ == "__main__":
    try:
        if sys.argv[1:] == ["--check"]:
            result = controls()
        else:
            flag, token, digest = sys.argv[1:]
            checker = {"--verify": verify, "--layer-pair": verify_pair, "--layer-scene": verify_scene}
            result = checker[flag](token, digest)
        print(json.dumps(result, separators=(",", ":")))
    except (ValueError, OSError, TypeError, AttributeError, RecursionError, IndexError, KeyError,
            OverflowError, zlib.error, struct.error):
        sys.exit("Invalid or incomplete occlusion evidence")
