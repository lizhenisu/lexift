"""Align one captured preview window's numeric card samples to decoded MP4.

WGC's system-relative time is an observation of the application surface. The
native-tests host has no speaker. Encoded AAC is a separate file reference,
not sound from an output device. Keep delivery latency and input latency
separate from the relative error after the first changing picture.
"""
import json
import re
import sys
import hashlib
from datetime import datetime, timezone
from fractions import Fraction
from statistics import linear_regression

from check_result import checked
from packet_sync import pulses
from verify import ROOT, probe, require


def markers(ids, flashes):
    require(len(ids) == len(flashes) and len(ids) >= 16, "preview reference markers")
    lookup = {}
    for index, (identity, flash) in enumerate(zip(ids, flashes, strict=True)):
        require(0 <= identity < 1 << 18 and flash in (0, 1), "preview source marker")
        if index and identity == ids[index-1]:
            require(flash == flashes[index-1], "duplicate ID at flash edge")
            continue
        require(identity not in lookup, "ambiguous nonadjacent preview ID")
        lookup[identity] = index
    return lookup


def check_pcm(path, length):
    sound = probe(path, "-select_streams", "a:0", "-show_streams")["streams"][0]
    require(Fraction(sound["time_base"]) == Fraction(1, 48000) and sound["start_pts"] == 0,
            "nonzero audio origin")
    decoded = probe(path, "-select_streams", "a:0", "-show_frames",
                    "-show_entries", "frame=pts,nb_samples")["frames"]
    samples = 0
    for row in decoded:
        require(row["pts"] == samples and row["nb_samples"] > 0, "audio discontinuity")
        samples += row["nb_samples"]
    require(samples == length, "different PCM length")


def continuous_summary(ids, flashes, fps, audio, pairs, seconds):
    require(seconds in (12, 600) and fps == 60 and audio and
            seconds*fps <= len(ids) <= (seconds+3)*fps, "continuous playback profile")
    gaps = [i for i in range(1, len(ids)) if (ids[i]-ids[i-1]) % (1 << 18) >= 150]
    require(len(gaps) == 1 and gaps[0] >= seconds*fps-1, "pause interrupted observation")
    # Only compare complete pulses. At a cut either stream can have an
    # edge belonging to an incomplete flash. Inside this window every
    # rising edge must occur exactly once and retain the two-second cadence.
    expected = [i for i in range(1, len(ids)) if not flashes[i-1] and flashes[i]
                and .2 <= i/fps < seconds-.2]
    require(seconds//2-1 <= len(expected) <= seconds//2 and
            [e["source"] for e in pairs] == expected, "incomplete continuous preview flashes")
    samples = [e["sample"] for e in pairs]
    require(all(abs(b-a-96000) <= 2400 for a, b in zip(samples, samples[1:])) and
            {s for s, _ in audio if .32 <= s/48000 < seconds-.32} <= set(samples),
            "missing or reused pulse")
    first, last = pairs[0], pairs[-1]
    drift = abs(last["relative_delta_ms"]-first["relative_delta_ms"])
    return dict(seconds=seconds, pause_index=gaps[0], paired=len(pairs),
                first_ms=first["relative_delta_ms"], last_ms=last["relative_delta_ms"],
                peak_upper_ms=max(abs(p["relative_delta_ms"])+p["precision_ms"] for p in pairs),
                drift_ms=drift, drift_upper_ms=drift+first["precision_ms"]+last["precision_ms"])


