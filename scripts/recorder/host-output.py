"""Independent validation of recordings produced by the actual UI."""
from fractions import Fraction
import hashlib
import json
import math
from statistics import linear_regression
from pathlib import Path
import re
import subprocess
import sys

import numpy as np

from check_result import checked
import delay_checks
from verify import FLAGS, ROOT, probe, require, stream, check_colors, audio_stream
import visible
import tone_segments
from option_checks import check_options
from sound_layout import inspect_layout
from ink_checks import check_ink
from ink_pixels import InkPixels
from quit_checks import check_bindings, check_quit
from shape_checks import check_shape, check_frame

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "media"))
from gif_review import gif_blocks


def pixels(path, w, h):
    for data in stream(path, w*h*3, 1, "-map", "0:v:0", "-an",
                       "-fps_mode", "passthrough", "-pix_fmt", "rgb24", "-f", "rawvideo"):
        yield np.frombuffer(data, np.uint8).reshape(h, w, 3)


def marker(image, xs, y):
    red = image[y, xs, 0].astype(int)
    require(np.all((red < 55) | (red > 202)), "ambiguous displayed marker")
    return int((red > 127) @ (1 << np.arange(18)))


def compact_marker(image):
    require(image.shape == (16, 16, 3), "minimum frame shape")
    plane = image.mean(axis=2)
    candidates = []
    for y in range(5):
        for x in range(5):
            tile = plane[y:y+12, x:x+12].reshape(3, 4, 6, 2)
            cells = tile.mean(axis=(1, 3)).flatten()
            quality = float(np.min(np.abs(cells-127.5)))
            value = int((cells > 127.5) @ (1 << np.arange(18)))
            candidates.append((quality, value, x, y))
    quality, value, x, y = max(candidates)
    require(quality >= 52, "ambiguous minimum marker")
    return value


def displayed_minimum(original, box):
    side = min(box["width"], box["height"])
    cx = box["x"] + box["width"]/2
    cy = box["y"] + box["height"]/2
    indexes = (np.arange(16) + .5 - 8) * side/16
    xs = np.rint(cx + indexes).astype(int)
    ys = np.rint(cy + indexes).astype(int)
    return compact_marker(original[np.ix_(ys, xs)])


def resolution_chart(image):
    require(image.shape == (360, 640, 3), "resolution chart extent")
    vertical = image[250:286, 132:204].mean(axis=(0, 2))
    horizontal = image[248:288, 418:486].mean(axis=(1, 2))
    stripes = [float(np.min(line[::2]-line[1::2])) for line in (vertical, horizontal)]
    borders = []
    for side in (image, image[::-1], image.transpose(1, 0, 2), image.transpose(1, 0, 2)[::-1]):
        span = side[:4, 6:-6].mean(axis=(1, 2))
        borders.append(float(np.min(span[:2])-np.max(span[2:])))
    require(min(stripes) >= 150 and min(borders) >= 150, "line contrast or region margin")
    return [*stripes, *borders]


def theme_pixels(picture, setup, *, recovery=False):
    accents = {
        "lavender": ("7154bf", "bca6ff"), "lake": ("1668ac", "82c3ff"),
        "teal": ("00796b", "59d4be"), "amber": ("ae5612", "ffb26c"),
        "rose": ("b53b6b", "ff96ba"), "graphite": ("555965", "bfc3d0"),
    }
    # Sample only the app's real footer, outside the test video.
    footer = picture[-105:].astype(np.int16)
    def pixels_near(hex_code, area=footer):
        target = np.frombuffer(bytes.fromhex(hex_code), np.uint8)
        matches = np.max(np.abs(area - target), axis=2) <= 3
        return int(np.count_nonzero(matches))

    themes = {"light": "fcfcfe", "dark": "1c1c25"}
    expected = setup["theme"]
    if expected == "system":
        # Observe the application only. Do not consult personal preferences
        # or change the host OS to force a particular appearance.
        resolved = max(themes, key=lambda name: pixels_near(themes[name]))
        expected = setup.setdefault("observed_theme", resolved)
        require(expected == resolved, "appearance changed across previews")
    require(expected in themes and pixels_near(themes[expected]) >= 1200, "preview theme")
    accent = accents[setup.get("accent", "lavender")][expected == "dark"]
    if not recovery:
        require(pixels_near(accent) >= 420, "preview accent")
        return

    # Direct and Retry move the compact preview to the other display.
    # A failed decoder has a disabled timeline. Its handles must not be
    # mistaken for the live primary save action (outside the last 105
    # physical rows at 125%). Check both regions independently in DIPs.
    mode, source = setup["preview_lock"], setup["dpi"]
    require(mode in ("Direct", "Retry") and source in (96, 120), "recovery identity")
    scale = (120 if source == 96 else 96) / 96
    h, w, channels = picture.shape
    require(channels == 3 and abs(w-640*scale) <= 3 and abs(h-360*scale) <= 3,
            "compact recovery geometry")
    strip = picture[-round(127*scale):].astype(np.int16)
    save = strip[:-round(89*scale), -round(120*scale):-round(12*scale)]
    track = strip[-round(88*scale):-round(35*scale)]
    require(pixels_near(accent, save) >= 1200 * scale**2, "save action accent")
    count = pixels_near(accent, track)
    if mode == "Direct":
        require(count == 0, "enabled timeline after decode failure")
    else:
        require(count >= 420 and pixels_near(accent) >= 420, "missing restored timeline accent")


def recovery_layout(rows, setup):
    mode, dpi = setup["preview_lock"], setup["dpi"]
    require(mode in ("Retry","Direct") and dpi in (96,120), "unexpected recovery receipts")
    other = 216 - dpi
    def receipt(stage, scale):
        return dict(sample=stage, dpi=scale, localized=True, contained=True,
                    focusable=True, save=True)
    exact = [receipt("preview", dpi)]
    if mode == "Direct":
        exact.append(receipt("compact", other))
        if setup["export_lock"]:
            exact.append(receipt("export", other))
    elif setup["keyboard_probe"]:
        tabs = rows[-1].get("tabs") if rows else None
        require(type(tabs) is int and 0 <= tabs <= 16, "keyboard recovery count")
        exact.append(dict(sample="keyboard", tabs=tabs, enter=True))
    require(json.dumps(rows, sort_keys=True) == json.dumps(exact, sort_keys=True),
            "invalid recovery sequence")


