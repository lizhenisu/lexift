"""Review synthetic files, independently captured display times and only
the amplitude / pulse timing of this test process. Never opens an endpoint."""
import argparse
from fractions import Fraction
from hashlib import file_digest
import json
import math
from pathlib import Path
import re
import sys
from statistics import median

import numpy as np

from verify import ROOT, probe, require, stream, video_policy, video_stream


def regular(p, folder=False):
    data = p.lstat()
    require(not getattr(data, "st_file_attributes", 0) & 1024 and not p.is_symlink(), "linked fixture")
    if folder:
        require(p.is_dir(), "missing folder")
    else:
        require(p.is_file() and data.st_nlink == 1, "unexpected output path")
    return p


def identity(p):
    with regular(p).open("rb") as f:
        return file_digest(f, "sha256").hexdigest().upper()


def parse(text, fps, seconds):
    values = {}
    points = []
    signals = []
    counts = dict(ready=4, show=4, presented=2, done=2, source=2, meter=6, pulse=6, retired=0)
    previous = None
    next_tags = {None:{"source"},"source":{"ready"},"ready":{"show"},"show":{"show","presented"},
                 "presented":{"show","done"},"done":{"meter"},"meter":{"pulse","retired"},
                 "pulse":{"pulse","retired"},"retired":set()}
    for line in text.splitlines():
        item, *data = line.split(" ")
        allowed = next_tags[previous]
        require(item in allowed or (item == "done" and previous == "show" and "presented" in values),
                "unexpected trace order")
        previous = item
        require(item in counts and len(data) == counts[item] and all(
            re.fullmatch(r"[0-9]{1,19}", v) for v in data), "unexpected trace field")
        row = [int(v) for v in data]
        require("retired" not in values, "event after retirement")
        if item in ("ready", "show"):
            require(("source" in values and "done" not in values and "meter" not in values)
                    and (item == "ready") == (not points), "invalid display sequence")
            points.append(row)
        elif item == "pulse":
            require("meter" in values, "isolated pulse")
            signals.append(row)
        else:
            require(item not in values, "duplicate trace field")
            values[item] = row
    require(set(values) == {"presented", "done", "source", "meter", "retired"}
            and values["source"] == [seconds, fps], "incomplete session")
    total = fps*seconds
    drawn, frames = values["presented"]
    samples, shown = values["done"]
    require(shown == len(points) and total*.9 <= shown <= drawn <= frames == total
            and shown <= samples <= (196608 if seconds == 600 else 4096), "presentation counts")
    return points, signals, values