def align(record, ids, flashes, fps, audio, seconds=0):
    points = record["points"]
    lookup = markers(ids, flashes)
    limits = {0: 2048, 12: 5120, 600: 196608}
    require(fps in (30, 60) and 8 <= len(points) <= len(lookup) and
            seconds in limits and len(points) <= record["samples"] <= limits[seconds], "visible sample count")
    hz = record["frequency"]
    require(hz > 0 and 0 < record["before"] <= record["after"] < record["end"], "QPC brackets")
    before, after, end = (record[field]*1000/hz for field in ("before", "after", "end"))
    duration_ms = len(ids)*1000/fps
    require(duration_ms-100 <= end-before <= duration_ms+750, "visible playback total time")
    indices, seen, arrivals, offsets = [], [], [], []
    for point in points:
        index = lookup.get(point["id"])
        require(index is not None and point["flash"] == flashes[index], "foreign or torn preview sample")
        if indices:
            require(index > indices[-1] and point["frame"] > seen[-1] and point["read"] > arrivals[-1],
                    "nonmonotonic preview")
        # SystemRelativeTime is the compositor's frame timestamp. The
        # CPU can finish reading the buffer before that boundary. Record
        # the signed offset and verify both clocks without clamping it.
        require(min(point["read"], point["frame"]) > 0 and
                abs(point["read"]-point["frame"]) <= 1_500_000, "inconsistent capture clocks")
        indices.append(index)
        seen.append(point["frame"])
        arrivals.append(point["read"])
        offsets.append((point["read"] - point["frame"])/10_000)
    require(indices[0] == 0 and points[-1]["id"] == ids[-1], "preview did not reach its endpoint")
    require(points[0]["read"]/10_000 <= before <= seen[1]/10_000 <= after+600, "unbracketed first change")
    # The initial paused frame predates the click. Anchor on the first
    # post-click, independently observed motion and its decoded zero-based PTS.
    first = seen[1]/10_000 - indices[1]*1000/fps
    wall = [(tick-seen[1])/10_000 for tick in seen[1:]]
    media = [(index-indices[1])*1000/fps for index in indices[1:]]
    residual = [w-m for w, m in zip(wall, media, strict=True)]
    cpu_errors = [(t-arrivals[1])/10_000 - m for t, m in zip(arrivals[1:], media, strict=True)]
    flash_pairs = []
    # In the short matrix, only use the 2.6 s before the first pause.
    # A pulse that straddles a pause has no guaranteed intact audio edge.
    for i in range(1, len(indices)):
        idx = indices[i]
        if flashes[indices[i-1]] or not flashes[idx] or (not seconds and idx > 2.5*fps):
            continue
        source = idx
        while source > 0 and flashes[source-1]:
            source -= 1
        if source == 0 or (seconds and not .2 <= source/fps < seconds-.2):
            continue
        entry = dict(source=source, observed=idx, visible_lag_ms=seen[i]/10_000-first-source*1000/fps)
        if audio is not None:
            require(audio, "missing decoded sound pulse")
            sample, spread = min(audio, key=lambda t: abs(t[0]/48000-source/fps))
            require(abs(sample/48000-source/fps) <= .12, "unpaired sound event")
            entry.update(sample=sample, encoded_delta_ms=source*1000/fps-sample/48,
                         relative_delta_ms=seen[i]/10_000-first-sample/48,
                         precision_ms=(spread+1)/48 + .0002)
        flash_pairs.append(entry)
    require(flash_pairs, "missing visible flash before pause")
    actual_rate = len(points)*fps/len(ids)
    reasons = []
    if actual_rate < fps*.9:
        reasons.append("fewer_than_90_percent_visible")
    if max(abs(v) for v in residual) > 50:
        reasons.append("frame_residual_over_50ms")
    if abs(residual[-1]) > 20:
        reasons.append("last_frame_residual_over_20ms")
    if audio is not None and any(abs(e["relative_delta_ms"])+e["precision_ms"] > 50 for e in flash_pairs):
        reasons.append("flash_to_file_pulse_over_50ms")
    report = dict(observed=len(points), file_frames=len(ids), rate_hz=actual_rate,
                distinct_source=len(lookup), missing=len(lookup)-len(points),
                first_change_ms=seen[1]/10_000-before, initial_clock_ms=first-before,
                max_step=max(b-a for a, b in zip(indices, indices[1:])),
                min_cpu_minus_frame_ms=min(offsets), max_cpu_minus_frame_ms=max(offsets),
                max_cpu_residual_ms=max(abs(v) for v in cpu_errors),
                last_cpu_residual_ms=cpu_errors[-1], elapsed_ms=end-before,
                speed=linear_regression(wall, media).slope,
                max_residual_ms=max(abs(v) for v in residual), last_residual_ms=residual[-1],
                events=flash_pairs, review=reasons)
    if seconds:
        report["continuous"] = continuous_summary(ids, flashes, fps, audio, flash_pairs, seconds)
        if report["continuous"]["drift_upper_ms"] > 20:
            reasons.append("flash_to_file_drift_over_20ms")
    return report


