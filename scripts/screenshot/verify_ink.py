"""Independent output and input-to-observed-pixel checks for synthetic ink trials."""

import argparse
import hashlib
import json
import math
import re
import statistics
import struct
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2] / "target/m10/screen"
DPI = (96, 120)
ROWS = (62, 132, 202, 272)
STEPS = 78
WIDTH, HEIGHT = 605, 335
BLUE = (37, 111, 227)
SEQUENCE = (
    (108, 124, "cross"),
    (140, 70, "down"), (290, 70, "vertical"), (440, 70, "up"),
    (140, 165, "horizontal"), (440, 165, "horizontal"),
    (140, 260, "up"), (290, 260, "vertical"), (440, 260, "down"),
    (290, 165, "move"), (480, 195, "cross"),
    (492, 257, "move"), (290, 165, "move"), (140, 70, "down"),
    (167, 260, "down"), (290, 165, "move"), (140, 70, "down"),
)


def require(test, reason):
    if not test:
        raise ValueError(reason)


def read_file(folder, name, limit):
    path = folder / name
    require(path.resolve(strict=True) == path and path.is_file(), "unexpected evidence path")
    with path.open("rb") as source:
        payload = source.read(limit + 1)
    require(0 < len(payload) <= limit, "invalid evidence size")
    return payload


def rows(folder, name, count):
    lines = read_file(folder, name, 256 * 1024).decode("utf-8").splitlines()
    require(len(lines) == count, "incorrect record count")
    result = [json.loads(line) for line in lines]
    require(all(isinstance(row, dict) for row in result), "missing fields")
    return result


def summary(values):
    ordered = sorted(values)
    return {
        "median": round(statistics.median(ordered), 3),
        "p95": round(ordered[math.ceil(0.95 * len(ordered)) - 1], 3),
        "max": round(ordered[-1], 3),
    }


def decode(png, width=WIDTH, height=HEIGHT):
    require(type(width) is int and type(height) is int and 0 < width <= 8192 and 0 < height <= 8192
            and width*height <= 16777216, "invalid decoded extent")
    require(png[:16] == b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR"
            and png[16:24] == struct.pack(">II", width, height), "incorrect PNG extent")
    result = subprocess.run(
        ["ffmpeg", "-nostdin", "-v", "error", "-xerror", "-threads", "1",
         "-f", "image2pipe", "-c:v", "png", "-i", "pipe:0",
         "-threads", "1", "-frames:v", "1", "-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"],
        input=png, capture_output=True, timeout=12, check=False,
    )
    require(not result.returncode and len(result.stdout) == width * height * 4,
            "invalid PNG or FFmpeg result")
    return result.stdout


def blue_rows(pixels):
    require(len(pixels) == WIDTH * HEIGHT * 4, "truncated raster")
    require(pixels[3::4] == b"\xff" * (WIDTH * HEIGHT), "unexpected transparency")
    red, green, blue = BLUE
    return [
        bytes(
            abs(pixels[i] - red) <= 2 and abs(pixels[i + 1] - green) <= 2
            and abs(pixels[i + 2] - blue) <= 2
            for i in range(y * 4 * WIDTH, (y + 1) * 4 * WIDTH, 4)
        ) for y in range(HEIGHT)
    ]


def check_geometry(pixels, cadence):
    bitmap = blue_rows(pixels)
    if cadence:
        for center in ROWS:
            for y in (center - 1, center):
                require(all(bitmap[y][50:546]), "gap in final stroke")
        for y, line in enumerate(bitmap):
            if min(abs(y - center) for center in ROWS) > 6:
                require(not any(line), "unexpected blue outside the four strokes")
            require(not any(line[:35] + line[558:]), "stroke overran its endpoints")
    else:
        for y, line in enumerate(bitmap):
            if 75 <= y < 255:
                require(all(line[145:435]), "missing rectangle fill")
            if y < 68 or y >= 262:
                require(not any(line), "unexpected ink after drag cancellation")
            require(not any(line[:138] + line[442:]), "unexpected horizontal displacement")
    return sum(sum(row) for row in bitmap)


def check_image(folder, dpi, cadence):
    stem = f"{dpi}-{'cadence' if cadence else 'cursor'}-output"
    original = read_file(folder, stem + "-raw.png", 2_000_000)
    sample = read_file(folder, stem + ".png", 2_000_000)
    pixels = decode(original)
    require(pixels == decode(sample), "GDI reading differs from independent decode")
    return {
        "dpi": dpi, "blue": check_geometry(pixels, cadence),
        "sha256": hashlib.sha256(original).hexdigest(),
    }


