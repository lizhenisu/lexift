"""Read only the pinned, sealed, silent effect fixture. Never save image data."""
from fractions import Fraction
import hashlib
import json
from pathlib import Path
import re
import runpy
import sys

import numpy as np

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from verify import ROOT, check_colors, probe, require
from scene import CONTROLS, same

HOST = runpy.run_path(str(HERE / "host-output.py"))
COLOR = {"color_range": "tv", "color_space": "bt709", "color_primaries": "bt709", "color_transfer": "bt709"}
LAYER_STEPS = [("mask", True), ("lens", True), ("running", False), ("paused", True),
               ("pen", False), ("resumed", False), ("finish", False)]
STAGES = np.arange(6) * 42 + 20
OUTER = 16 + np.arange(18) * 32
INNER = 106 + np.arange(18) * 24
PAPER = np.array([51, 85, 170])
PEN_Y, PEN_X = np.mgrid[232:350, 442:630]
PEN_T = np.clip(((PEN_X-462)*146 + (PEN_Y-246)*84) / (146**2+84**2), 0, 1)
PEN_DISTANCE = np.hypot(PEN_X-462-PEN_T*146, PEN_Y-246-PEN_T*84)
# Match the 12-DIP round-capped brush. A three-pixel margin absorbs
# subpixel pointer alignment, antialiasing and the two-pixel chroma footprint.
PEN_MASKS = {dpi: (PEN_DISTANCE <= 6*dpi/96-3, PEN_DISTANCE > 6*dpi/96+3) for dpi in (96, 120)}
PEN_BINS = np.clip((PEN_X - 462) * 4 // 146, 0, 3)


def check_setup(setup, layers, actions, profile, sha):
    fps = setup["fps"]
    require(setup["profile"] == profile and setup["sha256"] == sha and
            setup["source"] == "guarded synthetic rear HWND" and setup["dynamic_ink"] is True and
            setup["fixture_version"] == 3 and setup["ink_affinity"] == 17 and
            setup["language"] in ("zh", "en") and setup["dpi"] in (96, 120) and fps in (30, 60) and
            setup["motion"] == "Moving" and setup["speed"] == "1x" and setup["ink_probe"] == "None" and
            type(setup["finish_paused"]) is bool and
            all(setup[k] is False for k in ("audio", "gif", "standard", "edited", "scene_proof", "drawing")),
            "effect scope")
    require(same(layers, [dict(phase=phase, drawing=visible, ink=17, plane=17, tools=17, bar=17, owned=True)
                          for phase, visible in LAYER_STEPS]), "control exclusion")
    require(same(actions, [
        dict(step="ready", controls=CONTROLS, dpi=setup["dpi"]),
        dict(step="video-selection", selected=["record-30", "record-high"]),
        dict(step="video-selection", selected=[f"record-{fps}", "record-high"]),
        dict(step="recording-options", phase="running", mutable=[]),
        dict(step="recording-options", phase="paused", mutable=[]),
    ]), "unexpected recording controls")


def check_paths(paths, dpi):
    expected = [(tool, phase) for tool in ("anno-mosaic-area", "anno-lens", "anno-pencil")
                for phase in ("before", "activated")]
    require(len(paths) == len(expected), "incomplete drawing paths")
    for row, (tool, phase) in zip(paths, expected):
        require(row["tool"] == tool and row["when"] == phase and row["dpi"] == dpi and
                type(row["plane_focus"]) is bool and (phase == "before" or row["plane_focus"]) and
                type(row["tools_height"]) is int and type(row["tools_bottom"]) is int and
                0 < row["tools_height"] <= row["tools_bottom"] < 245 and
                "target" not in row and "point" not in row, "unverified drawing path")


def check_stream(tracks, rows, fps):
    require(fps in (30, 60) and len(tracks) == 1, "unexpected tracks")
    v = tracks[0]
    require(v["codec_type"] == "video" and v["codec_name"] == "h264" and
            v["profile"] == "High" and v["pix_fmt"] == "yuv420p" and
            (v["width"], v["height"]) == (640, 360) and Fraction(v["avg_frame_rate"]) == fps and
            all(v.get(k) == value for k, value in COLOR.items()), "video policy")
    base = Fraction(v["time_base"])
    require(0 < base <= Fraction(1, fps) and 98*fps//60 <= len(rows) <= 8*fps and
            len(rows) == int(v["nb_frames"]) and rows[0]["pts"] == 0 and
            abs(Fraction(v["duration"]) - Fraction(len(rows), fps)) <= base + Fraction(1, 1_000_000),
            "video duration or frame count")
    for i, row in enumerate(rows):
        require(all(row.get(k) == value for k, value in COLOR.items()), "decoded frame color")
        require(abs(row["pts"] * base - Fraction(i, fps)) <= base and
                (not i or row["pts"] > rows[i-1]["pts"]), "timestamp")
    return base


def max_error(pixels, wanted):
    return int(np.max(np.abs(pixels.astype(np.int16) - wanted)))


def checker(image, xs, mean):
    ys = np.arange(270, 310, 4)
    reference = np.where((ys[:, None] ^ xs) & 4, -56, 56) + mean
    require(max_error(image[np.ix_(ys, xs)], reference[..., None]) <= 24, "raw checker")


def observe(image, dpi=96):
    require(image.shape == (360, 640, 3) and image.dtype == np.uint8, "partial decode")
    mark = HOST["marker"](image, OUTER, 23)
    require(mark < 262142 and HOST["marker"](image, INNER, 214) == mark, "torn marker")
    check_colors(image[105, [201, 330, 465, 552]].astype(np.int16))
    for strip in (image[1:3, 20:620], image[357:359, 252:620], image[64:338, 0:2],
                  image[64:338, 638:640], image[168:186, 8:631], image[241:340, 434:446]):
        require(max_error(strip, PAPER) <= 24, "unexpected border or control")
    stage = int(np.argmin(np.abs(STAGES - float(image[117:132, 592:620].mean()))))
    require(max_error(image[117:132, 592:620], STAGES[stage]) <= 14, "phase marker")
    phase = 2 if stage == 5 else (mark >> 5) & 1
    mean = (64, 192, 128)[phase]
    require(max_error(image[73:88, 594:618], mean) <= 16, "phase and clock differ")
    checker(image, np.arange(210, 233, 4), mean)
    if stage == 0:
        checker(image, np.arange(82, 163, 4), mean)
    mask_error = 0
    if stage >= 2:
        # The entire interior must be filtered. One unprocessed checker
        # island can expose the source even where the average looks right.
        mask_error = max_error(image[274:298, 88:162], mean)
        require(mask_error <= 24, "stale or missing mosaic")
    first, second = [(32, 144), (224, 112), (128, 24)][phase]
    lens_error = 0
    if stage <= 2:
        require(max_error(image[272:290, 306:314], first) <= 24 and
                max_error(image[272:290, 374:382], second) <= 24 and
                max_error(image[272:290, 278:288], PAPER) <= 24, "changed lens reference")
    if stage >= 4:
        # 96x48 source, 1.5x centered output. Two witnesses lie outside
        # the original region and two change stripe at the new scale.
        for x, wanted in ((284, first), (314, second), (374, first), (404, second)):
            lens_error = max(lens_error, max_error(image[273:287, x-2:x+3], wanted))
        require(lens_error <= 24, "stale or unscaled lens")
    r, g, b = image[232:350, 442:630].astype(np.int16).transpose(2, 0, 1)
    ink = (r > 123) & (r-g > 33) & (r-b > 28)
    core, outside = PEN_MASKS[dpi]
    require(not np.any(ink & outside), "unrelated stroke")
    counts = np.bincount(PEN_BINS[ink], minlength=4)
    require(not ink.any() or (np.all(counts >= 20) and np.all(ink[core])), "incomplete pen line")
    if ink.any():
        center = image[232:350, 442:630][PEN_DISTANCE <= 1]
        require(max_error(center, [217, 71, 43]) <= 24, "wrong pen color")
    return dict(marker=mark, stage=stage, phase=phase, pen=int(counts.sum()),
                mosaic=mask_error, lens=lens_error)


def evaluate(samples, rows, base, fps, pause, tail, clock, slot):
    require(len(samples) == len(rows) and samples, "partial decode")
    ids = [s["marker"] for s in samples]
    stages = [s["stage"] for s in samples]
    require(stages == sorted(stages) and set(stages) == set(range(6)), "missing or reversed phase")
    rate = HOST["moving_source"](ids, fps, pause, tail)
    gaps = np.diff(ids) % (1 << 18)
    resume = int(np.flatnonzero(gaps >= 150)[0]) + 1
    require(stages[resume-1] == stages[resume] == 4 and
            all((s["pen"] > 0) == (i >= resume) for i, s in enumerate(samples)),
            "paused stroke not aligned with resume")
    for segment in (samples[:resume], samples[resume:]):
        both = [s for s in segment if s["stage"] == 4]
        require(len(both) >= fps//2 and {s["phase"] for s in both} == {0, 1},
                "missing dynamic source changes")
    require(stages.count(0) >= fps//5 and stages.count(2) >= fps//3 and
            stages.count(5) <= (1 if tail else fps), "insufficient effect observation")
    if tail:
        active_ms = len(rows)*1000/fps
        margin = 1000/fps+1
        require(tail["active_lower_ms"]-margin <= active_ms <= tail["active_upper_ms"]+margin,
                "paused time incorrectly included")
    require(all(type(n) is int and n >= 0 for n in (*clock.values(), *slot.values())) and
            clock["frequency"] > 0 and clock["pid"] == slot["pid"] > 0 and slot["request"] > 0 and
            0 < clock["trigger"] <= clock["preview"], "capture identity")
    trigger = clock["trigger"] * 10_000_000 // clock["frequency"]
    shown = clock["preview"] * 10_000_000 // clock["frequency"]
    require(trigger <= slot["fresh"] <= slot["source"] <= slot["sealed"] <= shown,
            "stale final grant")
    require(slot["fps"] == fps and slot["frames"] == len(rows) and
            slot["pts"] == (len(rows)-1)*10_000_000//fps and
            abs(rows[-1]["pts"]*base-Fraction(slot["pts"], 10_000_000)) <= base and
            slot["marker"] == ids[-1] and samples[-1]["phase"] == 2, "wrong terminal frame")
    return dict(status="passed", frames=len(rows), fps=fps, visible_hz=float(rate),
                ending_paused=bool(tail), resumed_index=resume, final_marker=ids[-1],
                pts_100ns=slot["pts"], fresh_to_source_ms=(slot["source"]-slot["fresh"])/10_000,
                counts=[stages.count(i) for i in range(6)], stroke_min=min(s["pen"] for s in samples[resume:]),
                mosaic_peak=max(s["mosaic"] for s in samples), lens_peak=max(s["lens"] for s in samples))


def verified_file(path, maximum):
    require(path.resolve(strict=True) == path and path.is_file() and path.stat().st_nlink == 1 and
            0 < path.stat().st_size <= maximum, "file ownership")
    return path


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest().upper()


def pinned_clip(path):
    # The active preview holds a DELETE access lease until explicit discard.
    # Open only for reading, permit existing cleanup and deny all writers.
    # fd: lets both FFmpeg tools seek on this object without copying the movie.
    import ctypes as c
    from ctypes import wintypes as w
    import msvcrt
    import os
    import stat

    kernel = c.WinDLL("kernel32", use_last_error=True)
    create = kernel.CreateFileW
    create.argtypes = (w.LPCWSTR, w.DWORD, w.DWORD, w.LPVOID, w.DWORD, w.DWORD, w.HANDLE)
    create.restype = w.HANDLE
    handle = create(str(path), 0x80000000, 1 | 4, None, 3, 0x00200000, None)
    if handle == w.HANDLE(-1).value:
        raise c.WinError(c.get_last_error())
    try:
        fd = msvcrt.open_osfhandle(handle, os.O_RDONLY | os.O_BINARY)
    except BaseException:
        kernel.CloseHandle(w.HANDLE(handle))
        raise
    try:
        current = os.fstat(fd)
        require(stat.S_ISREG(current.st_mode) and current.st_nlink == 1 and
                0 < current.st_size <= 64 * 1024 * 1024 and os.path.samestat(current, path.stat()),
                "recording handle changed")
        return os.fdopen(fd, "rb", buffering=0)
    except BaseException:
        os.close(fd)
        raise


def hash_handle(file):
    file.seek(0)
    return hashlib.file_digest(file, "sha256").hexdigest().upper()


def inspect(stamp, profile, sha, leaf, expected, state):
    require(re.fullmatch(r"[0-9]{8}T[0-9]{6}\.[0-9]{7}Z", stamp) and
            re.fullmatch("[a-f0-9]{32}", profile) and
            re.fullmatch(r"lexift-next-[a-zA-Z0-9_-]{4,32}\.part\.mp4", leaf) and
            all(re.fullmatch("[A-F0-9]{64}", h) for h in (sha, expected)), "invalid scope")
    folder = ROOT / "host" / stamp

    def read(name):
        return verified_file(folder / name, 16384).read_text(encoding="utf-8-sig")

    def one(name):
        return json.loads(read(name + ".json"))

    def many(name):
        return [json.loads(line) for line in read(name + ".jsonl").splitlines()]

    setup = one("setup")
    check_setup(setup, many("effect-layers"), many("review"), profile, sha)
    check_paths(many("drawing-paths"), setup["dpi"])
    require(digest(verified_file(HERE / "EffectsCard.cs", 65536)) == setup["card_sha256"],
            "changed card source")
    scratch = ROOT.parent / "m3" / "profiles" / profile
    clip = verified_file(scratch / "Recording" / leaf, 64*1024*1024)
    require(list(clip.parent.iterdir()) == [clip], "unexpected private movie")
    clock, slot = one("effect-clock"), one("effect-slot")
    require(verified_file(scratch / "ready", 32).read_text() == str(clock["pid"]), "wrong host")
    fps = setup["fps"]
    pause = one("pause")
    tail = one("pause-tail") if setup["finish_paused"] else None
    require((folder / "pause-tail.json").exists() == bool(tail), "pause scope")
    with pinned_clip(clip) as stream:
        require(hash_handle(stream) == expected, "changed sealed movie")
        tracks = probe(stream, "-show_streams")["streams"]
        rows = probe(stream, "-select_streams", "v:0", "-show_frames", "-show_entries",
                     "frame=pts,duration,key_frame,color_space,color_range,color_transfer,color_primaries")["frames"]
        base = check_stream(tracks, rows, fps)
        samples = []
        for ix, image in enumerate(HOST["pixels"](stream, 640, 360)):
            state["index"] = ix
            require(ix < len(rows), "extra frame")
            samples.append(observe(image, setup["dpi"]))
        state.pop("index", None)
        result = evaluate(samples, rows, base, fps, pause, tail, clock, slot)
        require(hash_handle(stream) == expected, "changed during decode")
    result.update(sha256=expected, card=setup["card_sha256"], language=setup["language"], dpi=setup["dpi"])
    return result


if __name__ == "__main__":
    status = {}
    try:
        print(json.dumps(inspect(*sys.argv[1:], state=status)))
    except Exception as error:
        # Keep the error category and checker line without copying decoder
        # stderr, a local pathname, a frame, or an untrusted exception text.
        trace = error.__traceback__
        while trace is not None:
            if trace.tb_frame.f_code.co_filename == __file__:
                status["line"] = trace.tb_lineno
            trace = trace.tb_next
        status["fault"] = type(error).__name__
        if isinstance(error, OSError):
            status["os_error"] = getattr(error, "winerror", None)
        reason = str(error) if isinstance(error, AssertionError) else ""
        status.update(status="failed", reason=reason if re.fullmatch(r"[a-zA-Z0-9 -]{2,64}", reason)
                      else "unverified input or decoder error")
        print(json.dumps(status))
        sys.exit(1)