def displayed_frame(folder, box, stem, dual, setup):
    src = folder / f"{stem}.png"
    metadata = probe(src, "-show_streams")["streams"][0]
    w, h = metadata["width"], metadata["height"]
    require((w, h) == (box["client_width"], box["client_height"]), "preview geometry")
    images = list(pixels(src, w, h))
    require(len(images) == 1, "screen count")
    original = images[0]
    theme_pixels(original, setup)
    if setup.get("tiny_record"):
        return displayed_minimum(original, box)
    ratio = min(box["width"]/640, box["height"]/360)
    x = box["x"] + (box["width"] - 640 * ratio)/2
    y = box["y"] + (box["height"] - 360 * ratio)/2

    def column(points):
        return np.rint(x + np.array(points)*ratio).astype(int)

    colors = original[round(y + 105*ratio), column([201, 330, 465, 552])].astype(np.int16)
    check_colors(colors)
    outer = marker(original, column(16 + np.arange(18)*32), round(y + 23*ratio))
    if dual:
        inner = marker(original, column(106 + np.arange(18)*24), round(y + 214*ratio))
        require(outer == inner, "displayed marker mismatch")
    return outer


def confirm_sequence(ids, first, last, fps, pause, terminal=None):
    require(ids[0] == first, "previewed first frame differs from exported stream")
    if last is not None:
        require(ids[-1] == last, "selected final frame differs from exported stream")
    return moving_source(ids, fps, pause, terminal)


def moving_source(ids, fps, pause, terminal=None):
    # The 18-bit fixture clock advances at 200 Hz, even while recording is
    # paused. Exactly one >= 750 ms gap is expected in the synthetic IDs.
    gaps = np.diff(ids) % (1 << 18)
    rate = (1 + np.count_nonzero(gaps)) * fps / len(ids)
    if terminal is not None:
        # A second pause ends the active clock. The final displayed image
        # replaces the last available slot, without encoding the held interval.
        lower = terminal["paused_lower_ms"]
        upper = terminal["paused_upper_ms"]
        require(len(gaps) > 2 and 1210 <= lower <= upper, "paused finish interval")
        require(lower - 120 <= int(gaps[-1])*5 <= upper + 250, "wrong final paused frame")
        gaps = gaps[:-1]
    require(np.max(gaps) <= 800 and np.count_nonzero(gaps >= 150) == 1, "pause boundary")
    if pause:
        # Bounds bracket the actual input and onscreen pause/resume responses.
        # Tolerance covers source cadence, output sampling and the WGC restart.
        gap_ms = 5 * max(gaps)
        require(1160 <= pause["lower_ms"] <= pause["upper_ms"], "pause duration")
        require(pause["lower_ms"] - 120 <= gap_ms <= pause["upper_ms"] + 250, "source gap")
    require(rate >= fps * .9, "insufficient visible updates")
    return rate


def held_content(ids, first, last, fps, pause, motion):
    require(ids[0] == first and ids[-1] == last, "stationary preview boundaries")
    duration = 1000 * len(ids) / fps
    tolerance = 1000 / fps + 2
    require(1160 <= pause["lower_ms"] <= pause["upper_ms"] and
            motion["active_lower_ms"] - tolerance <= duration <= motion["active_upper_ms"] + tolerance,
            "stationary wall time")
    hold_lo, hold_hi = motion["hold_lower_ms"], motion["hold_upper_ms"]
    if motion["mode"] == "Still":
        require(hold_lo == hold_hi == 0 and set(ids) == {12345}, "unexpected changes in still source")
        return dict(held=len(ids), rates=[])
    require(motion["mode"] == "Hold" and 1250 <= hold_lo <= hold_hi, "stationary time bracket")
    still = np.r_[False, np.asarray(ids) == 12345, False]
    edges = np.flatnonzero(still[1:] != still[:-1]).reshape(-1, 2)
    ranges = [(int(a), int(b)) for a, b in edges if b-a >= fps/2]
    require(len(ranges) == 1, "stationary span")
    begin, end = ranges[0]
    count = end-begin
    require(begin >= fps and len(ids)-end >= fps*.60 and
            hold_lo-90 <= count*1000/fps <= hold_hi+90 and
            hold_lo-90 <= ((ids[end]-ids[begin-1]) % (1 << 18))*5 <= hold_hi+180,
            "stationary boundaries")
    before = moving_source(ids[:begin], fps, pause)
    after = np.diff(ids[end:]) % (1 << 18)
    rate = (1 + np.count_nonzero(after))*fps / (len(ids)-end)
    require(rate >= fps*.90 and max(after) < 150, "motion did not resume")
    return dict(held=count, rates=[before, rate])


