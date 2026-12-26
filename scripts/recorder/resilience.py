"""Validate retired resources and the recoverable outputs of injected faults."""
import json
import re
import statistics
import sys
from pathlib import Path
from fractions import Fraction
import numpy as np
from verify import ROOT, FINAL, PAUSED, probe, require, video_stream, audio_stream, changing, video_policy


PREPARATION = {"AudioUnavailable": "MissingEndpoint", "AudioDenied": "PermissionDenied",
               "AudioInitialization": "InitializationFailed", "AudioFormat": "UnsupportedFormat"}
START = {"AudioStartTimeout": "InitializationFailed", "AudioNoSamples": "NoSamples"}
INTERRUPTIONS = {
    # step, affected endpoint, failure class, admitted track, retry track
    "PauseTail": ("pause", "Microphone", "DeviceDisconnected", "Mixed", "System"),
    "FinishTail": ("finish", "Microphone", "DeviceDisconnected", "Mixed", "System"),
    "ResumeTimeout": ("resume", "Microphone", "InitializationFailed", "Microphone", "System"),
    "ResumeNoSamples": ("resume", "Microphone", "NoSamples", "Microphone", "System"),
    "DeviceChanged": ("record", "System", "DeviceChanged", "Mixed", "Microphone"),
    "DeviceDisconnected": ("record", "Microphone", "DeviceDisconnected", "Mixed", "System"),
    "ServiceStopped": ("record", "System", "ServiceUnavailable", "Mixed", "Microphone"),
    "AudioBacklog": ("record", "Microphone", "Backlog", "Mixed", "System"),
}
VIDEO = {"Write", "Finalize", "DisplayChanged", "SourceClosed", "CaptureLost",
         "Delay100", "Delay50", "Delay20"}


def fault_receipts(lines):
    errors = [f"audio-error {tag} configure {input_name} {kind}" for tag, kind in PREPARATION.items()
              for input_name in ("System", "Microphone")]
    errors.extend(f"audio-error {tag} start Microphone {kind}" for tag, kind in START.items())
    errors.extend(f"audio-error {tag} {step} {endpoint} {kind}"
                  for tag, (step, endpoint, kind, _, _) in INTERRUPTIONS.items())
    require(sorted(line for line in lines if line.startswith("audio-error ")) == sorted(errors),
            "missing or mismatched audio failure")
    retry = {tag: "Silent" for tag in VIDEO}
    retry.update({tag: "Mixed" for tag in PREPARATION})
    retry.update({tag: "Microphone" for tag in START})
    retry.update({tag: data[4] for tag, data in INTERRUPTIONS.items()})
    require(sorted(line for line in lines if line.startswith("recovered ")) ==
            sorted("recovered " + tag for tag in retry), "failed or duplicate retry")
    outputs = {"held": "Microphone", "paused": "System"}
    outputs.update({"retry-" + tag: mode for tag, mode in retry.items()})
    outputs.update({tag: "Silent" for tag in VIDEO - {"Write", "Finalize"}})
    outputs.update({tag: data[3] for tag, data in INTERRUPTIONS.items()})
    return outputs


READINESS = ("IdleCancel", "IdleTimeout", "StartCancel", "StartTimeout", "Shutdown")


PRESENTATION = ("FenceCancel", "FenceShutdown", "FenceTimeout")


def readiness_receipts(lines, *, presentation=False):
    sequence = PRESENTATION if presentation else READINESS
    mode = "Presentation" if presentation else "Readiness"
    require(len(lines) == 2 + 8*len(sequence) and lines[0] == f"mode {mode}" and
            lines[-1] == "passed release", "incomplete device trace")
    outputs, actions = {}, []
    operation = 0
    for dpi in (96, 120):
        for case in sequence:
            operation += 1
            tag = f"{dpi}-{case}"
            if presentation:
                target = "presented" if case == "FenceTimeout" else "pending"
            else:
                target = "unbound" if case.startswith("Idle") else "bound"
            offset = 1 + 4*len(actions)
            start, end, clip, recovery = lines[offset:offset+4]
            require(start == f"withheld {tag} {operation} {target}", "unexpected device binding")
            timeout = case.endswith("Timeout")
            cause = "expired" if timeout else "cancelled"
            match = re.fullmatch(rf"exited {tag} {cause} ([1-9][0-9]{{0,6}})", end)
            require(match, "missing device exit")
            elapsed = int(match[1])
            require(5_000_000 <= elapsed < 7_000_000 if timeout else elapsed < 2_000_000,
                    "wrong device deadline")
            require(re.fullmatch(rf"artifact retry-{tag} [1-9][0-9]{{1,2}} Silent [1-9][0-9]{{6}}", clip),
                    "missing or unexpected recovery clip")
            same_operation = case in ("StartTimeout", "FenceTimeout")
            if not same_operation:
                operation += 1
            require(recovery == f"recovered {tag} {operation}", "wrong retry identity")
            actions.append(dict(case=case, dpi=dpi, **{cause + "_us": elapsed},
                                target=target, same_operation=same_operation))
            outputs["retry-" + tag] = "Silent"
    return outputs, actions


def check_outputs(folder, lines, record, outputs, *, readiness=False):
    require({p.stem for p in (folder / "clips").glob("*.mp4")} == set(outputs), "partial artifact policy")
    seen = set()
    for line in lines:
        if not line.startswith("artifact "):
            continue
        _, tag, count, audio, elapsed = line.split()
        require(tag not in seen and tag in outputs and audio == outputs[tag], "duplicate result or wrong audio")
        seen.add(tag)
        path = folder / "clips" / (tag + ".mp4")
        meta = probe(path, "-show_streams")["streams"]
        require(len(meta) == 1 + (audio != "Silent"), "interrupted tracks")
        video = next(t for t in meta if t["codec_type"] == "video")
        require(video["codec_name"] == "h264" and int(video["nb_frames"]) == int(count) and
                Fraction(video["avg_frame_rate"]) == 60 and abs(int(elapsed)/1e6-int(count)/60) < 2e-6,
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
            track = next(t for t in meta if t["codec_type"] == "audio")
            require(track["codec_name"] == "aac" and track["profile"] == "LC" and
                    int(track["sample_rate"]) == 48000 and track["channels"] == 2, "fault AAC policy")
            audio_stream(path, audio, len(ids), 60, recovery=True)
        summary = {"tag": tag, "frames": len(ids), "audio": audio}
        if readiness:
            require(78 <= len(ids) <= 96, "wrong recovery duration")
            video_policy(path, video, 640, 360, 60, len(ids), elapsed)
            summary["rate"] = changing(ids, len(ids), 60)
        record(summary)
    require(seen == set(outputs), "missing results")
    record({"artifacts": len(outputs), "retry_passes": sum(s.startswith("retry-") for s in seen),
            "audio_errors": sum(s.startswith("audio-error ") for s in lines)})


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
            check_outputs(folder, lines, record, fault_receipts(lines))
        elif lines[0] in ("mode Readiness", "mode Presentation"):
            outputs, actions = readiness_receipts(lines, presentation=lines[0] == "mode Presentation")
            for action in actions:
                record(action)
            check_outputs(folder, lines, record, outputs, readiness=True)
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
