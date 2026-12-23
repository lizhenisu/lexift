"""Independent whole-image checks for desktop ink and editable static screenshots."""

from hashlib import sha256
import re


def require(value):
    if not value:
        raise ValueError("invalid static history result")


def stroke(pixels, width, height, background, edges, low, high):
    require(len(pixels) == 4 * width * height)
    x0, y0, x1, y1 = edges
    changed = 0
    sides = [0, 0, 0, 0]
    for y in range(height):
        for x in range(width):
            k = 4 * (y * width + x)
            point = pixels[k:k + 4]
            if point == background:
                continue
            require(point[3] == 255)
            dx = min(abs(x - x0), abs(x - x1))
            dy = min(abs(y - y0), abs(y - y1))
            require((dx <= 10 and y0 - 10 <= y <= y1 + 10) or
                    (dy <= 10 and x0 - 10 <= x <= x1 + 10))
            if x0 + 12 < x < x1 - 12:
                sides[0] += abs(y - y0) <= 5
                sides[1] += abs(y - y1) <= 5
            if y0 + 12 < y < y1 - 12:
                sides[2] += abs(x - x0) <= 5
                sides[3] += abs(x - x1) <= 5
            changed += 1
    require(low <= changed <= high)
    require(min(sides[:2]) >= x1 - x0 - 25 and min(sides[2:]) >= y1 - y0 - 25)
    return changed


