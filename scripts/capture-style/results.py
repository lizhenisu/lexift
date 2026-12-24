"""Recheck saved synthetic evidence without opening the application or any profile."""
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


ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("document", ROOT / "scripts/scrolling/check.py")
DOCUMENT = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(DOCUMENT)
PNG = DOCUMENT.PNG
PICTURE_SPEC = importlib.util.spec_from_file_location("image_reference", ROOT / "scripts/picture-ui/pixels.py")
PICTURE = importlib.util.module_from_spec(PICTURE_SPEC)
PICTURE_SPEC.loader.exec_module(PICTURE)
STATIC_SPEC = importlib.util.spec_from_file_location("static_history", Path(__file__).with_name("static_history.py"))
STATIC = importlib.util.module_from_spec(STATIC_SPEC)
STATIC_SPEC.loader.exec_module(STATIC)
SEAM_SPEC = importlib.util.spec_from_file_location("replay_seam", Path(__file__).with_name("replay_seam.py"))
SEAM = importlib.util.module_from_spec(SEAM_SPEC)
SEAM_SPEC.loader.exec_module(SEAM)
LIMITS_SPEC = importlib.util.spec_from_file_location("replay_limits", Path(__file__).with_name("replay_limits.py"))
LIMITS = importlib.util.module_from_spec(LIMITS_SPEC)
LIMITS_SPEC.loader.exec_module(LIMITS)


def require(condition):
    if not condition:
        raise ValueError("incomplete synthetic evidence")


def read(folder, stamp, leaf):
    require(folder in {"style", "save-preview"} and re.fullmatch(r"[0-9]{8}T[0-9]{6}\.[0-9]{7}Z", stamp))
    require(re.fullmatch(r"[a-z0-9-]+\.(?:jsonl?|png)", leaf))
    path = ROOT
    for name in ("target", "m10", folder, "ui", stamp, leaf):
        path /= name
        info = path.lstat()
        require(not stat.S_ISLNK(info.st_mode))
        require(not getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT)
        if name != leaf:
            require(stat.S_ISDIR(info.st_mode))
    require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and 0 < info.st_size <= 8 * 1024 * 1024)
    with path.open("rb") as source:
        require(os.path.samestat(info, os.fstat(source.fileno())))
        raw = source.read(info.st_size + 1)
    require(len(raw) == info.st_size)
    return raw


def decode(raw, *, full_window=False):
    # Client readbacks and exported shapes are non-interlaced RGBA.
    require(raw[:8] == PNG.SIGNATURE)
    stream = bytearray()
    width = height = 0
    position = 8
    while True:
        n, tag = struct.unpack_from(">I4s", raw, position)
        end = position + 8 + n
        content = raw[position + 8:end]
        require(zlib.crc32(tag + content) == struct.unpack_from(">I", raw, end)[0])
        if position == 8:
            require(tag == b"IHDR" and n == 13 and content[8:] == bytes((8, 6, 0, 0, 0)))
            width, height = struct.unpack_from(">II", content)
            if full_window:
                require(1860 <= width and 1080 <= height and width * height <= 4194304)
            else:
                require(0 < width <= 1400 and 0 < height <= 1100)
        elif tag == b"IDAT":
            stream.extend(content)
        elif tag == b"IEND":
            require(n == 0 and end + 4 == len(raw))
            break
        else:
            require(tag[0] >= 97)
        position = end + 4
    stride = width * 4
    size = (stride + 1) * height
    reader = zlib.decompressobj()
    data = reader.decompress(stream, size + 1)
    require(len(data) == size and reader.eof and not reader.unused_data)
    previous = bytearray(stride)
    output = bytearray()
    for offset in range(0, size, stride + 1):
        row = bytearray(data[offset + 1:offset + 1 + stride])
        method = data[offset]
        if method:
            for i, value in enumerate(row):
                left = row[i - 4] if i >= 4 else 0
                corner = previous[i - 4] if i >= 4 else 0
                row[i] = (value + PNG.predictor(method, left, previous[i], corner)) & 255
        output.extend(row)
        previous = row
    return width, height, output


def single(rows, name):
    (only,) = (row for row in rows if row["test"] == name)
    return only


