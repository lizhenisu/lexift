"""Check a paused preview and its actual compact rendering, without OCR guessing."""
from hashlib import sha256
import json
import re

import numpy as np

from verify import require


IDS = ["play", "mute", "position", "crop", "speed", "audio", "save"]


def mode(setup):
    sound = setup["sound"]
    require(setup.get("sound_layout") is True and setup["language"] in ("en", "zh") and
            type(setup["audio"]) is bool and sound in ("Original", "Half", "Remove") and
            (setup["audio"] or sound == "Original") and setup["fixture_version"] == 2 and
            setup["source"] == "guarded synthetic rear HWND" and setup["synthetic_input"] == "Mixed"
            and not setup["gif"] and setup["speed"] == "1x" and setup["cycles"] == 0
            and not setup["timing_matrix"] and setup["dpi"] in (96, 120), "audio layout profile")
    return sound if setup["audio"] else "Absent"


def waveform(mask, left, scale):
    # In Lucide AudioLines the outside bars are short. The tallest bar is
    # third, followed by a trough and a second distinct peak. Allow fractional
    # positioning and either native small or standard icon sizing.
    heights = mask.sum(axis=0)
    for logical in (14, 16, 12):
        step = logical * scale / 6
        for offset in (0, 0.5, 1):
            peaks = [int(heights[round(left+offset+j*step):round(left+offset+(j+1)*step)].max())
                     for j in range(6)]
            a, b, c, d, e, f = peaks
            if (min(peaks) >= 2 and c >= 9*scale and
                    min(b, c) >= a+2*scale and e >= f+2*scale and
                    c >= d+2*scale and e >= d+scale):
                return True
    return False


def label_extent(image, bounds, dpi):
    """Require ink beyond the waveform. Check the client pixels separately from UIA."""
    x, y, w, h = bounds
    s = dpi / 96
    require(w >= 44*s and h >= 24*s, "export audio control has no space for a value")
    box = image[y:y+h, x:x+w].astype(np.int16)
    # Use the quiet band inside the button as its own background reference,
    # so disabled labels and the two appearance modes have the same test.
    background = np.median(box[1:3, w//4:3*w//4], axis=(0, 1))
    inset = round(4*s)
    mask = np.max(np.abs(box[inset:h-inset] - background), axis=2) > 24
    columns = np.flatnonzero(mask.any(axis=0))
    require(0.02 < float(mask.mean()) < 0.6 and len(columns) >= 17*s, "missing or solid audio label")
    left, right = int(columns[0]), int(columns[-1])+1
    require(2*s <= left <= 15*s and 2*s <= w-right <= 15*s and right-left >= 29*s,
            "truncated export audio label")
    require(waveform(mask, left, s), "export audio does not show the two waveform peaks")
    require(np.count_nonzero(columns > left+16*s) >= 7*s and
            np.any((np.diff(columns) >= 2) & (columns[:-1] >= left+7*s)
                   & (columns[:-1] < left+17*s)), "missing separation of waveform and value")
    return dict(width=w, ink_span=right-left, clear_left=left, clear_right=w-right)


def validate(setup, samples, frames):
    selected = mode(setup)
    require(len(samples) == len(frames) == 2, "both audio layouts required")
    reports = []
    for compact, sample, frame in zip((False, True), samples, frames, strict=True):
        expected = 216-setup["dpi"] if compact else setup["dpi"]
        require(sample["compact"] is compact and sample["dpi"] == expected and
                sample["mode"] == selected and all(sample[k] is True for k in
                ("listen_checked", "output_checked", "stable")), "audio proof identity")
        scale = expected / 96
        w, h = sample["width"], sample["height"]
        require(type(w) is type(h) is int and frame.shape == (h, w, 3)
                and 300*scale <= h <= 1400*scale and 600*scale <= w <= 1600*scale and
                compact == (w < 784*scale), "audio client geometry")
        controls = sample["items"]
        require([row["id"] for row in controls] == IDS, "missing or reordered control")
        end = 0
        center = None
        for row in controls:
            region = [row[k] for k in ("x", "y", "width", "height")]
            x, y, width, height = region
            require(all(type(n) is int for n in region) and width > 0 and height > 0 and
                    x >= end + 2*scale and x+width <= w-2*scale and y >= 0 and y+height <= h,
                    "overlapping or clipped audio row")
            mid = y+height/2
            if center is None:
                center = mid
            require(abs(mid-center) <= 2*scale, "wrapped controls")
            if row["id"] != "position":
                enabled = not ((row["id"] == "mute" and selected in ("Remove", "Absent")) or
                               (row["id"] == "audio" and selected == "Absent"))
                require(row["enabled"] is enabled and width >= 20*scale-1 and height >= 24*scale-1,
                        "wrong availability or hit area")
            if row["id"] == "audio":
                reports.append(dict(compact=compact, dpi=expected, **label_extent(frame, region, expected)))
            end = x+width
    return dict(mode=selected, layouts=reports)


def inspect_layout(folder, setup, read_image):
    samples = [json.loads(line) for line in (folder / "sound-layout.jsonl").read_text("utf8").splitlines()]
    require(len(samples) == 2, "incomplete audio layout")
    frames = []
    for name, row in zip(("audio-wide.png", "compact.png"), samples, strict=True):
        path = folder / name
        require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size < 4 << 20,
                "audio capture path")
        contents = path.read_bytes()
        require(re.fullmatch("[A-F0-9]{64}", row["sha256"]) and
                sha256(contents).hexdigest().upper() == row["sha256"], "audio capture changed")
        w, h = row["width"], row["height"]
        require(type(w) is type(h) is int and 0 < w <= 2000 and 0 < h <= 1750, "audio preview dimensions")
        # Reject a substituted image even if it has the same pixel count.
        header = contents[:24]
        require(len(header) == 24 and header[:8] == b"\x89PNG\r\n\x1a\n" and header[12:16] == b"IHDR"
                and int.from_bytes(header[16:20], "big") == w and int.from_bytes(header[20:24], "big") == h,
                "audio PNG size differs")
        pixels = list(read_image(path, w, h))
        require(len(pixels) == 1 and path.read_bytes() == contents, "audio preview frame count or change")
        frames.append(pixels[0])
    return validate(setup, samples, frames)