def desktop_ink(w, h, rgba, dpi, background):
    # The generated HWND has a white, OS-rasterized text sample. Only this
    # patch and the four sides of the rectangle may differ from the field.
    tw, th = ((n * dpi + 48) // 96 for n in (440, 102))
    left, top = (w - tw) // 2, (h - th) // 3
    require(left > 685)
    plain = background * w
    patch = bytearray()
    region = bytearray()
    for y in range(h):
        row = rgba[4 * y * w:4 * (y + 1) * w]
        if top <= y < top + th:
            col = row[left * 4:(left + tw) * 4]
            require(col[:8] == col[-8:] == b"\xff" * 8 and col[3::4].count(255) == tw)
            patch.extend(col)
            row[left * 4:(left + tw) * 4] = background * tw
        if 240 <= y < 575:
            region.extend(row[80 * 4:685 * 4])
            row[80 * 4:685 * 4] = background * 605
        require(row == plain)
    require(patch[::4].count(0) > 25)
    return stroke(region, 605, 335, background, (80, 75, 325, 201), 2100, 4800)


def strip(marked, width):
    require(346 <= width <= 350 and len(marked) == 4 * 428 * 260)
    return b"".join(marked[4 * (428 * y + 428 - width):4 * 428 * (y + 1)] for y in range(260))


def count_background(w, h, rgba, rect, fill):
    x, y, width, height = rect
    require((width, height) == (144, 92) and 0 < x < w - width and 0 < y < h - height)
    count = 0
    for yy in range(y, y + height):
        for xx in range(x, x + width):
            i = 4 * (yy * w + xx)
            count += all(abs(rgba[i + k] - fill[k]) <= 5 for k in range(3))
    return count


def verify_handoff(dpi, rows, get, events):
    def single(label):
        (observation,) = (row for row in rows if row["test"] == f"{dpi}-ink-{label}")
        return observation

    color = bytes.fromhex("584676FF" if dpi == 120 else "24465BFF")
    w, h, pixels = get("ink-origin")
    require((w, h) == (360, 184) and pixels == color * w * h)
    for phase in ("initial", "moved"):
        row = single("paused-" + phase)
        require(row["retained"] == 3 and not row["visible"])
        require(all(row[name] is False for name in ("toolbar", "primary", "other")))
    back = single("return")
    require(back["visible"] == 3 and back["other_dpi"] == 216 - dpi)
    require(back["retired"] is True and back["client"] is True and back["browser"] is True)
    require(back["source"] is False and back["card"] is False)
    width, height, window = get("ink-reopened")
    x, y, w, h = back["preview"]
    require((w, h) == (156, 92) and 0 < x < width - w and 0 < y < height - h)
    require(back["pixels"] == w * h)
    for yy in range(y, y + h):
        i = 4 * (width * yy + x)
        require(all(abs(a - b) <= 3 for a, b in zip(window[i:i + 4 * w], color * w, strict=True)))
    # The original harness used the recovery stage for both the geometric
    # proof and its final exit receipt. Each payload must occur exactly once.
    (done,) = (r for r in rows if r["test"] == f"{dpi}-ink-recovered" and "restored" in r)
    (end,) = (r for r in rows if r["test"] in (f"{dpi}-toolbar-exit", f"{dpi}-ink-recovered")
              and "via" in r)
    require(end == dict(test=end["test"], via="anno-history", records=1,
                        actual_capture=True, source_restored=True, mouse_exit=False))
    require(done["restored"] == 3 and done["origins"] == 1 and done["clipboard"] is False)
    require(all(done[name] is True for name in ("undo", "redo", "passthrough", "source_active", "unmodified")))
    fields = ("press", "release", "move", "wheel")
    for phase in ("origin", "recovered"):
        first, second = (r for r in events if r["stage"] == f"{dpi}-ink-{phase}")
        delta = tuple(second[k] - first[k] for k in fields)
        if phase == "origin":
            require(delta == (0, 0, 0, 0))
        else:
            require(delta[0:2] == (2, 2) and delta[2] >= 1 and delta[3] == 1)
    width, height, restored = get("ink-recovered")
    require((width, height) == (605, 335))
    changed = stroke(restored, width, height, color, (80, 75, 325, 201), 2100, 4800)
    return {"windows": 3, "preview": w * h, "ink": changed, "output": width * height}


def verify(dpi, rows, get):
    def single(label):
        (item,) = (r for r in rows if r["test"] == f"{dpi}-{label}")
        return item

    source = single("shaped-source")
    require(source["displays"] == 2 and re.fullmatch(r"[A-F0-9]{64}", source["sha256"]))
    a, b = ("584676", "57724F") if dpi == 120 else ("24465B", "C27334")
    first, painted = (bytes.fromhex(c + "FF") for c in (a, b))
    negative = single("static-exclusions")
    require(negative["clipboard"] is False and negative["observations"] == 16)
    require(all(negative[k] is True for k in (
        "ink_saved", "ink_cancelled", "empty_before", "empty_after_color", "empty_after_ocr", "empty_after_ink")))
    require(negative["sample"] == sha256(("#" + a).encode("ascii")).hexdigest().upper())
    require(negative["ocr"] == "08410D64C089660EF7E9F16A2E7FE8E4278979F5AA72BDE3A943D01B376AF2E4")
    require(negative["recognition_pixels"] == (70400 if dpi == 120 else 44880))
    ink = desktop_ink(*get("ink-save", True), dpi, first)
    w, h, original = get("static-first")
    require((w, h) == (360, 184) and original == first * (w * h))
    w, h, marked = get("static-marked")
    require((w, h) == (428, 260))
    count = stroke(marked, w, h, painted, (158, 104, 270, 156), 600, 3000)
    proof = single("static-marked")
    require(proof["extent"] == [w, h] and proof["decoder"] == "GDI+" and proof["ink"] == count)
    cut = None
    pixels = 0
    for phase in ("cut", "direct", "restored", "erased", "unchanged"):
        row = single("static-" + phase)
        x, y, actual = get("static-" + phase)
        require(row["extent"] == [x, y] and y == h and row["offset"] == w - x)
        require(row["direct"] == (phase in ("direct", "unchanged")))
        require(row["plain"] == (phase in ("erased", "unchanged")))
        require(row["pixels"] == x * y and row["decoder"] == "GDI+")
        require(re.fullmatch(r"[0-9A-F]{64}", row["digest"]))
        if phase == "cut":
            cut = strip(marked, x)
        if phase in ("cut", "direct"):
            require(actual == cut)
        elif phase == "restored":
            require(x == w and actual == marked)
        else:
            require(x == w and actual == painted * (w * h))
        pixels += x * y
    counts = []
    for step in ("plain", "unsaved"):
        name = "static-view-" + step
        row = single(name)
        observed = count_background(*get(name), row["area"], painted)
        require(row["background"] == observed)
        counts.append(observed)
    require(counts[0] >= 13000 and counts[0] - counts[1] >= 250)
    ends = [r for r in rows if r["test"] == f"{dpi}-static-timelines"]
    require([r["key"] for r in ends] == [82, 188])
    require(all(r["boundary"] and not r["shift"] and r["unchanged"] for r in ends))
    final = single("static-summary")
    require([final[k] for k in ("origins", "outputs", "reopened", "regions", "frames")] == [2, 5, 3, 2, 2])
    require(all(final[k] is True for k in ("clamped", "clean", "editable", "discarded", "unchanged")))
    require(type(final["negative"]) is bool)
    return {"outputs": 5, "pixels": pixels, "ink": ink, "object": count,
            "negative": final["negative"], "regions": 2, "frames": 2, "source": source["sha256"]}


def controls():
    background = bytes.fromhex("57724FFF")
    mark = bytes.fromhex("22BFE0FF")
    edges = (158, 104, 270, 156)
    pixels = bytearray(background * (428 * 260))
    for y in range(103, 158):
        for x in range(157, 272):
            if x < 160 or x >= 269 or y < 106 or y >= 155:
                k = 4 * (428 * y + x)
                pixels[k:k + 4] = mark
    require(stroke(pixels, 428, 260, background, edges, 600, 3000) == 984)
    require(strip(pixels, 348) != pixels[:4 * 348 * 260])
    for x, y in ((0, 0), (210, 112), (327, 150)):
        bad = pixels.copy()
        i = 4 * (428 * y + x)
        bad[i:i + 4] = bytes(4)
        try:
            stroke(bad, 428, 260, background, edges, 600, 3000)
        except ValueError:
            continue
        raise ValueError("unrelated pixels accepted")
    handoff_controls()


def handoff_controls():
    color = bytes.fromhex("24465BFF")
    images = {"ink-origin": (360, 184, color * 360 * 184),
              "ink-reopened": (192, 120, color * 192 * 120)}
    output = bytearray(color * 605 * 335)
    for y in range(74, 203):
        for x in range(79, 327):
            if x < 82 or x > 323 or y < 77 or y > 199:
                offset = 4 * (605 * y + x)
                output[offset:offset + 4] = bytes((210, 64, 12, 255))
    images["ink-recovered"] = (605, 335, output)
    hidden = dict(retained=3, visible=0, toolbar=False, primary=False, other=False)
    observed = [dict(test="96-ink-paused-initial", **hidden), dict(test="96-ink-paused-moved", **hidden),
                dict(test="96-ink-return", visible=3, other_dpi=120, retired=True, client=True, browser=True,
                     source=False, card=False, preview=[18, 14, 156, 92], pixels=156 * 92),
                dict(test="96-ink-recovered", restored=3, origins=1, clipboard=False, undo=True, redo=True,
                     passthrough=True, source_active=True, unmodified=True)]
    baseline = dict(stage="96-ink-origin", press=0, release=0, move=0, wheel=0)
    observed.append(dict(test="96-toolbar-exit", via="anno-history", records=1,
                         actual_capture=True, source_restored=True, mouse_exit=False))
    events = [baseline, baseline, dict(baseline, stage="96-ink-recovered"),
              dict(stage="96-ink-recovered", press=2, release=2, move=3, wheel=1)]
    require(verify_handoff(96, observed, images.__getitem__, events)["windows"] == 3)
    for record, key, replacement in ((observed[0], "visible", 1), (observed[1], "other", True),
                                     (observed[2], "other_dpi", 96), (observed[3], "redo", False),
                                     (observed[4], "source_restored", False),
                                     (observed[4], "records", 0), (events[-1], "press", 3)):
        original = record[key]
        record[key] = replacement
        try:
            verify_handoff(96, observed, images.__getitem__, events)
        except ValueError:
            record[key] = original
            continue
        raise ValueError("invalid editor handoff accepted")
