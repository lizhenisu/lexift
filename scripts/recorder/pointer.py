"""Independent video oracle for the silent two-monitor cursor fixture only."""
from collections import Counter
from fractions import Fraction
import hashlib
import io
import json
import mmap
import os
from pathlib import Path
import re
import stat
import sys

import numpy as np

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from verify import check_colors, probe, require, stream

PROFILES = HERE.parents[1] / "target" / "m3" / "profiles"
EXE = "lexift-next-pointer-proof.exe"
ARM = "pointer-proof-arm-"
PRIVATE = "--recording-pointer-proof"
WINDOW = "--recording-window-pointer-proof"
READY = "pointer-proof-ready"
DONE = "pointer-proof-complete.json"
MP4 = "pointer-proof-clip.mp4"
NEEDED = ("LEXIFT_POINTER_PROOF_ID", EXE, READY, DONE)
RANGE = dict(color_range="tv", color_space="bt709", color_primaries="bt709", color_transfer="bt709")
BASE, INK = (51, 85, 170), (27, 187, 77)
PINK, YELLOW = (247, 22, 196), (246, 233, 28)
MIX_INK, MIX_BASE = (141, 93, 38), (153, 42, 85)
WHITE, BLACK, INVERT = (255, 255, 255), (0, 0, 0), (228, 68, 178)

# Absolute coordinates in decoded physical pixels, exclusive right and bottom.
# No producer stage log, cursor offsets or renderer-generated image is read.
CELLS = {
    "near": [(152, 248, 184, 280, PINK), (120, 280, 152, 312, MIX_INK), (152, 280, 184, 312, YELLOW)],
    "far": [(296, 248, 328, 280, PINK), (264, 280, 296, 312, MIX_INK), (296, 280, 328, 312, YELLOW)],
    "mono": [(296, 248, 328, 280, INVERT), (264, 280, 296, 312, WHITE), (296, 280, 328, 312, BLACK)],
    "left": [(0, 248, 32, 280, PINK), (0, 280, 32, 312, YELLOW)],
    "right": [(608, 280, 640, 312, MIX_BASE)],
    "top": [(592, 0, 624, 32, MIX_BASE), (624, 0, 640, 32, YELLOW)],
    "bottom": [(432, 328, 464, 360, PINK)],
    "tail": [(224, 248, 256, 280, PINK), (192, 280, 224, 312, MIX_INK), (224, 280, 256, 312, YELLOW)],
    "before": [], "hidden": [],
}
ROUTE = ("before", "near", "far", "mono", "left", "right", "top", "bottom")
# Transparent quadrants, untouched ink, surrounding background and all previous
# locations (including hidden and tail frames) must retain the original colors.
GUARDS = {(120, 248, 152, 280), (264, 248, 296, 280), (192, 248, 224, 280),
          (608, 248, 640, 280), (400, 328, 432, 360), (72, 248, 104, 312),
          (348, 248, 372, 312), (40, 248, 56, 312), (472, 328, 504, 360)}
GUARDS |= {item[:4] for cells in CELLS.values() for item in cells}


