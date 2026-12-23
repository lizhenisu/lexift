"""Re-read event PTS from decoded clip, separately from the binary-bin estimate.

This is an output-file measurement only. The visual edge is the actual display
PTS of the first white frame, never an interpolated source flash. The sound
edge is the first decoded stereo amplitude crossing after a quiet interval.
Vary thresholds on either side of the decision level. Preserve the observed
spread plus one timebase tick per stream. This does not measure physical
photons, speakers, DMA, microphones or the latency before WGC captured a frame.
"""
from fractions import Fraction
import json
import re
import sys
import numpy as np
from verify import ROOT, pause_boundaries, probe, require, stream, video_stream


def pulses(path):
    offsets = []
    count = 0
    for raw in stream(path, 8, 48000, "-map", "0:a:0", "-vn", "-f", "f32le"):
        stereo = np.frombuffer(raw, "<f4").reshape(-1, 2)
        require(np.isfinite(stereo).all(), "invalid sound")
        amp = np.max(abs(stereo), axis=1)
        strong = np.flatnonzero(amp > 0.10)
        if len(strong):
            offsets.append((strong + count, amp[strong]))
        count += len(amp)
    samples = np.concatenate([x[0] for x in offsets])
    heights = np.concatenate([x[1] for x in offsets])
    splits = np.flatnonzero(np.diff(samples) > 4800) + 1
    events = []
    for group in np.split(np.arange(len(samples)), splits):
        sub = samples[group]
        if sub[0] < 100 or sub[-1] > count - 100:
            continue
        require(len(sub) >= 16, "unexpected transient")
        by_level = [sub[heights[group] > level] for level in [0.10, 0.12, 0.14]]
        require(all(len(v) > 0 for v in by_level), "indeterminate event")
        edges = [int(v[0]) for v in by_level]
        events.append((edges[1], max(abs(x - edges[1]) for x in edges)))
    return events, count


def segment_report(paired, active):
    result = []
    for segment in active:
        events = [r for r in paired if segment["start"] <= r["video_frame"] < segment["end"]]
        require(47 <= len(events) <= 52, "decoded segment event count")
        result.append(dict(start=segment["start"], end=segment["end"], events=len(events),
                           first_ms=events[0]["delta_ms"], last_ms=events[-1]["delta_ms"],
                           peak_upper_ms=max(abs(r["delta_ms"])+r["uncertainty_ms"] for r in events)))
    require(sum(s["events"] for s in result) == len(paired), "events outside active video")
    return result


def inspect(stamp):
    require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp), "run ID")
    root = ROOT / stamp
    path = root / "clips" / "clip-001.mp4"
    prior = [json.loads(line) for line in (root / "decode.jsonl").read_text().splitlines()]
    require(len(prior) >= 2 and "synchronization" in prior[0], "full decode required")
    require((root / "native.log").read_text().splitlines()[0] == "mode Long", "wrong mode")
    tracks = probe(path, "-show_streams")["streams"]
    video, audio = (next(t for t in tracks if t["codec_type"] == kind) for kind in ["video", "audio"])
    vt, at = Fraction(video["time_base"]), Fraction(audio["time_base"])
    require(at == Fraction(1, 48000) and int(audio["sample_rate"]) == 48000, "audio clock")
    require(audio["start_pts"] == video["start_pts"] == 0, "non-zero clock origin")
    frames = probe(path, "-select_streams", "v:0", "-show_frames", "-show_entries",
                   "frame=pts")["frames"]
    sound = probe(path, "-select_streams", "a:0", "-show_frames", "-show_entries",
                  "frame=pts,nb_samples")["frames"]
    pos = 0
    for block in sound:
        require(block["pts"] == pos, "non-contiguous PCM time")
        pos += block["nb_samples"]
    pcm, n = pulses(path)
    require(pos == n, "PCM frame mismatch")
    markers, flashes = video_stream(path)
    active = pause_boundaries(markers, True)
    if "active" in prior[0]:
        require(active == prior[0]["active"], "different pause boundaries on second pass")
    require(len(flashes) == len(frames), "frame count")
    ids = np.flatnonzero(np.diff(flashes.astype(int)) > 0) + 1
    require(len(ids) == prior[0]["synchronization"]["pairs"], "event count mismatch")
    paired = []
    used = set()
    for index in ids:
        pts = frames[index]["pts"] * vt
        best = min(pcm, key=lambda t: abs(t[0]*at - pts))
        instant, spread = best
        require(best not in used and abs(instant*at-pts) < Fraction(120, 1000), "event mismatch")
        used.add(best)
        paired.append(dict(video_frame=int(index), audio_sample=instant,
                           delta_ms=float(1000*(instant*at-pts)),
                           uncertainty_ms=float(1000*(spread*at + at + vt))))
    require(all(i*at < Fraction(1, 4) or (n-i)*at < Fraction(1, 4)
                for i, s in set(pcm) - used), "missing visual edge")
    peak = max(abs(p["delta_ms"]) + p["uncertainty_ms"] for p in paired)
    drift = abs(paired[0]["delta_ms"] - paired[-1]["delta_ms"])
    upper = drift + paired[0]["uncertainty_ms"] + paired[-1]["uncertainty_ms"]
    summary = {"events": len(paired), "peak_upper_ms": peak, "drift_ms": drift,
               "drift_upper_ms": upper, "first": paired[0], "last": paired[-1],
               "segments": segment_report(paired, active)}
    with (root / "packet-sync.jsonl").open("x", encoding="utf8") as out:
        for row in [*paired, summary]:
            out.write(json.dumps(row) + "\n")
    print(summary)
    require(peak <= 50 and upper <= 20, "decoded synchronization bound")


if __name__ == "__main__":
    inspect(sys.argv[1])