def verify_gif(src, count, duration):
    delays = gif_blocks(src.read_bytes())
    require(len(delays) == count and min(delays) >= 2, "animated GIF delays")
    if duration is not None:
        total = max(2, math.floor(duration * 100 + Fraction(1, 2)))
        points = [min((i * 100 + 7)//15, total - 2) for i in range(count)] + [total]
        require(delays == np.diff(points).tolist(), "GIF duration")


def check_gain(rms, magnitude, mode, half):
    # The synthetic sources each produce a 0.08 amplitude sine outside
    # short sync pulses. The mixed signal uses equal half-gain inputs.
    gain = .5 if half else 1.
    if mode == "Mixed":
        reference = .04 * gain
        expected = np.full((2, 2), .02 * gain)
    else:
        require(mode in ("System", "Microphone"), "synthetic input")
        reference = .08 * gain / math.sqrt(2)
        expected = np.zeros((2, 2))
        expected[int(mode == "Microphone"), :] = .04 * gain
    require(np.max(abs(rms-reference)) < reference * .12, "audio gain")
    require(np.max(abs(magnitude - expected)) < reference * .1, "audio pitch or routing")


def verify_gain(src, frames, fps, mode, half):
    values, tones = [], []
    count = 0
    for block in stream(src, 8, 4800, "-map", "0:a:0", "-vn", "-f", "f32le"):
        pcm = np.frombuffer(block, "<f4").reshape(-1, 2)
        count += len(pcm)
        require(np.isfinite(pcm).all() and np.max(abs(pcm)) < .95, "clipping")
        if len(pcm) == 4800:
            values.append(np.sqrt(np.mean(pcm**2, axis=0)))
            tones.append(np.abs(np.fft.rfft(pcm, axis=0)[[44, 66]]) / 4800)
    require(abs(count - frames * 48000 / fps) <= 1024, "audio padding")
    require(len(values) >= 7, "insufficient tone coverage")
    rms = np.median(values, axis=0)
    magnitude = np.median(tones, axis=0)
    check_gain(rms, magnitude, mode, half)
    return rms.tolist()


def single_audio(src, fps):
    # One video frame is too short to assert a stable frequency spectrum.
    # Check actual samples and duration here. Longer clips cover the tones.
    blocks = []
    for raw in stream(src, 8, 4096, "-map", "0:a:0", "-vn", "-f", "f32le"):
        require(not blocks, "too much audio for one frame")
        blocks.append(np.frombuffer(raw, "<f4").reshape(-1, 2))
    require(len(blocks) == 1, "empty single-frame audio")
    samples = blocks[0]
    require(abs(len(samples)-48000/fps) <= 1024 and np.isfinite(samples).all(), "single-frame PCM")
    rms = np.sqrt(np.mean(samples**2, axis=0))
    require(np.max(np.abs(samples)) < .95 and np.min(rms) > .003, "silent or clipped one-frame audio")
    return rms.tolist()


def playback_rate(data, source_frames, fps, expected):
    points = data["points"]
    require(data["frames"] == source_frames and 10 <= len(points) <= source_frames, "playback samples")
    pairs = []
    previous, time = -1, 0
    for row in points:
        index, a, b = row["index"], row["before_ms"], row["after_ms"]
        require(previous < index < source_frames and time <= a <= b, "playback order")
        if 0 < index < source_frames-1:
            pairs.append(((a+b)/2000, index/fps))
        previous, time = index, b
    elapsed = data["elapsed_ms"]/1000
    target = source_frames / fps / expected
    require(previous == source_frames-1 and time <= data["elapsed_ms"] and
            target*.90 <= elapsed <= target+.30, "playback duration")
    require(len(pairs) >= 8 and pairs[-1][1]-pairs[0][1] >= target*expected*.55, "playback span")
    slope = linear_regression(*zip(*pairs, strict=True)).slope
    require(abs(slope/expected-1) <= .12, "wrong presentation speed")
    return dict(observed_rate=slope, samples=len(points), elapsed_s=elapsed)


def seek_frames(events, rows, ids, read_display, capture_loss=False):
    stages = ["center", "repeat", "advance", "escape", "resumed", "single", "restored"]
    if capture_loss:
        stages.insert(4, "capture")
    records = [e for e in events if e["step"] == "seek"]
    require([e["kind"] for e in records] == stages, "missing seek")
    indices = {e["kind"]: e["index"] for e in records}
    for name, index in indices.items():
        require(0 <= index < len(rows) and read_display(name) == ids[index], "seek did not display target")
    center = indices["center"]
    require(abs(center-len(ids)/2) <= 1.5 and indices["repeat"] == center, "repeated seek")
    require(indices["escape"] == indices["advance"] == center+1, "cancelled seek or keyboard step")
    if capture_loss:
        require(indices["capture"] == indices["advance"], "lost capture confirmed the seek")
    require(indices["restored"] == 0 and 0 < indices["single"] < center, "range restoration")
    ranges = [e for e in events if e["step"] == "one-frame"]
    require(len(ranges) == 1 and ranges[0]["first"] == indices["single"] == ranges[0]["exclusive"]-1,
            "single frame selection")
    require(any(not rows[i]["key_frame"] for i in indices.values()), "no non-keyframe seek")
    return indices


def crop_hits(folder, capture_loss=False):
    points = json.loads((folder / "crop-points.json").read_text(encoding="utf8"))
    w, h = points["width"], points["height"]
    x1, x2, y = points["before"], points["after"], points["y"]
    require(16 < x1 < x2-24 < w-28 and 16 < y < h-8, "crop hit coordinates")

    def peaks(stem):
        src = folder / (stem + ".png")
        metadata = probe(src, "-show_streams")["streams"][0]
        require((metadata["width"], metadata["height"]) == (w, h), "stale crop layout")
        frames = list(pixels(src, w, h))
        require(len(frames) == 1, "crop scene count")
        return [int(np.max(frames[0][y-3:y+4, x-3:x+4])) for x in (x1, x2)]

    small = peaks("crop-small")
    moved = peaks("crop-moved")
    edge = peaks("crop-edge")
    require(small[0] >= 130 and small[1] < 105, "missing initial minimum crop")
    require(moved[1] >= 130 and moved[0] < 105, "minimum crop did not move")
    require(edge[1] >= 130 and edge[0] < 105, "wrong edge after crop resize")
    result = dict(before=small, after=moved, resized=edge)
    if capture_loss:
        restored = peaks("crop-capture")
        require(restored[1] >= 130 and restored[0] < 105, "lost the crop after capture loss")
        result["restored"] = restored
    return result


def system_reference(folder, audit):
    # Use a new process. The verifier itself imports libraries for decoding
    # and must not supply the starting state of either Windows component.
    path = folder / "module-reference.json"
    if audit:
        return json.loads(path.read_text(encoding="utf8"))
    process = subprocess.run([sys.executable, "-I", "-B", str(Path(__file__).with_name("module_reference.py"))],
                             stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                             creationflags=FLAGS, timeout=10)
    require(not process.returncode and not process.stderr, "isolated Windows module reference")
    data = json.loads(process.stdout)
    if path.exists():
        require(json.loads(path.read_text(encoding="utf8")) == data, "system module baseline changed")
        return data
    with path.open("x", encoding="utf8") as out:
        json.dump(data, out)
    return data


def partial_load(reference):
    require(reference and reference["startup"] == [False, False], "unclean module baseline")
    final = reference["settled"]
    trials = reference["trials"]
    require(len(trials) == 3 and len(final) == 2 and type(final[0]) is bool and final[1] is False and
            all(row["before"] == [True, False] and row["missing_error"] == 126 and
                row["released"] is True and row["after"] == final for row in trials),
            "unverified module release reference")
    return tuple(final)


def check_feedback_layout(notice, dpi):
    badge = notice.get("label")
    gap = notice.get("gap")
    require(type(dpi) is int and dpi in (96, 120) and type(gap) is int and gap == math.ceil(8*dpi/96)
            and type(badge) is dict and set(badge) == {"left", "top", "width", "height"},
            "missing dimension evidence")
    for field in ("client_width", "client_height"):
        require(type(notice.get(field)) is int and notice[field] > 0, "feedback viewport")
    for item in (badge, notice):
        require(all(type(item.get(k)) is int for k in ("left", "top", "width", "height")) and
                item["width"] > 0 and item["height"] > 0 and
                0 <= item["left"] <= notice["client_width"]-item["width"] and
                0 <= item["top"] <= notice["client_height"]-item["height"], "feedback geometry")
    require(any(a[axis]+a[side]+gap <= b[axis] for a,b in ((notice, badge), (badge, notice))
                for axis,side in (("left", "width"), ("top", "height"))), "feedback overlap")


def interaction_proof(setup, events, reference=None):
    def rows(name):
        return [e for e in events if e["step"] == name]

    if setup.get("device_proof"):
        order = ("ready", "device-rejection", "started", "device-retry", "preview", "saved")
        require(setup["device_proof"] is True and setup.get("audio") is False and
                setup.get("fps") == 60 and setup.get("language") in ("zh", "en") and
                setup.get("dpi") in (96, 120) and
                [e["step"] for e in events if e["step"] in order] == list(order),
                "device failure or retry order")
        rejection = rows("device-rejection")[0]
        require(set(rejection) == {"step", "prepare_ms", "start_ms", "retry", "timer", "retired", "exports"}
                and all(rejection[k] is True for k in ("retry", "timer", "retired"))
                and all(type(rejection[k]) is int for k in ("prepare_ms", "start_ms", "exports"))
                and 5000 <= rejection["prepare_ms"] < 8500 and 0 < rejection["start_ms"] < rejection["prepare_ms"]
                and rejection["exports"] == 0, "invalid device rejection")
        require(rows("device-retry")[0].get("feedback_cleared") is True and
                not any(rows(name) for name in ("audio-toggle", "audio-selection", "audio-rejection")),
                "old error survived retry or sound changed")
    else:
        require(not rows("device-rejection") and not rows("device-retry"), "unrequested device fault")
    if setup.get("audio_proof"):
        rejection = rows("audio-rejection")
        require(setup.get("audio") and setup.get("scene_proof") and setup.get("synthetic_input") == "Mixed"
                and len(rejection) == 1 and 5000 <= rejection[0]["timeout_ms"] <= 8500,
                "incomplete microphone startup test")
        require(rejection[0] == dict(step="audio-rejection", source="Microphone", access_denied=True,
                retired=True, retry_source_required=True, timeout_ms=rejection[0]["timeout_ms"])
                and rows("audio-interruption") == [dict(step="audio-interruption", source="Microphone",
                cause="disconnected", save_enabled=True)], "missing audio recovery alerts")
        require(rows("audio-toggle") == [dict(step="audio-toggle", checked=4, selected=["record-silent"])],
                "denied endpoint replaced the selected input")
        observed = [row["step"] for row in events if row["step"] in {
            "audio-rejection", "audio-selection", "started", "preview", "audio-interruption"}]
        require(observed == ["audio-rejection", "audio-selection", "started", "preview", "audio-interruption"],
                "stale audio recovery events")
    else:
        require(not rows("audio-rejection") and not rows("audio-interruption"), "unrequested fault")
    locked = setup.get("preview_lock", "None")
    require(locked in ("None", "Direct", "Retry"), "preview mode")
    phases, released = [], []
    if locked != "None":
        phases.append("preview")
        released.append(dict(step="read-release", phase="preview", retry=locked == "Retry", visible=True,
                             blocked_edit=True, save=True, published=False))
    if setup.get("export_lock"):
        phases.append("export")
        released.append(dict(step="read-release", phase="export", visible=True, preserved=True, published=False))
    if "source_read_hint" in setup:
        require(setup["source_read_hint"] is True and setup.get("export_lock") is True and
                locked in ("Direct", "Retry") and setup.get("edited") is False and
                setup.get("gif") is False and setup.get("crop_probe") is False and
                setup.get("speed") == "1x" and setup.get("sound") == "Original", "source read scenario")
        released[-1].update(reason="source-read", hint="empty" if locked == "Direct" else "overlay")
    leases = rows("read-lock")
    require([e["phase"] for e in leases] == phases and rows("read-release") == released and
            all(e["denied"] and 512 <= e["length"] <= 64*1024*1024 and
                re.fullmatch("[0-9A-F]{64}", e["digest"]) for e in leases) and
            len({(e["digest"], e["length"]) for e in leases}) <= 1, "read lock and recovery")
    if locked == "Direct":
        require(not setup["edited"] and not setup["gif"] and setup["speed"] == "1x" and
                setup["sound"] == "Original", "must save unmodified after preview failure")
    if setup.get("keep_playing"):
        held = rows("kept-playing")
        require(len(held) == 1 and held[0]["paused"] and held[0]["position"] > 0, "close during playback")
    mode = setup.get("media_modules", "None")
    require(mode in ("None", "Lazy", "Linked"), "invalid media presence observation")
    if mode != "None":
        states = rows("media-modules")
        initial = (mode == "Linked", mode == "Linked")
        expected = [("startup", *initial), ("selected", *initial)]
        sequence = ["startup", "selected"]
        if setup.get("missing_media"):
            expected.extend([("missing", *partial_load(reference)), ("retry", True, True)])
            sequence.extend(["missing", "missing-media", "retry"])
        else:
            expected.append(("ready", True, True))
            sequence.append("ready")
        expected.append(("retired", True, True))
        sequence.extend(["toolbar", "saved", "retired"])
        observed = [r["phase"] if r["step"] == "media-modules" else
                    "toolbar" if r["step"] == "ready" else r["step"] for r in events
                    if r["step"] in ("media-modules", "missing-media", "ready", "saved")]
        require([(r["phase"], r["platform"], r["streams"]) for r in states] == expected and
                all(type(s[key]) is bool for s in states for key in ("platform", "streams")) and
                observed == sequence, "media module lifecycle")
    if setup.get("missing_media"):
        require(mode == "Lazy", "cannot inject missing media into a linked host")
        recovered = rows("missing-media")
        require(len(recovered) == 1 and recovered[0]["notice"] and recovered[0]["released"]
                and recovered[0]["preserved"] and not recovered[0]["published"] and
                len(rows("ready")) == 1, "missing media recovery")
        notice = recovered[0]
        if setup.get("feedback_geometry") or "label" in notice or "gap" in notice:
            check_feedback_layout(notice, setup.get("dpi"))
        require(notice["width"] > 0 and notice["height"] > 0 and
                0 <= notice["left"] <= notice["client_width"]-notice["width"] and
                0 <= notice["top"] <= notice["client_height"]-notice["height"] and
                notice["picture"] is (notice["affinity"] == 0), "media feedback bounds or exclusion")
    seconds = setup.get("visible_seconds", 0)
    if seconds:
        observed = rows("continuous")
        require(seconds in (12, 600) and setup["visible_passes"] == 1 and setup["audio"] and
                setup["fps"] == 60 and setup["synthetic_input"] == "Mixed" and not setup["standard"] and
                len(observed) == 1 and observed[0]["seconds"] == seconds and
                seconds*1000 <= observed[0]["elapsed_ms"] <= seconds*1000+1000, "continuous recording")
    if setup.get("abort_host", "None") != "None":
        restarts = rows("abrupt-retirement")
        require(len(restarts) == 1 and len(rows("ready")) == 2, "missing disposable restart")
        item = restarts[0]
        require(item["phase"] == setup["abort_host"] and item["child_exited"] and item["released"]
                and item["restarted"] and not item["windows"] and not item["published"]
                and 0 <= item["elapsed_ms"] <= 10000, "incomplete process retirement")
    if setup.get("unicode_name"):
        suffix = "gif" if setup["gif"] else "mp4"
        require(rows("unicode-output") == [dict(step="unicode-output", stem_length=114,
                                                extension=suffix, exact=True)], "Unicode output name")
    if setup.get("overlong_gif"):
        require(not setup["gif"] and not setup["edited"] and setup["speed"] == "1x", "long reference")
    for key, step, label in (("overlong_gif", "gif-limit", "GIF limit"),
                             ("wrong_extension", "wrong-extension", "extension mismatch")):
        if setup.get(key):
            require(rows(step) == [dict(step=step, visible=True, preserved=True, published=False)]
                    and rows(step + "-cancel") ==
                    [dict(step=step + "-cancel", exited=True, code=0, window=False)],
                    f"{label} warning, recovery or release")
    if setup.get("publish_one"):
        selected = rows("publish-one")
        require(len(selected) == 1 and 0 < selected[0]["first"] == selected[0]["exclusive"] - 1,
                "single-frame output range")
        require(rows("seek") == [dict(step="seek", kind="publication", index=selected[0]["first"])],
                "unconfirmed single frame")
    if setup.get("options_probe"):
        require(setup.get("check_locks") and setup.get("scene_proof"), "incomplete menu probe")
        check_options(setup["dpi"], rows("record-menu"))
        sources = ["record-silent"]
        if setup.get("audio"):
            sources.append({"System": "record-system", "Microphone": "record-mic",
                            "Mixed": "record-mixed"}[setup["synthetic_input"]])
        require(rows("audio-toggle") == [dict(step="audio-toggle", checked=4, selected=[source])
                                         for source in sources], "audio selection state")
    if setup.get("option_keys"):
        order = ("record-audio", "record-video", "record-drawing", "record-timer",
                 "record-back", "delay-3", "delay-5", "delay-3")
        require(setup.get("options_probe") and rows("option-focus") == [
            dict(step="option-focus", id=key, back=i == len(order)-1) for i, key in enumerate(order)
        ], "recording toolbar focus order")
    if setup.get("check_locks"):
        require(rows("recording-options") == [dict(step="recording-options", phase=p, mutable=[])
                                               for p in ("running", "paused")],
                "active recording options not locked")
    for key, label in (("tiny_record", "tiny-record"), ("save_minimum", "minimum-save")):
        if setup.get(key):
            require(rows(label) == [dict(step=label, width=16, height=16)], "minimum size interaction")
    if setup.get("odd_selection"):
        require(setup.get("drawing") and
                rows("odd-recording") == [dict(step="odd-recording", width=640, height=360, restored=True)],
                "odd selection padding or restoration")
    if setup.get("drawing") and "cancel_with" in setup:
        cancel = setup["cancel_with"]
        require(cancel in ("Button", "Escape", "AltF4") and
                rows("discard") == [dict(step="discard", separate_ink=True, source_unchanged=True, via=cancel)],
                "recording cancellation")
        if cancel != "Button":
            require(rows("escape-menu") == [dict(step="escape-menu", option=o, closed=True) for o in
                                            ("record-video", "record-audio", "record-timer")],
                    "recording menu escape")
    if setup.get("options_probe") or setup.get("standard"):
        selected = [e["selected"] for e in rows("video-selection")]
        expected = [["record-30", "record-high"]] if setup.get("options_probe") else []
        if setup.get("standard"):
            expected.extend([["record-30", "record-high"], ["record-30", "record-standard"],
                             ["record-" + str(setup["fps"]), "record-standard"]])
        require(selected == expected, "quality selection")
    if setup.get("move_bars"):
        moves = rows("toolbar-drag")
        require([e["grip"] for e in moves] == ["anno-move", "record-drag"] and
                all(e["labeled"] and abs(e["dx"]) > 40 and
                    not (e["dy"] or e["other_dx"] or e["other_dy"]) for e in moves),
                "toolbar moved jointly or did not move")
    if setup.get("keyboard_probe"):
        require(rows("keyboard") == [dict(step="keyboard", save=True, mute=setup["audio"] and locked != "Direct")],
                "editor keyboard route")
    if setup.get("capture_loss"):
        parts = [name for name, flag in [("seek", "timeline"), ("crop", "crop_probe")] if setup.get(flag)]
        expected = [dict(step=step, part=part, state=state) for part in parts
                    for step, state in (("capture-held", 1), ("capture-lost", 0))]
        require(parts and [e for e in events if e["step"].startswith("capture-")] == expected,
                "client capture was not cancelled")
        if "crop" in parts:
            require(rows("crop-restored") == [dict(step="crop-restored", width=16, height=16)],
                    "crop not restored after capture loss")
    if setup.get("cross_bar"):
        stops = rows("drag-cancel")
        require([e["mode"] for e in stops] == ["escape", "cancelmode"] and
                not (stops[0]["dx"] or stops[0]["dy"]) and all(e["state"] == 0 for e in stops),
                "move cancellation")
        cross = rows("drag-cross")
        require(len(cross) == 1 and cross[0]["from"] == setup["dpi"] and
                cross[0]["to"] == 216-setup["dpi"] and cross[0]["affinity"] == 17 and
                not (cross[0]["state"] or cross[0]["other_dx"] or cross[0]["other_dy"]),
                "cross-screen move")
    if setup.get("window_probe"):
        chrome = rows("preview-chrome")
        require(len(chrome) == 1 and abs(chrome[0]["title_delta"]) >= 40 and
                chrome[0]["width_delta"] < -40 and chrome[0]["same_edit"], "preview move or resize")
    if setup.get("audio") and "synthetic_input" in setup:
        require(rows("audio-selection") == [dict(step="audio-selection", selected=setup["synthetic_input"],
                                                 initial="Silent")], "source selection")
    if setup.get("swap_keys"):
        require(len(rows("preview")) == 1 and rows("preview")[0]["hotkeys"] and
                rows("preview")[0]["swapped"], "remapped keys not exercised")
    if setup.get("external_focus"):
        focus = rows("external-focus")
        require([e["phase"] for e in focus] == ["countdown", "preview"] and
                all(e["escape"] and e["preserved"] for e in focus), "focus stolen")
    if setup.get("input_probe"):
        require(rows("drawing-keys") == [dict(step="drawing-keys", ignored_pause=True,
                                               ignored_finish=True, undo=True)], "drawing input stolen")
        require(rows("typing-keys") == [dict(step="typing-keys", sample_confirmed=True,
                                              ignored_pause=True, paused=setup["finish_paused"])],
                "text input stolen")
        require(len(rows("text-finish")) == 1 and rows("text-finish")[0]["retired"],
                "annotation window leaked")
    if setup.get("helper_exit"):
        helper = rows("helper-exit")
        if setup.get("helper_focus"):
            require([e.get("route") for e in helper] == ["dialog", "external"] and
                    helper[0].get("focus") in ("source", "preview") and
                    helper[1].get("focus") == "source" and
                    all(e.get("restored") is True for e in helper), "helper focus")
        else:
            require(len(helper) == 1 and "route" not in helper[0], "legacy helper proof")
        require(all(e["same_edit"] is True and e["published"] is False and e["error_shown"] is True
                    for e in helper), "failed helper recovery")
    cancelled = setup.get("cancel_gif", "None")
    phases = {"None": [], "Colors": ["Colors"], "Encoding": ["Encoding"], "Both": ["Colors", "Encoding"]}
    require([e["phase"] for e in rows("cancel-gif")] == phases[cancelled] and
            all(e["same_edit"] and not e["published"] for e in rows("cancel-gif")), "cancelled export")
    if setup.get("close_encoding"):
        require([e["phase"] for e in rows("cancel-gif") if e["close"]] == ["Encoding"],
                "closing during export")
    if setup.get("overwrite"):
        race = setup.get("replacement_race")
        if setup.get("in_place_race"):
            require(race and rows("same-file") == [dict(step="same-file", length=33, mtime_preserved=True,
                                                         new_bytes=True)], "same-file change not exercised")
        actions = [(False, False)] + ([(True, True)] if race else []) + [(True, False)]
        prompts = rows("overwrite-prompt")
        require([(e["accept"], e["race"]) for e in prompts] == actions and
                all(e["yes"] and e["no"] and e["target"] for e in prompts), "overwrite decisions")
        if race:
            retry = rows("overwrite-preserved")
            require(len(retry) == 1 and retry[0]["unchanged"] and retry[0]["same_edit"],
                    "intervening file replacement")


def check_recording_history(receipts, digest):
    expected = [dict(step=step, observations=4, origins=0, files=n, same_host=True, retired=True,
                     clipboard=False, sha256=digest if n else None)
                for n, step in enumerate(("before", "after"))]
    require(json.dumps(receipts, sort_keys=True) == json.dumps(expected, sort_keys=True),
            "image history changed or recording receipt mismatch")


def review(stamp, audit=False):
    require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp), "run ID")
    folder = ROOT / "host" / stamp
    setup = json.loads((folder / "setup.json").read_text(encoding="utf8"))
    status = json.loads((folder / "result.json").read_text(encoding="utf8"))
    require(status["status"] == "passed", "incomplete interactions")
    check_bindings(setup, status)
    fps = setup.get("fps", 60)
    require(fps in (30, 60), "requested cadence")
    version = setup.get("fixture_version", 1)
    require(version in (1, 2), "unsupported fixture version")
    dual = version == 2
    locked = setup.get("preview_lock", "None")
    direct = locked == "Direct"
    if direct:
        require(dual and all(not (folder / item).exists() for item in ("first.json", "first.png", "last.png")),
                "unexpected displayed frame after a failed decoder")
        box = json.loads((folder / "direct.json").read_text(encoding="utf8"))
        first = last = None
    else:
        box = json.loads((folder / "first.json").read_text(encoding="utf8"))
        first = displayed_frame(folder, box, "first", dual, setup)
        last = displayed_frame(folder, box, "last", dual, setup) if dual else None
    compact = folder / "compact.png"
    size = probe(compact, "-show_streams")["streams"][0]
    compact_frames = list(pixels(compact, size["width"], size["height"]))
    require(len(compact_frames) == 1, "compact preview count")
    receipts = folder / "recovery.jsonl"
    # The first run with layout checks pre-dates the setup flag. Older
    # proofs without either marker retain their original color checks.
    recovery = receipts.is_file()
    if "recovery_layout" in setup:
        require(setup["recovery_layout"] is recovery and recovery == (locked in ("Direct","Retry")),
                "missing or unexpected recovery checks")
    if recovery:
        require(0 < receipts.stat().st_size < 2048, "unbounded recovery receipts")
        recovery_layout([json.loads(line) for line in receipts.read_text("utf8").splitlines()], setup)
    theme_pixels(compact_frames[0], setup, recovery=recovery)
    speed = {"1x": 1, "1.5x": Fraction(3, 2), "2x": 2}[setup.get("speed", "1x")]
    sound_mode = setup.get("sound", "Original")
    require(sound_mode in ("Original", "Half", "Remove"), "audio setting")
    duration = Fraction(box["source_frames"], fps) if dual else None
    selected_one = setup.get("publish_one", False)
    overlong = setup.get("overlong_gif", False)
    seconds = setup.get("visible_seconds", 0)
    performance = None
    if dual:
        require(int(1000 * duration) == box["duration_ms"], "source frame and duration")
        if overlong:
            require(60 < duration <= 66, "full minute reference not recorded")
        elif seconds:
            require(seconds <= duration <= seconds+3, "continuous source duration")
        else:
            require(Fraction(98, 60) <= duration <= 8, "source duration")
        if setup.get("replay"):
            require(displayed_frame(folder, box, "ended", True, setup) == last, "replay did not end on last frame")
        if setup.get("playback_probe"):
            timing = json.loads((folder / "playback-rate.json").read_text(encoding="utf8"))
            require(timing["speed"] == setup["speed"] and
                    displayed_frame(folder, box, "rate-ended", True, setup) == last, "playback end")
            performance = playback_rate(timing, box["source_frames"], fps, speed)
        if selected_one:
            first = last = displayed_frame(folder, box, "seek-publication", True, setup)
            duration = Fraction(1, fps)
        duration /= speed
    gif, edited = setup["gif"], setup["edited"]
    sound = setup["audio"] and not gif and sound_mode != "Remove"
    mode = setup.get("synthetic_input", "Mixed")
    src = folder / ("video.gif" if gif else "video.mp4")
    events = [json.loads(line) for line in (folder / "review.jsonl").read_text(encoding="utf8").splitlines()]
    reference = system_reference(folder, audit) if setup.get("missing_media") else None
    interaction_proof(setup, events, reference)
    delayed = delay_checks.receipts(setup, events)
    if setup.get("device_proof"):
        meta = probe(folder / "record-1-device-timeout.png", "-show_streams")["streams"][0]
        dpi = setup["dpi"]
        require(meta["codec_name"] == "png" and
                (meta["width"], meta["height"]) == (620*dpi//96, 60*dpi//96), "device alert geometry")
    if setup.get("audio_proof"):
        # The preview includes a native resize frame outside the GPUI client.
        # Use the Win32 client measurement independently checked against the
        # complete first-frame image. The floating toolbar is borderless.
        dpi = setup["dpi"]
        require(box["y"] == 40 * dpi // 96 and box["x"] == 0
                and box["client_width"] == box["width"], "unexpected preview title geometry")
        toolbar = (620 * dpi // 96, 60 * dpi // 96)
        for phase, expected in (("denied", toolbar), ("timeout", toolbar),
                                ("preview", (box["client_width"], 32 * dpi // 96))):
            meta = probe(folder / f"record-1-audio-{phase}.png", "-show_streams")["streams"][0]
            actual = (meta["width"], meta["height"])
            require(actual == expected, "audio alert image dimensions")
    if setup.get("missing_media"):
        feedback = next(event for event in events if event["step"] == "missing-media")
        picture = folder / "missing-media.png"
        require(picture.is_file() == feedback["picture"], "media feedback capture permission")
        if feedback["picture"]:
            metadata = probe(picture, "-show_streams")["streams"][0]
            require((metadata["width"], metadata["height"]) ==
                    (feedback["client_width"], feedback["client_height"]), "media feedback image")
    if selected_one:
        selection = next(e for e in events if e["step"] == "publish-one")
        require(selection["exclusive"] <= box["source_frames"], "selection outside source")
    if setup.get("move_bars"):
        dragged = [json.loads(line) for line in (folder / "moving.jsonl").read_text(encoding="utf8").splitlines()]
        require(len(dragged) == 2 and all(e["captured"] for e in dragged) and
                any(e["grip"] == "record-drag" and e["owner"] and e["move_loop"] for e in dragged),
                "native capture or move loop missing")
    saved = [e for e in events if e["step"] == "saved"]
    with src.open("rb") as product:
        digest = hashlib.file_digest(product, "sha256").hexdigest().upper()
    require(len(saved) == 1 and saved[0]["sha256"] == digest, "publication changed")
    if setup.get("history"):
        require(not gif and saved[0]["type"] == "mp4", "expected a recording MP4")
        checks = (folder / "history.jsonl").read_text(encoding="utf8").splitlines()
        check_recording_history([json.loads(line) for line in checks], digest)
    leases = [e for e in events if e["step"] == "read-lock"]
    if leases and not (edited or gif or selected_one) and speed == 1 and sound_mode == "Original":
        require(leases[0]["digest"] == digest and leases[0]["length"] == src.stat().st_size,
                "sealed raw source differs from recovered output")
    tracks = probe(src, "-show_streams")["streams"]
    require(len(tracks) == 1 + sound, "stream count")
    v = next(t for t in tracks if t["codec_type"] == "video")
    require(v["codec_name"] == ("gif" if gif else "h264"), "video format")
    w, h = v["width"], v["height"]
    small = setup.get("tiny_record") or setup.get("save_minimum")
    if small:
        require((w, h) == (16, 16), "wrong minimum frame size")
    elif edited:
        require(abs(w-480) <= 4 and abs(h-270) <= 4 and w % 2 == h % 2 == 0, "crop mapping")
    else:
        require((w, h) == (640, 360), "wrong full frame")
    base = Fraction(v["time_base"])
    rows = probe(src, "-select_streams", "v:0", "-show_frames", "-show_entries",
                 "frame=pts,duration,key_frame,color_space,color_range,color_transfer,color_primaries")["frames"]
    require(rows[0]["pts"] == 0 and len(rows) == int(v["nb_frames"]), "frame origin and count")
    output_fps = 15 if gif else fps
    if duration is not None:
        require(len(rows) == math.ceil(output_fps * duration), "source and product length differ")
    colorspace = {"color_range": "tv", "color_space": "bt709",
                  "color_primaries": "bt709", "color_transfer": "bt709"}
    if selected_one:
        require(len(rows) == 1 and dual, "one-frame export")
    if gif:
        if not selected_one:
            require(25 <= len(rows) * speed and len(rows) <= 120, "animated GIF")
        verify_gif(src, len(rows), duration)
    else:
        require(Fraction(v["avg_frame_rate"]) == fps, "output cadence")
        if overlong:
            require(60*fps < len(rows) <= 66*fps, "long output truncated")
        elif seconds:
            require(seconds*fps <= len(rows) <= (seconds+3)*fps, "continuous output truncated")
        elif not selected_one:
            require(98*fps//60 <= len(rows)*speed and len(rows) <= 8*fps, "output length")
        require(v["profile"] == "High" and v["pix_fmt"] == "yuv420p" and
                all(v.get(k) == value for k, value in colorspace.items()), "H.264 policy")
        require(abs(Fraction(v["duration"]) - Fraction(len(rows), fps)) <= base + Fraction(1, 1_000_000),
                "video duration")
    ids = []
    seen = 0
    chart = []
    flashes = []
    ink_pixels = None
    if setup.get("ink_probe", "None") != "None" and (
            setup.get("ink_affinity") == 17 or (folder / "drawing-paths.jsonl").is_file()):
        ink_pixels = InkPixels()
    for ix, image in enumerate(pixels(src, w, h)):
        if ink_pixels is not None:
            ink_pixels.read(image)
        if setup.get("shaped"):
            check_frame(image)
        pts = rows[ix]["pts"] * base
        require(abs(pts - Fraction(ix, output_fps)) <= base, "timestamp")
        if not gif:
            require(all(rows[ix].get(k) == v for k, v in colorspace.items()), "decoded frame color")
        if small:
            ids.append(compact_marker(image))
            seen += 1
            continue
        if edited:
            # Centered 480x270 crop with 2px chroma alignment and DPI rounding.
            colors = image[60, [121, 250, 385, 472]].astype(np.int16)
            if dual:
                ids.append(marker(image, 106 + np.arange(18)*24 - (640-w)//2, 214 - (360-h)//2))
        else:
            colors = image[105, [201, 330, 465, 552]].astype(np.int16)
            ids.append(marker(image, 16 + np.arange(18)*32, 23))
            if dual:
                require(ids[-1] == marker(image, 106 + np.arange(18)*24, 214), "torn marker")
        check_colors(colors)
        if setup.get("visible_passes"):
            impulse = image[105, 72]
            require(np.all(impulse > 200) or np.all(impulse < 55), "ambiguous reference flash")
            flashes.append(int(np.all(impulse > 200)))
        if setup.get("fine_lines"):
            chart.append(resolution_chart(image))
        seen += 1
    require(seen == len(rows) and (not dual or len(ids) == seen), "partial decode")
    pause = json.loads((folder / "pause.json").read_text(encoding="utf8")) if dual else None
    terminal = None
    if setup.get("finish_paused"):
        terminal = json.loads((folder / "pause-tail.json").read_text(encoding="utf8"))
        active = box["source_frames"] * 1000 / fps
        tolerance = 1000/fps + 1
        require(terminal["active_lower_ms"]-tolerance <= active <= terminal["active_upper_ms"]+tolerance,
                "paused time incorrectly included in recording")
        if setup.get("reject_switch"):
            # No new tail is allowed after denial. The independently
            # timestamped pre-pause slot must remain the final video sample.
            require(setup.get("switch_proof") and setup.get("ink_probe") == "Commit" and
                    1210 <= terminal["paused_lower_ms"] <= terminal["paused_upper_ms"] and
                    len(ids) > 1 and ((ids[-1]-ids[-2]) % (1 << 18))*5 < 750,
                    "unapproved final replacement after denial")
            terminal = None
    stationary = None
    if setup.get("motion", "Moving") != "Moving":
        motion = json.loads((folder / "motion.json").read_text(encoding="utf8"))
        require(motion["mode"] == setup["motion"] and dual and not (selected_one or gif or edited or direct)
                and speed == 1 and not terminal, "stationary reference")
        stationary = held_content(ids, first, last, fps, pause, motion)
        rate = min(stationary["rates"], default=None)
    elif selected_one:
        require(ids == [first], "exported another frame")
        rate = None
    elif direct:
        rate = moving_source(ids, output_fps, pause, terminal)
    else:
        rate = confirm_sequence(ids, first, last, output_fps, pause, terminal) if ids else None
    rms = segments = None
    if sound:
        audio = next(t for t in tracks if t["codec_type"] == "audio")
        require(audio["codec_name"] == "aac" and int(audio["sample_rate"]) == 48000 and
                audio["profile"] == "LC" and audio["channels"] == 2, "AAC policy")
        if (sound_mode == "Original" and mode == "Mixed" and speed > 1 and
                not selected_one and fps <= len(rows) < 2*fps):
            segments = tone_segments.analyze(src, ids, fps)
        elif sound_mode == "Original":
            audio_stream(src, mode, len(rows), fps)
        rms = single_audio(src, fps) if selected_one else verify_gain(src, len(rows), fps, mode, sound_mode == "Half")
    regular = ids[:-1] if terminal else ids
    report = dict(codec=v["codec_name"], frames=seen, width=w, height=h, dynamic_hz=rate,
                  audio=sound, first_displayed_id=first, first_encoded_id=ids[0] if ids else None,
                  last_displayed_id=last, last_encoded_id=ids[-1] if ids else None,
                  pause_gap_ms=int(max(np.diff(regular) % (1 << 18)) * 5) if len(regular) >= 2 else None,
                  fixture_version=version, speed=float(speed), mixed_rms=rms if mode == "Mixed" else None)
    if setup.get("busy_bindings"):
        report["busy_bindings"] = dict(external=setup["external_keys"], released=status["released_keys"])
    if delayed:
        delay_checks.markers(setup)
        revised = setup.get("preview_notice_revision") == 2
        shown = delayed[1] if revised else delayed[3]
        release = delayed[4] if revised else delayed[3]
        deadlines = (delayed[0], delayed[3] if revised else delayed[2])
        pictures = []
        stems = ["preview-delay-visible", "preview-delay-cleared"]
        if revised:
            stems += ["preview-delay-resumed", "first"]
        for stem in stems:
            card = folder / (stem + ".png")
            meta = probe(card, "-show_streams")["streams"][0]
            width, height = meta["width"], meta["height"]
            require((width, height) == (box["client_width"], box["client_height"]), "notice window size")
            decoded = list(pixels(card, width, height))
            require(len(decoded) == 1, "notice screenshot")
            theme_pixels(decoded[0], setup)
            pictures.append(decoded[0])
        resumed = "preview-delay-resumed" if revised else "preview-delay-cleared"
        require(displayed_frame(folder, box, resumed, True, setup) == first,
                "resumed after another frame")
        report["slow_preview"] = dict(
            **delay_checks.appearance(shown, *pictures[:2], setup["dpi"]),
            visible_ms=[row["visible_ms"] for row in deadlines],
            toolbar_intersects=[row["toolbar_intersects"] for row in deadlines],
            cancelled=True, resumed=True, keyboard=True)
        if revised:
            report["slow_preview"].update(
                delay_checks.recovered(release, pictures[0], pictures[2], pictures[3]),
                auto_withdrawn=True, focused_close=True, manual_close_ms=shown["clear_ms"],
                auto_close_ms=release["clear_ms"], retired_ms=release["retired_ms"])
    if setup.get("shaped"):
        report["shape"] = check_shape(folder, setup, events)
    if stationary:
        report["stationary"] = stationary
        report["pause_gap_ms"] = None
    if terminal:
        report["paused_end_gap_ms"] = int((ids[-1]-ids[-2]) % (1 << 18) * 5)
    if selected_one:
        report["source_index"] = selection["first"]
    if performance:
        report["playback"] = performance
    if segments:
        report["phase_spectra"] = segments
    if leases:
        report["preview_lock"] = locked
        report["export_lock"] = setup["export_lock"]
        report["original_bytes_equal_output"] = leases[0]["digest"] == digest
    if mode != "Mixed":
        report["synthetic_input"] = mode
        report["single_rms"] = rms
    capture_loss = setup.get("capture_loss", False)
    if setup.get("timeline"):
        require(dual and speed == 1 and not gif, "timeline fixture requires 1x MP4")
        report["seeks"] = seek_frames(events, rows, ids, lambda name:
                                      displayed_frame(folder, box, "seek-" + name, True, setup), capture_loss)
    if setup.get("crop_probe"):
        report["minimum_crop"] = crop_hits(folder, capture_loss)
    if setup.get("ink_probe", "None") != "None":
        report["ink"] = check_ink(setup, events, ids, last, rows[-1]["pts"], base)
        if ink_pixels is not None:
            report["encoded_ink"] = ink_pixels.finish(setup, events)
    exits = folder / "quit.jsonl"
    if setup.get("quit_during", "None") != "None":
        require(0 < exits.stat().st_size <= 64*1024, "quit receipt size")
        checks = [json.loads(line) for line in exits.read_text(encoding="utf8").splitlines()]
        report["quit"] = check_quit(setup, status, checks, events, digest)
        surfaces = json.loads((folder / "quit-surfaces.json").read_text(encoding="utf8"))
        require(surfaces == next(e for e in checks if e["step"] == "blocked")["surfaces"],
                "quit surface sample mismatch")
    else:
        require(not exits.exists() and all(e["step"] != "quit-blocked" for e in events),
                "unexpected quit trial")
    if setup.get("fine_lines"):
        require(len(chart) == seen, "missing resolution charts")
        report["min_line_contrast"] = np.min(chart, axis=0).round(3).tolist()
    if setup["theme"] == "system":
        report["observed_theme"] = setup["observed_theme"]
    if setup.get("visible_passes"):
        readings = visible.inspect(folder, src, setup, ids, flashes, audit)
        report["visible"] = dict(passes=len(readings), rate_min_hz=min(r["rate_hz"] for r in readings),
                                 max_residual_ms=max(r["max_residual_ms"] for r in readings),
                                 review=sorted({s for r in readings for s in r["review"]}))
    if setup.get("sound_layout"):
        report["sound_layout"] = inspect_layout(folder, setup, pixels)
    if not audit:
        with (folder / "host-decode.json").open("x", encoding="utf8") as out:
            json.dump(report, out)
    print(report)
    if setup.get("visible_passes"):
        require(not report["visible"]["review"], "independent visible presentation thresholds")
    if "quit" in report:
        require(report["quit"]["protected"] is not False, "active recording quit surfaces were not excluded")
    return report


if __name__ == "__main__":
    if len(sys.argv) < 2 or sys.argv[2:] not in ([], ["--audit"]):
        raise SystemExit("use a run ID with optional --audit")
    checked(review, sys.argv[1], bool(sys.argv[2:]))