def picture(points, fps, total):
    prior = -1
    qpc = 0
    measured = []
    flashes = []
    for tick, read, number, on in points:
        require(tick > qpc and read > 0 and abs(read-tick) <= 1_500_000 and
                prior < number < total and ((number+fps) % (2*fps) < fps//10) == bool(on)
                and on in (0, 1), "untrustworthy window sample")
        if on and (not flashes or number//(2*fps) != flashes[-1][0]//(2*fps)):
            flashes.append((number, tick))
        if prior >= 0:
            measured.append(tick/10000 - number*1000/fps)
        prior, qpc = number, tick
    require(points[0][2] == 0 and prior == total-1 and len(measured) >= 8 and
            len(flashes) == total//(2*fps), "incomplete window observations")
    residuals = [t-measured[0] for t in measured]
    return flashes, dict(max_ms=max(map(abs, residuals)), last_ms=residuals[-1],
                         Hz=len(points)*fps/total, count=len(points), frames=total)


def decoded(path, fps, seconds, have_audio):
    streams = probe(path, "-show_streams")["streams"]
    require(len(streams) == 1+have_audio and sum(s["codec_type"] == "video" for s in streams) == 1, "tracks")
    v = next(s for s in streams if s["codec_type"] == "video")
    count = fps*seconds
    video_policy(path, v, 640, 360, fps, count, Fraction(v["duration"])*1000000)
    numbers, states = video_stream(path)
    expected = np.arange(count)
    require(np.array_equal(numbers, expected) and np.array_equal(
        states, ((expected+fps) % (2*fps)) < fps//10), "number or marker mismatch")
    if not have_audio:
        return []
    a = next(s for s in streams if s["codec_type"] == "audio")
    require(a["codec_name"] == "aac" and a["sample_rate"] == "48000" and a["channels"] == 2,
            "audio stream")
    require(abs(float(a["start_time"])) < .05 and abs(float(a["duration"])-seconds) < .1,
            "audio timeline")
    blocks = []
    total = 0
    for data in stream(path, 8, 48*400, "-map", "0:a:0", "-vn", "-f", "f32le", "-ac", "2", "-ar", "48000"):
        samples = np.frombuffer(data, dtype="<f4").reshape(-1, 2)
        require(np.isfinite(samples).all() and np.max(np.abs(samples)) < .012, "unexpected source amplitude")
        total += len(samples)
        require(total < (seconds+1)*48000, "unbounded audio")
        timed = samples[:len(samples)//48*48].reshape(-1, 48, 2)
        blocks.append(np.sqrt(np.mean(timed**2, axis=1)))
    require(abs(total-seconds*48000) <= 4800 and blocks, "decoded track length")
    active = np.flatnonzero(np.max(np.concatenate(blocks), axis=1) > 9/32768)
    groups = np.split(active, np.flatnonzero(np.diff(active) > 12)+1)
    require(len(groups) == seconds//2 and all(pulse_shape(g) for g in groups), "pulse shape")
    times = [float(g[0])+float(a["start_time"])*1000 for g in groups]
    require(all(abs(t - (i*2000+1000)) <= 50 for i, t in enumerate(times)), "initial sound timing")
    return times


def pulse_shape(group):
    return 60 <= len(group) <= 96 and group[-1]-group[0] <= 96


def correlate(flashes, signals, meter, origin, voiced):
    packets, frames, gaps, amp, first, last = meter
    require(packets > 0 and 0 < frames <= 640*48000 and first < last
            and 0 <= gaps < packets and packets <= 160000, "zero or invalid endpoint samples")
    require(first <= flashes[0][1] and last >= flashes[-1][1], "unbracketed signals")
    if not voiced:
        require(not signals and amp <= 4, "process emitted audio")
        return dict(pairs=0)
    require(len(signals) == len(flashes) == len(origin) and 24 <= amp <= 512, "unpaired pulses")
    levels = []
    offsets = []
    for i, ((_, tick), (at, count, left, right, z1, z2)) in enumerate(zip(flashes, signals, strict=True)):
        require(first <= at <= last and 60*48 <= count <= 96*48 and count % 48 == 0
                and all(0 < n <= count*amp*amp for n in (left, right)), "invalid pulse energy")
        require(abs(z1*24000/count - 440) < 50 and abs(z2*24000/count - 660) < 55,
                "unexpected channel or frequency")
        require(i == 0 or abs(at-signals[i-1][0]-20000000) < 600000, "process pulse drift")
        offset = (at-tick)/10000
        require(abs(offset) < 600, "inconsistent playback times")
        offsets.append(offset)
        levels.append([math.sqrt(n/count)/32768 for n in (left, right)])
    return dict(pairs=len(signals), signed_audio_minus_window_ms=offsets, source_onsets_ms=origin,
                raw_peak_ms=max(map(abs,offsets)), median_rms=[median(v) for v in zip(*levels, strict=True)],
                endpoint_intervals=gaps)


def references(log, required):
    lines = log.splitlines()
    if not required:
        return log, []
    require(len(lines) > 10, "short clock trace")
    header = [i for i, line in enumerate(lines) if line.startswith("ref ")]
    require(len(header) == 2 and header[0] == 1, "incomplete references")
    spans = []
    for i, (start, name) in enumerate(zip(header, ("before", "after"), strict=True)):
        kind, position, *fields = lines[start].split(" ")
        require((kind,position) == ("ref",name) and len(fields) == 8 and
                all(re.fullmatch(r"[0-9]{1,19}", s) for s in fields), "invalid reference")
        frequency, count, *meter = map(int, fields)
        end = start + 3 + count
        require(0 < frequency <= 100_000_000_000 and 60 <= count <= 2048 and end < len(lines)
                and ((i==0 and end < header[1] and lines[end].startswith("ready ")) or
                     (i==1 and lines[end:] == ["retired"])), "unbounded reference data")
        table = []
        signals = []
        for at, line in enumerate(lines[start+1:end]):
            tag, *row = line.split(" ")
            require((tag,len(row)) == (("position",2) if at<count else ("tone",6)) and
                    all(re.fullmatch(r"[0-9]{1,19}", s) for s in row), "reference field")
            (table if at<count else signals).append([int(n) for n in row])
        spans.append((end, clock_offsets(frequency,table,meter,signals)))
    return "\n".join([lines[0], *lines[spans[0][0]:header[1]], lines[-1]]), [r[1] for r in spans]


def clock_offsets(frequency, table, meter, signals):
    require(0 < table[0][0] < frequency/5 and 3.75*frequency < table[-1][0] < 4.4*frequency
            and 0 < table[0][1] < table[-1][1] and len(signals)==2, "short reference span")
    for (a,t),(b,u) in zip(table,table[1:]):
        require(0 <= b-a <= frequency*.08 and 0 < u-t < 800000
                and abs((u-t)/10000 - (b-a)*1000/frequency) <= 15, "unreliable clock")
    expected = []
    bounds = []
    for at in (1,3):
        readings = [(time + (at*frequency-pos)*10_000_000/frequency)
                    for pos,time in table if abs(pos-at*frequency) <= frequency*.1]
        require(len(readings) >= 4 and min(readings) > 0 and
                max(readings)-min(readings) < 120000, "uncertain pulse position")
        require(all(any(0 < sign*(pos-at*frequency) <= frequency*.05 for pos,_ in table)
                    for sign in (-1,1)), "reference not bracketed")
        tick = signals[len(expected)][0]
        # Both comparisons use 1 ms energy blocks. Carry the edge uncertainty through.
        bounds.append([(tick-max(readings))/10000-1, (tick-min(readings))/10000+1])
        expected.append((at,round(median(readings))))
    raw = correlate(expected,signals,meter,[1000,3000],True)
    require(meter[2] == 0 and meter[1] >= 3.5*48000, "reference capture incomplete")
    lo, hi = min(b[0] for b in bounds), max(b[1] for b in bounds)
    require(-250 <= lo <= hi <= 250 and hi-lo < 25, "unstable reference")
    return dict(range_ms=[lo,hi],sample_bounds_ms=bounds,observed=raw,frequency=frequency,
                clock_count=len(table),first=meter[4],last=meter[5])


def assessment(data, meter, checks):
    require(len(checks)==2 and checks[0]["last"] < meter[4] < meter[5] < checks[1]["first"]
            and checks[0]["frequency"]==checks[1]["frequency"] and meter[2]==0,
            "clock reference order, format or packet loss")
    first,last = (check["range_ms"] for check in checks)
    low,high = min(first[0],last[0]),max(first[1],last[1])
    require(high-low <= 35, "reference changed too far")
    raw = data["signed_audio_minus_window_ms"]
    require(len(raw) in (2,300), "reference profile")
    bound = max(abs(v-b) for v in raw for b in (low,high))
    out = dict(reference_ms=[low,high],adjusted_upper_ms=bound,adjusted_within_50ms=bound<=50,
               raw_within_50ms=data["raw_peak_ms"]<=50,calibration=checks)
    if len(raw)==300:
        drift=median(raw[-10:])-median(raw[:10])
        limit=max(abs(drift+a-b) for a in first for b in last)
        out.update(raw_drift_ms=drift,raw_within_20ms=abs(drift)<=20,
                   drift_upper_ms=limit,drift_within_20ms=limit<=20)
    return out


def review(session):
    require(re.fullmatch("[a-f0-9]{32}", session), "invalid run id")
    folder = regular(regular(ROOT, True)/"playback", True)
    path = regular(folder/session, True)
    note = regular(path/"session.json")
    require(0 < note.stat().st_size <= 8192, "metadata size")
    info = json.loads(note.read_bytes())
    require(info["run"] == session and info["source"] == "internal" and info["observer"] == "private window" and
            info["loopback"] == "own process only" and info["exit"] == 0 and info["completed"] is True
            and info["signals"] == ["authorized", "surface", "started"], "host status")
    sha = info["binary"]
    require(re.fullmatch("[A-F0-9]{64}", sha) and
            identity(regular(ROOT/"bin", True)/("meter-"+sha[:12]+".exe")) == sha, "program identity")
    trace, video = path/"timing.txt", path/"source.mp4"
    require(identity(trace) == info["trace"] and identity(video) == info["mp4"]
            and trace.stat().st_size <= 4*1024**2, "file changed")
    mode, fps = info["mode"], info["fps"]
    require(mode in {"silent","mute","remove","half","original","clock","long"} and
            type(fps) is int and fps in {30,60} and info["dpi"] in {96,120} and
            info["play_pulses"] is (mode != "silent"), "profile")
    seconds = {"long":600,"clock":4}.get(mode,2)
    require(seconds != 600 or fps == 60, "sustained mode")
    main_log, baseline = references(trace.read_text(encoding="ascii"),seconds>2)
    points, signals, values = parse(main_log,fps,seconds)
    flashes, timing = picture(points, fps, seconds*fps)
    decoded_onsets = decoded(video, fps, seconds, mode != "silent")
    sound = correlate(flashes, signals, values["meter"], decoded_onsets, mode in {"original","half","clock","long"})
    if baseline:
        sound.update(assessment(sound,values["meter"],baseline))
    require(identity(trace) == info["trace"] and identity(video) == info["mp4"]
            and json.loads(note.read_bytes()) == info, "inputs changed")
    return dict(binary=sha,run=session,profile=mode,fps=fps,dpi=info["dpi"],frames=timing,
                process_meter=values["meter"],
                sound=sound,source=info["mp4"],trace=info["trace"],physical_sync_measured=False)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("session")
    parser.add_argument("--audit",action="store_true")
    args=parser.parse_args()
    report=review(args.session)
    output=ROOT/"playback"/args.session/"review.json"
    if args.audit:
        require(report == json.loads(regular(output).read_bytes()), "replayed values changed")
    else:
        with output.open("x",encoding="ascii") as out:
            json.dump(report,out,sort_keys=True,allow_nan=False)
    print(json.dumps(dict(timing=report["frames"],pairs=report["sound"]["pairs"]),allow_nan=False))


if __name__ == "__main__":
    try:
        main()
    except AssertionError as e:
        sys.exit("Rejected: "+str(e))
    except Exception as e:
        sys.exit("Incomplete: "+type(e).__name__)