def inspect(folder, path, setup, ids, flashes, audit):
    count = setup["visible_passes"]
    require(1 <= count <= 5 and re.fullmatch("[A-F0-9]{64}", setup["clock_sha256"]) and
            setup["source"] == "guarded synthetic rear HWND" and
            not setup["edited"] and not setup["gif"] and setup["speed"] == "1x"
            and setup["sound"] == "Original", "unqualified visible probe")

    def logs(kind):
        rows = [json.loads(line) for line in
                (folder / f"visible-{kind}.jsonl").read_text(encoding="utf8").splitlines()]
        require([r["pass"] for r in rows] == list(range(1, count+1)), "incomplete visible sequence")
        return rows

    require(all(r["affinity"] == 0 for r in logs("guard")), "window exclusion changed")
    require(all(r["status"] == 0 and r["codes"] == ["authorized", "surface", "started"]
                for r in logs("worker")), "incomplete guarded preview helper")
    seconds = setup.get("visible_seconds", 0)
    audio, length = pulses(path) if setup["audio"] else (None, 0)
    if seconds:
        require(count == 1 and setup["audio"], "continuous preview requires mixed audio")
        check_pcm(path, length)
    reports = [align(record, ids, flashes, setup["fps"], audio, seconds) for record in logs("clock")]
    if not audit:
        with (folder / "visible-analysis.json").open("x", encoding="utf8") as out:
            json.dump(reports, out, indent=2)
    return reports


def matrix(stamps):
    require(len(stamps) == len(set(stamps)) == 8, "eight different application runs required")
    groups, digests, files, reports = {}, set(), set(), []
    for stamp in stamps:
        require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp), "fixture ID")
        folder = ROOT / "host" / stamp

        def read(name):
            return json.loads((folder / name).read_text(encoding="utf8"))

        config, result = read("setup.json"), read("host-decode.json")
        require(read("result.json")["status"] == "passed" and result["codec"] == "h264",
                "unverified visible source")
        with (folder / "video.mp4").open("rb") as src:
            sha = hashlib.file_digest(src, "sha256").hexdigest().upper()
        events = [json.loads(line) for line in (folder / "review.jsonl").read_text(encoding="utf8").splitlines()]
        require([r["sha256"] for r in events if r["step"] == "saved"] == [sha], "visible fixture changed")
        files.add(sha)
        key = (config["dpi"], config["fps"], config["audio"])
        require(key not in groups and config["audio"] == result["audio"], "duplicate or mislabeled fixture")
        samples = read("visible-analysis.json")
        expected = 3 if key[2] else 2
        require(expected == len(samples) == config["visible_passes"] == result["visible"]["passes"],
                "wrong number of passes")
        require(all(r["file_frames"] == result["frames"] and r["events"] and
                    all(("sample" in e) == key[2] for e in r["events"]) for r in samples),
                "missing observed pulse")
        digests.add((config["sha256"], config["clock_sha256"]))
        groups[key] = dict(source=stamp, passes=expected, hz_min=min(r["rate_hz"] for r in samples),
                           observed=sum(r["observed"] for r in samples),
                           reference=sum(r["file_frames"] for r in samples),
                           missing=sum(r["missing"] for r in samples))
        reports.extend(samples)
    require(set(groups) == {(d, f, a) for d in (96, 120) for f in (30, 60) for a in (True, False)}
            and len(digests) == 1 and len(files) == 8 and len(reports) == 20, "incomplete visible matrix")
    pulses_seen = [event for report in reports for event in report["events"] if "sample" in event]
    summary = dict(passes=len(reports), pairs=len(pulses_seen),
                   peak_file_pulse_ms=max(abs(e["relative_delta_ms"])+e["precision_ms"] for e in pulses_seen),
                   peak_residual_ms=max(r["max_residual_ms"] for r in reports),
                   final_residual_ms=max(abs(r["last_residual_ms"]) for r in reports),
                   below_rate=sum("fewer_than_90_percent_visible" in r["review"] for r in reports),
                   issues=sum(bool(r["review"]) for r in reports))
    result = dict(summary=summary, builds=list(digests),
                  groups={f"{d}-{f}-{int(a)}": v for (d, f, a), v in groups.items()})
    target = ROOT / "host" / stamps[0] / datetime.now(timezone.utc).strftime("visible-matrix-%Y%m%dT%H%M%S.%fZ.json")
    with target.open("x", encoding="utf8") as out:
        json.dump(result, out, indent=2)
    print(target.name)
    print(json.dumps(result))
    require(summary["issues"] == 0, "visible observation thresholds")


if __name__ == "__main__":
    checked(matrix, sys.argv[1:])