def check_cursors(records, dpi):
    require(len(records) == len(SEQUENCE), "incorrect cursor sample count")
    for index, ((x, y, style), row) in enumerate(zip(SEQUENCE, records, strict=True)):
        held = index in (11, 14)
        if index == 0:
            stage = "create"
        elif index < 11:
            stage = "handles"
        else:
            stage = "held-move" if index < 14 else "held-down"
        require(row["stage"] == f"{dpi}-cursor-{stage}"
                and (row["x"], row["y"]) == (x, y)
                and row["held"] is held and row["stable"] == 3
                and row["expected"] == row["observed"] == style, "cursor mismatch")


def timing(row, latency):
    # Each sample starts before the timer and ends after the color scan.
    # Compare the original send/seen arrays against the independently logged
    # leading edge of *every* poll, including repeats and the final drain.
    n = row["samples"]
    times = row.get("timeline_ms")
    edges = row.get("edges")
    require(type(times) is list and len(times) == 7 * n
            and type(edges) is list and len(edges) == n, "incomplete timeline")
    require(all(type(t) in (float, int) and 0 <= t < 3000 for t in times)
            and all(a <= b for a, b in zip(times, times[1:])), "invalid poll clocks")
    clocks = [times[i:i + 7] for i in range(0, len(times), 7)]
    parts = {key: [] for key in ("wait", "guard", "move", "occlusion", "readback", "scan")}
    late, outside = [], []
    shown = 0
    for i, (marks, edge) in enumerate(zip(clocks, edges, strict=True)):
        start, ready, send, _, _, _, end = marks
        require(type(edge) is int and shown <= edge <= min(i + 1, STEPS), "invalid leading edge")
        if i < STEPS:
            require(send == row["input"][i], "mismatched send clock")
        if i:
            outside.append(start - clocks[i - 1][-1])
            # Count only time in excess of the scheduled wait. A long
            # readback can put the probe past the deadline before the wait.
            due = clocks[i - 1][2] + 1000 / 120
            late.append(max(0, ready - max(start, due)))
        for key, a, b in zip(parts, marks[:-1], marks[1:], strict=True):
            if key != "move" or i < STEPS:
                parts[key].append(b - a)
        for point in range(shown, edge):
            require(row["visible_at"][point] == i + 1 and row["seen"][point] == end,
                    "poll and visible frame disagree")
        shown = edge
    require(shown == STEPS, "unfinished sequence")
    worst = max(range(STEPS), key=latency.__getitem__)
    last = row["visible_at"][worst]
    return {
        "samples": n, "phases_ms": {k: summary(v) for k, v in parts.items()},
        "timer_overrun_ms": summary(late), "between_polls_ms": summary(outside),
        "slowest": {"input": worst + 1, "visible_at": last, "ms": round(latency[worst], 3),
                    "readback_ms": round(sum(parts["readback"][worst:last]), 3),
                    "wait_ms": round(sum(parts["wait"][worst + 1:last]), 3)},
    }


def check_trace(row, *, require_timing=False):
    moves, seen, sample = (row[field] for field in ("input", "seen", "visible_at"))
    require(all(type(v) is list and len(v) == STEPS for v in (moves, seen, sample)),
            "incomplete stroke")
    require(all(type(row[k]) is int for k in ("missing", "backwards", "distinct"))
            and row["missing"] == row["backwards"] == 0, "missing or stale update")
    require(all(type(value) in (int, float) and 0 <= value < 3000 for value in moves + seen),
            "invalid trace clock")
    require(type(row["samples"]) is int and STEPS <= row["samples"] <= 400
            and all(type(value) is int for value in sample)
            and sample[-1] == row["samples"], "inconsistent sample range")
    require(2 <= row["distinct"] == len(set(sample)) == len(set(seen)),
            "incorrect number of observed updates")
    updates, latency = [], []
    for i, (sent, observed, number) in enumerate(zip(moves, seen, sample, strict=True)):
        require(sent <= observed and i < number <= row["samples"], "edge preceded input")
        # The probe sends at most one move before sampling. It cannot see
        # input n during a sample taken prior to issuing that input.
        if number <= STEPS:
            require(observed >= moves[number - 1], "clock before sampling input")
        if number < STEPS:
            require(observed <= moves[number], "clock after following input")
        if i:
            require(moves[i - 1] < sent and seen[i - 1] <= observed and sample[i - 1] <= number,
                    "clock or sample moved backwards")
            require((sample[i - 1] == number) == (seen[i - 1] == observed), "sample identity")
        if not i or sample[i - 1] != number:
            updates.append(observed)
        latency.append(observed - sent)
    intervals = [b - a for a, b in zip(updates, updates[1:])]
    report = {
        "input_hz": round((STEPS - 1) * 1000 / (moves[-1] - moves[0]), 2),
        "observed_hz": round((len(updates) - 1) * 1000 / (updates[-1] - updates[0]), 2),
        "updates": len(updates), "coalesced": STEPS - len(updates),
        "input_to_visible_ms": summary(latency), "between_updates_ms": summary(intervals),
    }
    if require_timing or "edges" in row or "timeline_ms" in row:
        report["timing"] = timing(row, latency)
    return report, latency, intervals