def pose(index, count):
    require(90 <= count <= 180 and 0 <= index < count, "frame range")
    if index == count - 1:
        return "tail"
    return ROUTE[index // 10] if index < 80 else "hidden"


def expected(stage, x, y):
    for left, top, right, bottom, color in CELLS[stage]:
        if left <= x < right and top <= y < bottom:
            return color
    return INK if 64 <= x < 380 and 240 <= y < 326 else BASE


def boundary(frame, stage, horizontal, axis, center):
    # Check each side of a seam separately. At the four clipped edges the
    # last visible physical column / row must still belong to the pointer.
    left, right = axis - 1, axis
    candidates = []
    for index in (left, right):
        if 0 <= index < (640 if horizontal else 360):
            x, y = (index, center) if horizontal else (center, index)
            pixels = frame[y-4:y+4, x] if horizontal else frame[y, x-4:x+4]
            candidates.append((pixels.mean(axis=0), np.array(expected(stage, x, y))))
    for actual, wanted in candidates:
        require(np.max(abs(actual - wanted)) <= 42, "clipped edge")
        for _, other in candidates:
            if not np.array_equal(other, wanted):
                require(np.sum((actual - wanted)**2) < np.sum((actual - other)**2), "hotspot shift")


def inspect(frame, stage):
    require(frame.shape == (360, 640, 3), "physical extent")
    check_colors(frame[104, [210, 330, 467, 560]].astype(np.int16))
    marks = []
    for y, start, step in ((28, 24, 32), (218, 114, 24)):
        row = frame[y, start + step * np.arange(18)]
        require(np.all((row.max(axis=1) < 40) | (row.min(axis=1) > 214)), "ambiguous source")
        marks.append(int((row[:, 0] > 127) @ (1 << np.arange(18))))
    require(marks[0] == marks[1] and marks[0] < 262142, "source mismatch")
    for l, t, r, b in GUARDS:
        color = expected(stage, (l + r)//2, (t + b)//2)
        # Every 4 x 4 patch, not just the center, must match. Avoid lossy
        # codec seams here. We check the exact seam separately below.
        cells = frame[t+4:b-4, l+4:r-4].reshape((b-t-8)//4, 4, (r-l-8)//4, 4, 3)
        require(np.max(abs(cells.mean(axis=(1, 3)) - color)) <= 24, "ink or pointer color")
    for l, t, r, b, _ in CELLS[stage]:
        for x in (l, r):
            boundary(frame, stage, True, x, (t + b)//2)
        for y in (t, b):
            boundary(frame, stage, False, y, (l + r)//2)
    return marks[0]


def cadence(ids):
    delta = np.diff(ids) % (1 << 18)
    require(np.max(delta, initial=0) <= 800, "source order")
    rate = (1 + int(np.count_nonzero(delta))) * 30 / len(ids)
    require(rate >= 27, "source cadence")
    return rate


def report(data, dpi, window=False):
    fixed = dict(schema=2 if window else 1, dpi=dpi, width=640, height=360, fps=30, audio_samples=0)
    fields = set(fixed) | {"source_frames", "frames", "updates", "stop_us"}
    require(set(data) == fields and all(type(data[k]) is int for k in fields - {"stop_us"}), "receipt")
    require(all(data[k] == v for k, v in fixed.items()), "session profile")
    count = data["frames"]
    require(90 <= count <= 180 and data["source_frames"] > 0 and data["updates"] * 30 >= 27 * count,
            "submission rate")
    stops = data["stop_us"]
    require(isinstance(stops, list) and len(stops) == 5 and
            all(type(s) is int and 0 <= s < 2**32 - 1 for s in stops) and
            stops == sorted(stops) and 0 < stops[-1] <= 2_000_000, "stop checkpoints")
    return count


def decode(file, count):
    tracks = probe(file, "-show_streams")["streams"]
    require(len(tracks) == 1, "extra streams")
    track = tracks[0]
    wanted = dict(codec_type="video", codec_name="h264", profile="High", width=640,
                  height=360, pix_fmt="yuv420p", **RANGE)
    require(all(track.get(k) == v for k, v in wanted.items()), "video profile")
    tick = Fraction(track["time_base"])
    require(int(track["nb_frames"]) == count and Fraction(track["avg_frame_rate"]) == 30 and
            0 < tick < Fraction(1, 30) and
            abs(Fraction(track["duration"]) - Fraction(count, 30)) <= tick + Fraction(1, 1000000),
            "clip timing")
    pts = probe(file, "-select_streams", "v:0", "-show_frames", "-show_entries",
                "frame=pts,color_space,color_range,color_transfer,color_primaries")["frames"]
    require(len(pts) == count, "probe count")
    for index, item in enumerate(pts):
        require(all(item.get(k) == v for k, v in RANGE.items()) and
                abs(item["pts"] * tick - Fraction(index, 30)) <= tick, "frame timing or color")
    ids, counts = [], Counter()
    for index, raw in enumerate(stream(file, 640 * 360 * 3, 1, "-map", "0:v:0", "-an",
                                        "-vf", "scale=in_color_matrix=bt709:out_range=full:flags=neighbor",
                                        "-fps_mode", "passthrough", "-pix_fmt", "rgb24", "-f", "rawvideo")):
        stage = pose(index, count)
        try:
            ids.append(inspect(np.frombuffer(raw, np.uint8).reshape(360, 640, 3), stage))
        except AssertionError as error:
            raise AssertionError(f"frame {index} {stage} {error}") from None
        counts[stage] += 1
    require(len(ids) == count and counts["tail"] == 1 and counts["hidden"] >= 9, "decoded timeline")
    return dict(rate=cadence(ids), poses=dict(counts), decoded=len(ids))


def safe(path, directory=False):
    info = path.lstat()
    require((stat.S_ISDIR(info.st_mode) if directory else stat.S_ISREG(info.st_mode) and info.st_nlink == 1)
            and not getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT,
            "uncontrolled path")
    return info


def pinned(path, limit):
    info = safe(path)
    require(0 < info.st_size <= limit, "file size")
    file = io.FileIO(path, "rb")
    if not os.path.samestat(os.fstat(file.fileno()), info):
        file.close()
        raise AssertionError("file identity")
    return file


def arguments(args):
    require(len(args) == 3 and args[0] in ("--binary", "--verify", "--window-binary", "--window-verify")
            and re.fullmatch("[0-9a-f]{32}", args[1]) and args[2] in ("96", "120"), "invocation")
    return PROFILES / args[1], int(args[2]), args[0].endswith("-verify"), args[0].startswith("--window-")


def approved(args):
    root, dpi, finished, window = arguments(args)
    command = WINDOW if window else PRIVATE
    ack = f"Lexift Next v1 {command}\n".encode("ascii")
    for parent in (PROFILES.parents[1], PROFILES.parent, PROFILES, root):
        safe(parent, True)
    arm = ARM + ("window-" if window else "") + str(dpi)
    entries = {EXE, arm}
    if finished:
        entries |= {READY, DONE, MP4, "Recording"}
    require({p.name for p in root.iterdir()} == entries and safe(root / arm).st_size == 0, "profile")
    with pinned(root / EXE, 512 << 20) as file:
        with mmap.mmap(file.fileno(), 0, access=mmap.ACCESS_READ) as image:
            require(image[:2] == b"MZ" and all(image.find(marker.encode()) >= 0 or
                    image.find(marker.encode("utf-16le")) >= 0 for marker in (*NEEDED, command)), "wrong test binary")
            result = dict(sha256=hashlib.sha256(image).hexdigest().upper(), dpi=dpi, window_cursor=window)
    if finished:
        with pinned(root / READY, len(ack)) as acknowledgement:
            require(acknowledgement.read() == ack, "wrong launch mode")
        require(safe(root / "Recording", True) and
                not any((root / "Recording").iterdir()), "unfinished session")
        with pinned(root / DONE, 2048) as receipt:
            count = report(json.load(receipt), dpi, window)
        with pinned(root / MP4, 32 << 20) as clip:
            digest = hashlib.file_digest(clip, "sha256").hexdigest()
            result.update(decode(clip, count))
            clip.seek(0)
            require(hashlib.file_digest(clip, "sha256").hexdigest() == digest and
                    os.path.samestat(os.fstat(clip.fileno()), safe(root / MP4)), "clip changed")
            result.update(clip=digest.upper())
    return result


def synthetic(start=None, mono=False):
    # Pure test data, painted by quadrants independently of the oracle.
    rgb = np.empty((360, 640, 3), np.uint8)
    rgb[:] = BASE
    rgb[240:326, 64:380] = INK
    rgb[104, [210, 330, 467]] = np.eye(3, dtype=np.uint8) * 255
    for y, a, step in ((28, 24, 32), (218, 114, 24)):
        rgb[y, a + step * np.arange(18)] = 0
    if start:
        x, y = start
        for dx, dy in ((32, 0), (0, 32), (32, 32)):
            tile = rgb[max(0, y+dy):max(0, y+dy+32), max(0, x+dx):max(0, x+dx+32)]
            if mono:
                tile[:] = 255 - tile if not dy else (BLACK if dx else WHITE)
            elif not dx:
                tile[:] = (tile.astype(np.int32) * 127 + [255*128, 0, 0] + 127) // 255
            else:
                tile[:] = YELLOW if dy else PINK
    return rgb


def check():
    locations = [None, (120, 248), (264, 248), (264, 248), (-32, 248),
                 (608, 248), (592, -32), (400, 328), None, (192, 248)]
    for i, xy in enumerate(locations):
        index = i * 10 if i < 9 else 89
        inspect(synthetic(xy, i == 3), pose(index, 90))
    require(pose(178, 180) == "hidden" and pose(179, 180) == "tail", "tail slot")
    require(cadence([262140, 1, 11]) == 30, "marker wrap")
    data = dict(schema=1, dpi=96, width=640, height=360, fps=30, frames=90, audio_samples=0,
                source_frames=95, updates=90, stop_us=[1, 2, 3, 4, 5])
    require(report(data, 96) == 90 and report(dict(data, schema=2), 96, True) == 90, "receipt check")
    for mode, final, live in [("--binary", False, False), ("--verify", True, False),
                              ("--window-binary", False, True), ("--window-verify", True, True)]:
        require(arguments([mode, "a"*32, "120"])[1:] == (120, final, live), "test mode")
    alpha = synthetic(locations[1])
    alpha[280:312, 120:152, 0] = 77
    stale = synthetic(locations[2])
    stale[248:312, 120:184] = synthetic(locations[1])[248:312, 120:184]
    mismatch = synthetic()
    mismatch[28, 24] = WHITE
    no_edge = synthetic(locations[6])
    no_edge[0] = BASE
    negative = [
        lambda: inspect(alpha, "near"), lambda: inspect(synthetic(), "near"),
        lambda: inspect(synthetic(locations[2]), "mono"), lambda: inspect(stale, "far"),
        lambda: inspect(synthetic(locations[7]), "hidden"), lambda: inspect(synthetic(), "tail"),
        lambda: inspect(synthetic(locations[9]), "hidden"), lambda: inspect(no_edge, "top"),
        lambda: inspect(synthetic((-33, 248)), "left"), lambda: inspect(synthetic((609, 248)), "right"),
        lambda: inspect(synthetic((120, 249)), "near"), lambda: inspect(mismatch, "before"),
        lambda: cadence([10, 9]), lambda: cadence([1, 1, 1]), lambda: pose(89, 89),
        lambda: report(dict(data, audio_samples=1), 96), lambda: report(data, 120),
        lambda: report(dict(data, schema=2), 96), lambda: report(data, 96, True),
        lambda: arguments(["--verify-window", "0"*32, "120"]),
        lambda: report(dict(data, stop_us=[1, 2, 4, 3, 5]), 96),
        lambda: arguments(["--verify", "../", "96"]), lambda: arguments(["--verify", "0"*32, "144"]),
        lambda: arguments(["--binary", "1"*32, "96", "--extra"]),
    ]
    for index, action in enumerate(negative):
        try:
            action()
        except AssertionError:
            continue
        raise AssertionError(f"missed negative {index}")
    return dict(synthetic=True, rejected=len(negative), stages=len(locations))


if __name__ == "__main__":
    try:
        print(json.dumps(check() if sys.argv[1:] == ["--check"] else approved(sys.argv[1:])))
    except AssertionError as error:
        # Only locally authored classifications are ever logged.
        reason = str(error)
        if not re.fullmatch("[A-Za-z0-9 ]{1,80}", reason):
            reason = "validation"
        print(json.dumps(dict(error=reason)))
        sys.exit(1)
    except Exception:
        print(json.dumps(dict(error="profile or decoder")))
        sys.exit(2)