def replay(stamp, dpi, rows):
    current, other = (("57724F", "584676") if dpi == 120 else ("C27334", "24465B"))
    mask = None
    total = 0
    for step in ("oldest", "mask", "newest", "mixed", "fresh"):
        key = f"{dpi}-frame-{step}"
        w, h, rgba = decode(read("style", stamp, key + ".png"))
        source = bytes.fromhex(other if step in {"newest", "mixed"} else current)
        total += w * h
        if step in {"oldest", "newest"}:
            require((w, h) == ((360, 184) if step == "oldest" else (278, 163)))
            require(rgba == (source + b"\xff") * (w * h))
            continue
        require(abs(w - 400) <= 10 and abs(h - 260) <= 10)
        alpha = rgba[3::4]
        if mask is None:
            mask = (w, h, alpha)
        require(mask == (w, h, alpha))
        require(alpha[30 * w + 30] == 255 and not alpha[66 * w + 64] and not alpha[(h - 35) * w + w - 35])
        proof = single(rows, key)
        opaque = alpha.count(255)
        partial = len(alpha) - opaque - alpha.count(0)
        require(partial >= 15 and opaque > w * h * 0.4)
        require((proof["opaque"], proof["partial"], proof["pixels"]) == (opaque, partial, w * h))
        for index, a in enumerate(alpha):
            if a == 255:
                require(rgba[index * 4:index * 4 + 3] == source)
            elif a:
                value = rgba[index * 4:index * 4 + 3]
                require(all(abs(actual - target) * a <= 255 for actual, target in zip(value, source, strict=True)))
    limits = [(row["key"], row["shift"]) for row in rows if row.get("boundary") and row["unchanged"]]
    require(limits == [(82, False), (82, True), (188, False), (190, False), (116, False), (82, False), (188, False)])
    require(any(r.get("repeat_ignored") and r["drag_ignored"] and r["normal_advanced"] for r in rows))
    require(any(r.get("empty_after_restart") and r["cancel_excluded"] and r["distinct_sources"] for r in rows))
    return {"pixels": total, "opaque": opaque, "partial": partial, "edges": len(limits)}