def inspect(stamp, sha, *, require_timing=False):
    require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp), "invalid trial stamp")
    require(re.fullmatch(r"[0-9a-fA-F]{64}", sha), "invalid executable hash")
    folder = ROOT / stamp
    setup, = rows(folder, "setup.json", 1)
    result, = rows(folder, "result.json", 1)
    suite = setup["suite"]
    require(setup["source"] == "generated HWND" and setup["clipboard"] == "isolated"
            and setup["locale"] in ("zh", "en") and setup["sha"].lower() == sha.lower()
            and suite in ("InkCadence", "InkPointer"), "wrong fixture or binary")
    require(result["status"] == "passed" and result["suite"] == suite
            and sorted(result["dpi"]) == list(DPI) and result["outputs"] == 2,
            "partial run or wrong trial")
    cadence = suite == "InkCadence"
    data = rows(folder, "cadence.jsonl" if cadence else "cursors.jsonl",
                2 * (len(ROWS) if cadence else len(SEQUENCE)))
    order = (data[0]["dpi"] if cadence else int(data[0]["stage"].split("-")[0]),
             data[-1]["dpi"] if cadence else int(data[-1]["stage"].split("-")[0]))
    require(sorted(order) == list(DPI), "incorrect display sequence")
    outputs = []
    if cadence:
        strokes = rows(folder, "strokes.jsonl", len(data))
        require_timing |= any("edges" in row or "timeline_ms" in row for row in data)
    for index, dpi in enumerate(order):
        image = check_image(folder, dpi, cadence)
        if cadence:
            delays, intervals, measurements = [], [], []
            for i, y in enumerate(ROWS, index * len(ROWS)):
                require(strokes[i] == {"dpi": dpi, "row": y, "blue": 992, "outside": 0}
                        and data[i]["dpi"] == dpi and data[i]["row"] == y
                        and data[i]["stage"] == f"{dpi}-cadence-{y}", "unexpected stroke")
                trial, values, gaps = check_trace(data[i], require_timing=require_timing)
                measurements.append(trial)
                delays.extend(values)
                intervals.extend(gaps)
            image.update(input_to_visible_ms=summary(delays),
                         between_updates_ms=summary(intervals), trials=measurements,
                         merged=sum(trial["coalesced"] for trial in measurements))
        else:
            start = index * len(SEQUENCE)
            check_cursors(data[start:start + len(SEQUENCE)], dpi)
            image["cursor_checks"] = len(SEQUENCE)
        outputs.append(image)
    return {"stamp": stamp, "suite": suite, "sha256": sha.lower(),
            "language": setup["locale"], "displays": outputs}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sha256", required=True, help="expected SHA256 of the captured build")
    parser.add_argument("--timing", action="store_true", help="require all seven poll clocks on cadence trials")
    parser.add_argument("stamp", nargs="+", help="UTC directory name under target/m10/screen")
    args = parser.parse_args()
    try:
        require(len(set(args.stamp)) == len(args.stamp), "repeated trial")
        reports = [inspect(stamp, args.sha256, require_timing=args.timing) for stamp in args.stamp]
    except (OSError, KeyError, ValueError, TypeError, OverflowError, subprocess.SubprocessError) as exc:
        parser.error("ink evidence rejected (" + type(exc).__name__ + ")")
    print(json.dumps(reports, ensure_ascii=True, allow_nan=False))


if __name__ == "__main__":
    main()
