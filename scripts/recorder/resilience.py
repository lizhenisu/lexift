"""Validate retired resources and the recoverable outputs of injected faults."""
import json
import re
import statistics
import sys
from pathlib import Path
import numpy as np
from verify import ROOT, FINAL, PAUSED, probe, require, video_stream, audio_stream


def faults(folder, lines, record):
    expected = {
        "AudioUnavailable", "AudioDenied", "Write", "Finalize",
        "DeviceChanged", "ServiceStopped", "AudioBacklog", "DisplayChanged",
        "SourceClosed", "CaptureLost", "Delay100", "Delay50", "Delay20",
    }
    tags = {line.split()[1] for line in lines if line.startswith("recovered ")}
    require(tags == expected, "failed retry")
    outputs = {"held", "paused"} | {"retry-" + tag for tag in expected}
    outputs |= expected - {"AudioUnavailable", "AudioDenied", "Write", "Finalize"}
    require({p.stem for p in (folder / "clips").glob("*.mp4")} == outputs, "partial artifact policy")
    seen = set()
    for line in lines:
        if not line.startswith("artifact "):
            continue
        _, tag, count, audio, elapsed = line.split()
        require(tag not in seen and tag in outputs, "duplicate result")
        seen.add(tag)
        path = folder / "clips" / (tag + ".mp4")
        meta = probe(path, "-show_streams")["streams"]
        require(len(meta) == 1 + (audio != "Silent"), "interrupted tracks")
        video = next(t for t in meta if t["codec_type"] == "video")
        require(video["codec_name"] == "h264" and int(video["nb_frames"]) == int(count),
                "unsealed video")
        ids, ignored = video_stream(path)
        require(len(ids) == int(count) and PAUSED not in ids, "frame continuity")
        if tag.startswith("retry-") or tag in ("held", "paused"):
            require(ids[-1] == FINAL, "final frame")
        if tag == "held":
            require((ids == 12345).sum() / len(ids) > 0.90, "static content")
        if tag == "paused":
            require(1.15 < int(elapsed)/1e6 < 1.5, "pause accounting")
        if audio != "Silent":
            audio_stream(path, audio, len(ids), 60)
        record({"tag": tag, "frames": len(ids), "audio": audio})
    require(seen == outputs, "missing results")
    record({"artifacts": len(outputs), "retry_passes": len(tags)})


def resources(folder, lines, record):
    data = [json.loads(s) for s in (folder / "lifetime.jsonl").read_text().splitlines()]
    require(len(data) == 121 and [row["round"] for row in data] == list(range(1, 122)),
            "resource samples")
    require([row["phase"] for row in data] == ["cancel"]*20 + ["seal"]*100 + ["idle"], "cycles")
    require(max(row["visible"] for row in data) == 0, "visible native window")
    relevant = data[20:-1]
    for key in ("handles", "private_bytes", "working_set_bytes", "threads",
                "gdi", "user", "windows", "gpu_instances", "gpu_committed_bytes",
                "gpu_dedicated_bytes", "gpu_shared_bytes"):
        series = [row[key] for row in relevant]
        if None in series:
            record({"metric": key, "observed": sum(n is not None for n in series),
                    "idle": data[-1][key]})
            continue
        early = statistics.median(series[10:30])
        late = statistics.median(series[-20:])
        record({"metric": key, "early": early, "late": late, "delta": late-early,
                "half_slope": float(np.polyfit(np.arange(50), series[-50:], 1)[0]),
                "idle": data[-1][key], "peak": max(series)})
    record({"cancelled": 20, "sealed": 100, "resource_review_required": True})


def run(stamp):
    require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp), "run ID")
    folder = ROOT / stamp
    lines = (folder / "native.log").read_text().splitlines()
    require(lines[-1] == "passed release", "incomplete native test")
    require(not any((folder / "clips" / "scratch").iterdir()), "temporary media retained")
    report = folder / "review.jsonl"
    with report.open("x", encoding="utf-8") as stream:
        def record(value):
            print(json.dumps(value))
            stream.write(json.dumps(value) + "\n")
        if lines[0] == "mode Faults":
            faults(folder, lines, record)
        elif lines[0] == "mode Lifecycle":
            resources(folder, lines, record)
        else:
            raise AssertionError("wrong mode")


if __name__ == "__main__":
    try:
        run(sys.argv[1])
    except Exception as e:
        print("review failed", str(e) if isinstance(e, AssertionError) else type(e).__name__)
        sys.exit(1)