def window_mask(w, h, dpi, rgba, fill):
    # The isolated card has a white text patch with system-rasterized
    # glyphs. Check its alpha, margins and exact stability separately.
    tw, th = ((n * dpi + 48) // 96 for n in (440, 102))
    left, top = (w - tw) // 2, (h - th) // 3
    require(left > 670 and top > 321)
    plain = fill * w
    label = bytearray()
    for y in range(h):
        actual = rgba[y * 4 * w:(y + 1) * 4 * w]
        if 231 <= y < 321:
            line = bytearray(plain)
            line[729 * 4:849 * 4] = bytes(120 * 4)
            if 258 <= y < 284:
                line[765 * 4:801 * 4] = fill * 36
            require(actual == line)
        elif top <= y < top + th:
            right = left + tw
            require(actual[:4 * left] == plain[:4 * left] and actual[4 * right:] == plain[4 * right:])
            patch = actual[left * 4:right * 4]
            require(patch[:8] == patch[-8:] == b"\xff" * 8 and patch[3::4].count(255) == tw)
            label.extend(patch)
        else:
            require(actual == plain)
    require(label[::4].count(0) > 25 and rgba[3::4].count(0) == 10800 - 936)
    return sha256(label).digest()


def freehand_mask(w, h, rgba, fill):
    require(400 <= w <= 424 and abs(h - 205) <= 12)
    alpha = rgba[3::4]
    require(alpha[90 * w + 100] == alpha[91 * w + 315] == 0)
    require(alpha[99 * w + 32] == alpha[78 * w + 360] == 255)
    require(50000 <= alpha.count(255) <= 61200 and alpha.count(0) >= 18000)
    for i, a in enumerate(alpha):
        pixel = rgba[4 * i:4 * i + 4]
        if a == 255:
            require(pixel == fill)
        elif a == 0:
            require(pixel == bytes(4))
        else:
            require(all(abs(pixel[c] - fill[c]) * a <= 255 for c in range(3)))
    return sha256(alpha).digest()


def replay_shapes(stamp, dpi, rows):
    source = single(rows, f"{dpi}-shaped-source")
    require(source["displays"] == 2 and re.fullmatch("[A-F0-9]{64}", source["sha256"]))
    colors = ("584676", "57724F") if dpi == 120 else ("24465B", "C27334")
    total = 0
    for shape in ("freehand", "windows"):
        renders = []
        for step in ("original", "live", "frozen"):
            key = f"{dpi}-{shape}-{step}"
            proof = single(rows, key)
            color = colors[int(step == "live")]
            require(proof["palette"] == "#" + color and proof["hole"] and proof["island"])
            require(re.fullmatch("[A-F0-9]{64}", proof["output"]))
            window = shape == "windows"
            w, h, rgba = decode(read("style", stamp, key + ".png"), full_window=window)
            require(proof["extent"] == [w, h])
            fill = bytes.fromhex(color) + b"\xff"
            extra = (window_mask(w, h, dpi, rgba, fill) if window else freehand_mask(w, h, rgba, fill))
            renders.append(((w, h, extra, sha256(rgba[3::4]).digest()), sha256(rgba).digest(), proof["output"]))
            total += w * h
        require(renders[0] == renders[2] and renders[0][0] == renders[1][0])
        require(renders[0][1] != renders[1][1] and renders[0][2] != renders[1][2])
    return {"outputs": 6, "pixels": total, "window_hole": 9864, "source": source["sha256"]}


def mask_controls():
    fill = bytes((36, 70, 91, 255))

    def box(data, width, x, y, w, h, pixel):
        start = 4 * (x + y * width)
        for _ in range(h):
            data[start:start + 4 * w] = pixel * w
            start += 4 * width

    free = bytearray(414 * 205 * 4)
    box(free, 414, 0, 0, 290, 205, fill)
    box(free, 414, 60, 44, 90, 98, bytes(4))
    box(free, 414, 332, 35, 82, 104, fill)
    freehand_mask(414, 205, free, fill)
    panel = bytearray(fill) * (1920 * 1080)
    box(panel, 1920, 740, 326, 440, 102, bytes([255]) * 4)
    box(panel, 1920, 945, 366, 30, 12, bytes((0, 0, 0, 255)))
    box(panel, 1920, 729, 231, 120, 90, bytes(4))
    box(panel, 1920, 765, 258, 36, 26, fill)
    window_mask(1920, 1080, 96, panel, fill)
    box(panel, 1920, 765, 258, 1, 1, bytes(4))
    box(free, 414, 100, 90, 1, 1, fill)
    for validation, args in (
        (window_mask, (1920, 1080, 96, panel, fill)),
        (freehand_mask, (414, 205, free, fill)),
    ):
        try:
            validation(*args)
        except ValueError:
            continue
        raise ValueError("mask change accepted")


def shared(dpi, rows):
    axis = "Horizontal" if dpi == 120 else "Vertical"
    outputs = [r for r in rows if "position" in r]
    require([r["position"] for r in outputs] == list(range(1, 7)))
    choices = (True, False, False, False, True, True)
    offsets = ((97, 97), (240, 379), (482, 482), (240, 361), (240, 361), (537, 537))
    total = 0
    for row, first, (start, end) in zip(outputs, choices, offsets, strict=True):
        require(row["first_folder"] is first and (row["axis"], row["offset"], row["last"]) == (axis, start, end))
        DOCUMENT.configure(axis, start, end)
        require(row["pixels"] == PNG.WIDTH * PNG.HEIGHT)
        total += row["pixels"]
        digest = sha256()
        for y in range(PNG.HEIGHT):
            digest.update(b"".join(PNG.expected(x, y) for x in range(PNG.WIDTH)))
        require(digest.hexdigest() == row["rgba"])
    origins = single(rows, f"{dpi}-shared-origins")
    require((origins["actual_origins"], origins["captures"], origins["long_images"], origins["outputs"]) == (4, 2, 2, 5))
    end = single(rows, f"{dpi}-shared-folder")
    require(end["one_host"] == 5 and end["total"] == 6 and end["restart"] and end["editor_changed"])
    frame = single(rows, f"{dpi}-shared-origins/fit")
    require(frame["source"] == ([571, 380] if dpi == 120 else [450, 501]))
    require(frame["fit"]["edges"] == 4 and frame["fit"]["border_samples"] > 0)
    return {"pixels": total, "outputs": 6, "origins": 4}


def fitted_png(stamp, name, fit):
    width, height, pixels = decode(read("style", stamp, name + ".png"))
    x, y, w, h = (fit[key] for key in ("x", "y", "width", "height"))
    require(fit["edges"] == 4 and fit["border_samples"] > 0)
    require(0 < x < x + w < width and 0 < y < y + h < height)
    data = b"".join(pixels[(line * width + x) * 4:(line * width + x + w) * 4]
                    for line in range(y, y + h))
    require(len(data) == 4 * w * h and len(set(data[0::4])) > 95)
    return (w, h, sha256(data).digest())


def check_icon(selection, actions):
    (icon,) = [r["checks"] for r in actions if r["action"] == "notification"]
    (popup,) = [r["checks"] for r in actions if r["action"] == "popup"]
    require(icon["input"] == popup["input"] == selection["input"] == "right")
    require(icon["dpi"] in (96, 120) and popup["dpi"] == selection["menu_dpi"] in (96, 120))
    require(popup["labels"] == 14 and popup["shortcutVisible"] is True)
    require(selection["action"] == "tray-history.images" and selection["menu_closed"] is True)
    require(selection["unseeded"] is True and selection["native_dpi"] in (96, 120))


def tray_history(stamp, dpi, rows):
    panel = f"{dpi}-shared-origins"
    frame = single(rows, panel + "/fit")
    order = single(rows, panel + "/ordered")
    require(order["origins"] == 4 and re.fullmatch("[A-F0-9]{64}", order["ordered"]))
    reference = fitted_png(stamp, panel, frame["fit"])
    events = [json.loads(line) for line in read("style", stamp, "tray.jsonl").splitlines()]
    for restart in (False, True):
        name = f"{dpi}-shared-tray" + ("-restart" if restart else "")
        actions = [r for r in events if r["test"] == name]
        selection = single(rows, name + "/selection")
        check_icon(selection, actions)
        actual = single(rows, name + "/fit")
        require(actual["dpi"] == dpi and actual["origins"] == (1 if restart else 4))
        require(actual["source"] == ([450, 380] if restart else frame["source"]))
        require(re.fullmatch("[A-F0-9]{64}", actual["ordered"]))
        picture = fitted_png(stamp, name, actual["fit"])
        if restart:
            require(actual["ordered"] != order["ordered"] and picture != reference)
        else:
            require(actual["ordered"] == order["ordered"] and picture == reference)
        returned = single(rows, name)
        require(returned["restart"] is restart)
        require(all(returned[key] is True for key in ("reopened", "clean", "preserved")))
    return {"tray_menus": 2, "same_preview_pixels": reference[0] * reference[1], "after_restart": 1}


def check_long_frame(horizontal, phase, w, h, rgba):
    dx, dy = PNG.WIDTH - w, PNG.HEIGHT - h
    require(len(rgba) == w * h * 4)
    if phase == "cut":
        require((dy if horizontal else dx) == 0 and 78 <= dx + dy <= 82)
    else:
        require(phase == "restored" and dx == 0 and dy == 0)
    for y in range(h):
        source = b"".join(PNG.expected(x + dx, y + dy) for x in range(w))
        require(rgba[4 * y * w:4 * (y + 1) * w] == source)


def long_crop(stamp, dpi, rows):
    horizontal = dpi == 120
    DOCUMENT.configure("Horizontal" if horizontal else "Vertical", 240, 361)
    proof = single(rows, f"{dpi}-long-roundtrip")
    require(proof["clean"] is True and proof["stable_id"] is True)
    require((proof["origins"], proof["reopened"]) == (4, 2))
    total = 0
    for phase in ("cut", "restored"):
        name = f"{dpi}-long-{phase}"
        w, h, rgba = decode(read("style", stamp, name + ".png"))
        row = single(rows, name)
        dx, dy = PNG.WIDTH - w, PNG.HEIGHT - h
        require(row["offset"] == [dx, dy] and row["extent"] == [w, h])
        require(row["pixels"] == w * h and row["decoder"] == "GDI+")
        check_long_frame(horizontal, phase, w, h, rgba)
        total += w * h
    return {"expanded": [PNG.WIDTH, PNG.HEIGHT], "history_outputs": 2, "history_pixels": total}


def screen_region(stamp, record, name):
    w, h, rgba = decode(read("save-preview", stamp, name + ".png"))
    x, y, width, height = record["region"]
    require(0 <= x < x + width <= w and 0 <= y < y + height <= h)
    digest = sha256()
    for i in range(y, y + height):
        start = (i * w + x) * 4
        line = rgba[start:start + 4 * width]
        line[::4], line[2::4] = line[2::4], line[::4]
        digest.update(line)
    require(record["screen_bgra"] == digest.hexdigest().upper())
    return width, height


def viewport(stamp, tag, rows):
    states = []
    for step in ("center", "panned", "cancel", "close", "retry"):
        record = single(rows, f"{tag}/viewport/{step}")
        width, height = screen_region(stamp, record, f"{tag}-viewport-{step}")
        require(width * height == record["pixels"])
        states.append((record["screen_bgra"], record["region"], record["zoom"]))
    require(states[0][0] != states[1][0] and states[0][1:] == states[1][1:])
    require(all(value == states[1] for value in states[2:]))
    result = single(rows, f"{tag}/viewport/decode-half")
    require((result["width"], result["height"]) == (200, 120))
    require(result["rgba"] == "aaacf46b2895be9f3c54bcd8de38ec26b53d3eeab4ee7828e3bd65b06209735c")
    return {"zoom": states[1][2], "pixels": width * height, "restored": 3}


def edited(stamp, tag, rows):
    key = f"{tag}/edited"
    final = single(rows, key)
    require(all(final[k] is True for k in ("rotated", "inverted", "object_retained", "hidden_retained",
                                           "removed", "undo", "redo", "browsing", "retired_during_export",
                                           "editor_survives", "unsaved_ignored")))
    proof = single(rows, key + "/retained")
    require(proof["new_origin_count"] == 1 and all(proof[k] is True for k in (
        "same_output", "reopened", "unchanged_on_close")))
    states = []
    for step in ("before", "unsaved", "reopened"):
        row = single(rows, f"{key}/object-{step}")
        require(screen_region(stamp, row, f"{tag}-edited-{step}") == (128, 108))
        states.append(row["screen_bgra"])
    require(states[0] != states[1] and states[0] == states[2])
    for phase in ("visible", "retained", "unchanged"):
        raw = read("save-preview", stamp, f"{tag}-edited-{phase}.png")
        require(sha256(raw).hexdigest().upper() == proof["sha256"])
        w, h, rgba = decode(raw)
        require((w, h) == (240, 400))
    changed = 0
    for y in range(400):
        for x in range(240):
            r, g, b, a = PICTURE.source(y, 239 - x)
            source = bytes((255 - r, 255 - g, 255 - b, a)) if a else bytes(4)
            i = 4 * (240 * y + x)
            if rgba[i:i + 4] != source:
                require(62 <= x <= 178 and 160 <= y <= 240)
                changed += 1
    strokes = [r for r in rows if r["test"] == key + "/stroke"]
    require([r["reopened"] for r in strokes] == [False, True])
    require(changed > 250 and all(r["changed"] == changed and r["checked"] == 96000 for r in strokes))
    return {"pixels": 96000, "changed": changed, "identical_exports": 3, "viewports": len(states)}


def check_crop(w, h, rgba):
    require(h == 240 and (w == 400 or 318 <= w <= 322))
    require(len(rgba) == w * h * 4)
    for y in range(h):
        row = b"".join(PICTURE.source(x, y) for x in range(400 - w, 400))
        require(rgba[4 * w * y:4 * w * (y + 1)] == row)
    alpha = rgba[3::4]
    require(alpha.count(0) == 6400 and alpha.count(128) == (4800 if w == 400 else 0))
    return sha256(rgba).digest()


def crop_history(stamp, tag, rows):
    key = tag + "/crop-history"
    proof = single(rows, key)
    require(proof["outputs"] == 4 and all(proof[name] is True for name in (
        "one_origin", "reset_cancelled", "discarded_undo", "undo_redo", "original_intact")))
    results = []
    for phase in ("cropped", "reopened", "expanded", "redone"):
        entry = single(rows, key + "/" + phase)
        w, h, rgba = decode(read("save-preview", stamp, f"{tag}-{phase}.png"))
        require(entry["decoder"] == "GDI+" and entry["width"] == w and entry["height"] == h)
        require(entry["offset"] == 400 - w and entry["verified_pixels"] == w * h)
        require(entry["transparent"] == 6400 and entry["partial"] == (4800 if w == 400 else 0))
        results.append((w, check_crop(w, h, rgba)))
    require(results[0] == results[1] and results[2] == results[3])
    require(results[0][0] < 400 and results[2][0] == 400)
    for step in ("original", "source-after"):
        source = single(rows, key + "/" + step)
        require(source["file"] == "fixture" and source["operation"] == "source")
        require(source["full_rgba"] == results[2][1].hex())
    for step in ("draft", "reset-cancel", "reset-apply"):
        frame = single(rows, key + "/" + step)
        require(frame["capture"] == f"{tag}-crop-{step}")
        require(frame["blue"] > 0 and frame["green"] > 0)
    return {"from_width": results[0][0], "to_width": 400, "outputs": 4,
            "pixels": sum(w * 240 for w, _ in results)}


def verify_reuse(stamp, suite, dpi, rows, same):
    require(type(same) is bool)
    key = f"{dpi}-{suite}"
    w, h, sample = decode(read("style", stamp, key + "-seed.png"))
    color = bytes.fromhex("584676FF" if dpi == 120 else "24465BFF")
    require((w, h) == (360, 184) and sample == color * w * h)
    moved = single(rows, key + "-return")
    require(moved["manager"] is (suite == "manager-reuse"))
    require(moved["same"] is same and moved["requested"] == dpi)
    require(moved["started"] == (dpi if same else 216 - dpi))
    require(moved["previous_seen"] is False and moved["previous"] is same)
    require(all(moved[name] is True for name in ("retired", "current", "card", "reused")))
    done = single(rows, key + "-end")
    require(done["clipboard"] is False and done["unchanged"] is True and done["cancelled"] is True)
    order = [json.loads(line) for line in read("style", stamp, "handoff.jsonl").splitlines()]
    roles = [value["role"] for value in order if value["test"] == key + "-transfer"]
    require(1 <= len(roles) <= 32 and roles[-1] == "host")
    require(set(roles) <= {"none", "host", "current", "view"})
    require(("current" in roles) is moved["target_seen"])
    return {"same_source": same, "returned": True, "unchanged": w * h, "sequence": roles}


def verify_rejections(tag, checks, shell):
    root = tag + "/blocked-history/"
    items = {v["test"][len(root):]: v for v in checks if v.get("test", "").startswith(root)}
    lanes = ("seed", "panel", "tray", "retry", "tray-retry")
    order = [label + "/ui" for label in lanes[:1]]
    for label in lanes[1:]:
        if label == "retry":
            order.append("return")
        if label in ("tray", "tray-retry"):
            order.append(label + "/preflight")
        order.extend((label + "/ui", label + "/sqlite"))
    order.append("summary")
    require([v["test"][len(root):] for v in checks if v.get("test", "").startswith(root)] == order)
    for phase in ("return", "summary"):
        require(items[phase] == dict(test=root + phase, file="fixture", operation="source",
                                    full_rgba="6546da50d44be2566dd44bbd57f7de0dab710973b6d13fe98ed3c750c095f943"))
    for label in lanes:
        busy = label in ("panel", "tray")
        state = items[label + "/ui"]
        require(state["blocked"] is busy and state["preview"] is busy)
        require(state["editor"] is True and state["opened"] is not busy)
        if label == "seed":
            continue
        record = items[label + "/sqlite"]
        require(record["blocked"] is busy and record["rows"] == 1 and record["verified"] is True)
        require(record["system_clipboard"] is False and record["unchanged"] is busy)
        require(record["file_changes"] == int(not busy) and record["timestamp_advanced"] is not busy)
        if label in ("tray", "tray-retry"):
            start = items[label + "/preflight"]
            require(start["running"] is True and start["notification_host"] is True and
                    start["owned_foreground"] is True and start["existing_browser"] is False and
                    type(start["overflow"]) is bool)
            actions = [v for v in shell if v["test"] == root + label
                       and v["action"] in ("notification", "popup")]
            require([v["action"] for v in actions] == ["notification", "popup"])
            icon, menu = (v["checks"] for v in actions)
            require(icon["input"] == menu["input"] == "right")
            require(icon["dpi"] == menu["dpi"] and menu["dpi"] in (96, 120))
            require(menu["labels"] == 14 and menu["shortcutVisible"] is True)
    return dict(blocked=2, accepted=3, retry_writes=2, tray=2)


def verify_availability(stamp, suite, dpi, rows):
    key = f"{dpi}-{suite}"
    w, h, image = decode(read("style", stamp, key + "-origin.png"))
    color = bytes.fromhex("584676FF" if dpi == 120 else "24465BFF")
    require((w, h) == (360, 184) and image == color * w * h)
    opening = single(rows, key + "-panel")
    require(all(opening[flag] is True for flag in ("owner", "companion", "panel")))
    after = single(rows, key + "-after")
    require(all(after[flag] is True for flag in ("owner", "companion", "panel_retired")))
    busy = suite == "history-ink-output"
    require(after["opened"] is not busy and after["history_active"] is not busy and after["owner_active"] is busy)
    end = single(rows, key + "-done")
    require(end["clipboard"] is False)
    if busy:
        require(end["retry"] is True and end["records"] == 1 and end["cancelled"] is True)
        return dict(denied=True, retry=True, retained=w * h)
    require(end["restored"] is True and end["deleted"] is True)
    require(single(rows, key + "-actions")["disabled"] == 4)
    width, height, output = decode(read("style", stamp, key + "-resumed.png"))
    require((width, height) == (605, 335))
    ink = STATIC.stroke(output, width, height, color, (80, 75, 325, 201), 2100, 4800)
    return dict(browsed=True, deleted=True, ink=ink, output=width * height)


def verify(suite, expected, stamp):
    preview = suite in ("viewport", "crop-history", "edited", "blocked-history")
    shared_suite = suite in ("shared-folder", "tray-history", "long-crop")
    static = suite in ("history-static", "history-static-after")
    reuse = suite in ("history-reuse", "manager-reuse")
    availability = suite in ("history-browse", "history-ink-output")
    require(preview or shared_suite or static or reuse or availability
            or suite in ("replay", "replay-shapes", "replay-seam", "replay-limits", "history-ink-edit"))
    folder, config, key = (("save-preview", "session.json", "release_sha256") if preview
                           else ("style", "setup.json", "sha"))
    setup = json.loads(read(folder, stamp, config))
    require(setup["synthetic"] is True and setup["system_clipboard"] is False)
    require(setup["case"] == ("shared-folder" if shared_suite else "history-static" if static else suite))
    after = suite == "history-static-after"
    require(setup.get("ink_after_ocr", False) is after)
    if suite == "tray-history":
        require(setup.get("tray_history") is True)
    if suite == "long-crop":
        require(setup.get("long_crop") is True)
    require(re.fullmatch("[a-fA-F0-9]{64}", expected) and setup[key].upper() == expected.upper())
    checks = [json.loads(line) for line in read(folder, stamp, "checks.jsonl").splitlines()]
    require(json.loads(read(folder, stamp, "result.json"))["status"] == "passed")
    locales = setup.get("locales") or [setup["locale"]]
    displays = setup["dpi"]
    require(locales and displays and len(set(locales)) == len(locales) and len(set(displays)) == len(displays))
    if suite == "replay-limits":
        finished = json.loads(read(folder, stamp, "result.json"))
        require(len(locales) == 1 and len(checks) == 113 * len(displays))
        require(finished["outputs"] == 105 * len(displays))
        require((setup["annotation"],setup["external_keys"]) in (("Alt+A",[]),("Alt+F7",[65])))
        steps = [json.loads(line) for line in read(folder,stamp,"steps.jsonl").splitlines()]
        require(all(any(row["test"].startswith(f"{dpi}-") for dpi in displays) for row in steps))
    if suite == "replay-seam":
        result = json.loads(read(folder, stamp, "result.json"))
        require(len(locales) == 1 and len(checks) == 7 * len(displays) and result["outputs"] == 6 * len(displays))
    profiles = []
    for lang in locales:
        for dpi in displays:
            require(lang in ("en", "zh") and dpi in (96, 120))
            if suite == "viewport":
                result = viewport(stamp, f"{lang}-{dpi}", checks)
            elif suite == "edited":
                result = edited(stamp, f"{lang}-{dpi}", checks)
            elif suite == "crop-history":
                result = crop_history(stamp, f"{lang}-{dpi}", checks)
            elif suite == "blocked-history":
                shell = [json.loads(line) for line in read("save-preview", stamp, "tray.jsonl").splitlines()]
                result = verify_rejections(f"{lang}-{dpi}", checks, shell)
            else:
                rows = [r for r in checks if r["test"].startswith(f"{dpi}-")]
                if shared_suite:
                    result = shared(dpi, rows)
                elif reuse:
                    result = verify_reuse(stamp, suite, dpi, rows, setup["same_source"])
                elif availability:
                    result = verify_availability(stamp, suite, dpi, rows)
                elif suite == "replay-shapes":
                    result = replay_shapes(stamp, dpi, rows)
                elif suite == "replay-limits":
                    path = [r for r in steps if r["test"].startswith(f"{dpi}-")]
                    result = LIMITS.verify(dpi,rows,path,lambda name:read("style",stamp,name+".png"),decode)
                elif suite == "replay-seam":
                    result = SEAM.verify(dpi, rows, lambda name: read("style", stamp, name + ".png"),
                                         decode, STATIC.stroke)
                elif static or suite == "history-ink-edit":
                    def get(label, full=False, scale=dpi):
                        return decode(read("style", stamp, f"{scale}-{label}.png"), full_window=full)

                    if static:
                        if "ink_after_ocr" in setup:
                            order = single(rows, f"{dpi}-ink-order")
                            require(order["after_ocr"] is after and order["text_present"] is after)
                        result = STATIC.verify(dpi, rows, get)
                    else:
                        events = [json.loads(line) for line in read("style", stamp, "source-events.jsonl").splitlines()]
                        result = STATIC.verify_handoff(dpi, rows, get, events)
                else:
                    result = replay(stamp, dpi, rows)
                if setup.get("tray_history"):
                    require(shared_suite)
                    result.update(tray_history(stamp, dpi, rows))
                if setup.get("long_crop"):
                    require(shared_suite)
                    result.update(long_crop(stamp, dpi, rows))
            profiles.append(dict(locale=lang, dpi=dpi, **result))
    return dict(stamp=stamp, profiles=profiles)


def rejection_controls():
    tag = "en-96"
    rows = []
    shell = []
    for lane in ("seed", "panel", "tray", "retry", "tray-retry"):
        root = f"{tag}/blocked-history/{lane}"
        blocked = lane in ("panel", "tray")
        if lane == "retry":
            rows.append(dict(test=f"{tag}/blocked-history/return", file="fixture", operation="source",
                             full_rgba="6546da50d44be2566dd44bbd57f7de0dab710973b6d13fe98ed3c750c095f943"))
        if lane in ("tray", "tray-retry"):
            rows.append(dict(test=root + "/preflight", running=True, notification_host=True,
                             owned_foreground=True, existing_browser=False, overflow=blocked))
        rows.append(dict(test=root + "/ui", editor=True, preview=blocked, blocked=blocked, opened=not blocked))
        if lane != "seed":
            rows.append(dict(test=root + "/sqlite", rows=1, verified=True, blocked=blocked, unchanged=blocked,
                             system_clipboard=False, file_changes=int(not blocked), timestamp_advanced=not blocked))
        if lane in ("tray", "tray-retry"):
            shell.extend((dict(test=root, action="notification", checks=dict(input="right", dpi=120)),
                          dict(test=root, action="popup", checks=dict(input="right", dpi=120,
                                                                      labels=14, shortcutVisible=True))))
    rows.append(dict(rows[6], test=f"{tag}/blocked-history/summary"))
    require(verify_rejections(tag, rows, shell)["retry_writes"] == 2)
    for row, key, value in ((rows[2], "file_changes", 1), (rows[5], "timestamp_advanced", True),
                            (rows[8], "file_changes", 2), (rows[11], "verified", False),
                            (rows[3], "owned_foreground", False), (rows[9], "notification_host", False),
                            (rows[6], "full_rgba", "0"*64), (rows[12], "file", "other"),
                            (shell[-1]["checks"], "labels", 13), (shell[0]["checks"], "input", "left")):
        original = row[key]
        row[key] = value
        try:
            verify_rejections(tag, rows, shell)
        except ValueError:
            row[key] = original
            continue
        raise ValueError("invalid rejection evidence accepted")


def control():
    mask_controls()
    STATIC.controls()
    require(SEAM.controls(STATIC.stroke, decode) == 26)
    rejection_controls()

    def chunk(kind, value):
        return (struct.pack(">I", len(value)) + kind + value
                + struct.pack(">I", zlib.crc32(kind + value)))

    def image(width, data):
        header = struct.pack(">IIBBBBB", width, 2, 8, 6, 0, 0, 0)
        return PNG.SIGNATURE + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(data)) + chunk(b"IEND", b"")

    pixels = bytes((255, 12, 15, 125, 0, 14, 20, 255, 255, 12, 15, 125, 0, 14, 20, 255))
    raw = bytes((1, 255, 12, 15, 125, 1, 2, 5, 130, 4)) + bytes(8)
    encoded = image(2, raw)
    require(decode(encoded) == (2, 2, pixels))
    for bad in (image(1401, raw), image(2, raw + b"!"), encoded[:-1] + b"?", encoded + b"1"):
        try:
            decode(bad)
        except ValueError:
            continue
        raise ValueError("invalid PNG accepted")
    press = dict(action="notification", checks=dict(input="right", dpi=96))
    popup = dict(action="popup", checks=dict(input="right", dpi=96, labels=14, shortcutVisible=True))
    selection = dict(action="tray-history.images", menu_closed=True, unseeded=True,
                     input="right", menu_dpi=96, native_dpi=120)
    check_icon(selection, (press, popup))
    for target, signals in (
        (selection, [press, press, popup]),
        (selection, [popup]),
        (dict(selection, unseeded=False), [press, popup]),
        (dict(selection, action="tray-history.clipboard"), [press, popup]),
        (dict(selection, menu_dpi=120), [press, popup]),
    ):
        try:
            check_icon(target, signals)
        except ValueError:
            continue
        raise ValueError("invalid tray receipt accepted")
    for offset in (0, 80):
        width = 400 - offset
        sample = bytearray().join(
            b"".join(PICTURE.source(x, y) for x in range(offset, 400)) for y in range(240))
        check_crop(width, 240, sample)
        sample[3] = 255 if not offset else 0
        try:
            check_crop(width, 240, sample)
        except ValueError:
            continue
        raise ValueError("invalid crop accepted")
    for horizontal in (False, True):
        DOCUMENT.configure("Horizontal" if horizontal else "Vertical", 240, 361)
        w, h = PNG.WIDTH, PNG.HEIGHT
        full = b"".join(b"".join(PNG.expected(x, y) for x in range(w)) for y in range(h))
        check_long_frame(horizontal, "restored", w, h, full)
        if horizontal:
            cut = b"".join(full[4 * (y * w + 80):4 * (y + 1) * w] for y in range(h))
            w -= 80
        else:
            cut = full[80 * 4 * w:]
            h -= 80
        check_long_frame(horizontal, "cut", w, h, cut)
        try:
            check_long_frame(horizontal, "cut", w, h, full[:len(cut)])
        except ValueError:
            continue
        raise ValueError("wrong crop origin accepted")
    return {"checked": True}


if __name__ == "__main__":
    try:
        if sys.argv[1:] == ["--check-seam"]:
            rejected = SEAM.controls(STATIC.stroke, decode)
            require(rejected == 26)
            print(json.dumps({"rejected": rejected}))
            sys.exit(0)
        if sys.argv[1:] == ["--check-limits"]:
            print(json.dumps({"rejected":LIMITS.controls()}))
            sys.exit(0)
        if sys.argv[1:] == ["--check"]:
            require(LIMITS.controls()==24)
            print(json.dumps(control()))
            sys.exit(0)
        suite, expected, *runs = sys.argv[1:]
        require(1 <= len(runs) <= 12 and len(set(runs)) == len(runs))
        print(json.dumps([verify(suite, expected, stamp) for stamp in runs], separators=(",", ":"), allow_nan=False))
    except (ValueError, OSError, KeyError, TypeError, IndexError, OverflowError, AttributeError,
            RecursionError, zlib.error, struct.error):
        sys.exit("Invalid or incomplete controlled capture evidence")
