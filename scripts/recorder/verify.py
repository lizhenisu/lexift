"""Independent synthetic WGC review. Never opens a real device or desktop."""
from fractions import Fraction
import concurrent.futures
import io
import json
import math
from pathlib import Path
import re
import subprocess
import sys
import time
import numpy as np

ROOT = Path(__file__).resolve().parents[2] / "target" / "m14"
FLAGS = getattr(subprocess, "CREATE_NO_WINDOW", 0)
FINAL = (1 << 18) - 1
PAUSED = FINAL - 1


def require(ok, reason):
    if not ok:
        raise AssertionError(reason)


def decoder_input(path):
    # The read-only, seekable handle stays pinned through independent
    # decoding. Ordinary published artifacts retain their original path mode.
    if isinstance(path, io.FileIO):
        require(path.readable() and not path.writable() and path.seekable(), "invalid fixture handle")
        path.seek(0)
        return "fd:", path
    return str(path), subprocess.DEVNULL


def probe(path, *flags):
    source, read_from = decoder_input(path)
    run = subprocess.run(["ffprobe", "-v", "error", "-threads", "2", *flags, "-of", "json", source],
                         stdin=read_from, stdout=subprocess.PIPE,
                         stderr=subprocess.PIPE, creationflags=FLAGS, timeout=300)
    require(run.returncode == 0 and not run.stderr, "probe")
    return json.loads(run.stdout)


def stream(path, frame_bytes, block, *flags):
    source, read_from = decoder_input(path)
    args = ["ffmpeg", "-v", "error", "-nostdin", "-xerror", "-threads", "3",
            "-i", source, *flags, "-"]
    with subprocess.Popen(args, stdin=read_from, stdout=subprocess.PIPE,
                          stderr=subprocess.DEVNULL, creationflags=FLAGS) as p:
        try:
            while data := p.stdout.read(frame_bytes * block):
                require(len(data) % frame_bytes == 0, "truncated frame")
                yield data
            require(p.wait(timeout=45) == 0, "decode")
        finally:
            if p.poll() is None:
                p.kill()


def check_colors(colors):
    wanted = np.array([[255, 0, 0], [0, 255, 0], [0, 0, 255], [51, 85, 170]])
    require(np.max(np.abs(colors - wanted)) <= 24, "color or partial update")


def video_stream(path):
    result = []
    flashes = []
    for data in stream(path, 155 * 45 * 3, 24, "-map", "0:v:0", "-an",
                       "-vf", "crop=620:180:0:0,scale=155:45:flags=neighbor",
                       "-fps_mode", "passthrough", "-pix_fmt", "rgb24", "-f", "rawvideo"):
        rgb = np.frombuffer(data, np.uint8).reshape(-1, 45, 155, 3)
        markers = rgb[:, 6, np.arange(6, 150, 8), 0]
        require(np.all((markers < 40) | (markers > 214)), "ambiguous marker")
        values = (markers > 127) @ (1 << np.arange(18))
        result.extend(values.tolist())
        colors = rgb[:, 27, [53, 86, 117, 140]].astype(np.int16)
        check_colors(colors)
        flashes.extend((rgb[:, 27, 20, 0] > 150).tolist())
    return np.asarray(result), np.asarray(flashes)


def changing(ids, expected, fps):
    require(len(ids) == expected, "frame count")
    require(ids[-1] == FINAL, "final marker")
    require(not np.any(ids == PAUSED), "paused sample")
    require(not np.any(ids[:-3] == FINAL), "early final")
    live = ids[ids != FINAL]
    delta = np.diff(live) % (1 << 18)
    require(np.max(delta, initial=0) <= 800, "backward or skipped identity")
    rate = (1 + np.count_nonzero(delta)) * fps / len(live)
    require(rate >= (27 if fps == 30 else 54), "dynamic updates")
    return rate


def pause_boundaries(ids, long, *, diagnostic=False):
    """Recover pauses from QPC markers in the video, without host progress."""
    require(not (long and diagnostic), "incompatible segment modes")
    segments, frames = (6, 6000) if long else ((6, 240) if diagnostic else (2, 75))
    # The 18-bit marker advances in 5 ms ticks.  A 360 ms suspension
    # separates the last old frame from the first newly captured frame.
    # Allow 60 ms of timing jitter and a marker counter wrap.
    live = ids[ids != FINAL]
    ticks = np.diff(live) % (1 << 18)
    gaps = np.flatnonzero(ticks >= 60)
    require(len(gaps) == segments-1 and np.all(ticks[gaps] <= 800), "pause count or duration")
    cuts = [0, *(gaps+1).tolist(), len(ids)]
    result = []
    for start, end in zip(cuts, cuts[1:]):
        # Acknowledgement and final presentation add a few frames.  An
        # entire 360 ms suspension must never increase active duration.
        require(abs(end-start-frames) <= 12, "incorrect active segment length")
        part = live[start:end]
        rate = (1 + np.count_nonzero(np.diff(part))) * 60 / len(part)
        require(rate >= 54, "slow active segment")
        result.append(dict(start=start, end=end, hz=rate,
                           preceding_gap_ms=int(ticks[start-1])*5 if start else None))
    require(abs(len(ids)-segments*frames) <= 12, "incorrect total active time")
    return result


def field_levels(ids):
    """The controlled moving field uses unsigned 32-bit arithmetic."""
    values = np.asarray(ids, dtype=np.uint64)[:, None]
    cells = np.arange(200, dtype=np.uint64)[None, :]
    mixed = (values * 374761393 + cells * 668265263) & 0xffffffff
    mixed = ((mixed ^ (mixed >> 13)) * 1274126177) & 0xffffffff
    mixed ^= mixed >> 16
    return 38 + (mixed >> 30).astype(np.int16) * 60


def motion_field(path, ids):
    """Read all 200 tile centers, aligned to each independent top-row ID."""
    n, changed, worst_index, wrong = 0, 0, -1, 0
    peak = -1.
    previous = None
    for data in stream(path, 120*100*3, 24, "-map", "0:v:0", "-an",
                       "-vf", "crop=1920:800:0:224,scale=120:100:flags=neighbor",
                       "-fps_mode", "passthrough", "-pix_fmt", "rgb24", "-f", "rawvideo"):
        pixels = np.frombuffer(data, np.uint8).reshape(-1, 10, 10, 20, 6, 3)
        center = pixels[:, :, 4:6, :, 2:4].mean(axis=(2, 4, 5)).reshape(-1, 200)
        levels = field_levels(ids[n:n+len(center)])
        require(levels.shape == center.shape, "moving field length")
        errors = np.abs(center - levels)
        means = errors.mean(axis=1)
        bad = int(np.argmax(means))
        if means[bad] > peak:
            peak, worst_index = float(means[bad]), n+bad
        wrong = max(wrong, int(np.max(np.count_nonzero(errors >= 30, axis=1))))
        values = np.rint((center-38)/60).astype(np.int16)
        adjacent = values if previous is None else np.vstack((previous, values))
        changed += int(np.count_nonzero(np.diff(adjacent, axis=0)))
        previous = values[-1].copy()
        n += len(center)
    require(n == len(ids) and n > 1, "moving field incomplete")
    stats = dict(frames=n, cells=n*200, max_mean_error=peak, worst_frame=worst_index,
                 wrong_cells_max=wrong, changing_fraction=changed/((n-1)*200))
    with (path.parent.parent / "dense-analysis.json").open("x", encoding="utf8") as out:
        json.dump(stats, out)
    require(peak <= 10 and wrong <= 10 and stats["changing_fraction"] >= .65,
            "moving background inconsistency")
    return stats


def check_recovery_spectra(peaks, mode):
    # [100 ms window, 440/660 Hz, left/right]. Reject silent windows, a
    # missing channel or residual mixed samples in a single-input retry.
    require(peaks.ndim == 3 and peaks.shape[1:] == (2, 2) and len(peaks) >= 8 and
            np.isfinite(peaks).all() and np.min(peaks) >= 0, "recovery tone coverage")
    system, mic = peaks[:, 0], peaks[:, 1]
    if mode == "Mixed":
        ratio = system / np.maximum(mic, 1e-9)
        require(np.min(peaks) > .009 and np.min(ratio) > .7 and np.max(ratio) < 1.4,
                "recovery mixed PCM")
    elif mode == "System":
        require(np.min(system) > .018 and np.max(mic) < .006, "recovery system PCM")
    elif mode == "Microphone":
        require(np.min(mic) > .018 and np.max(system) < .006, "recovery microphone PCM")
    else:
        raise AssertionError("unknown recovery input")


def audio_stream(path, mode, expected, fps, *, recovery=False):
    levels = []
    count = 0
    tones = []
    stable = []
    if recovery:
        require(fps <= expected <= 4*fps, "short fault segment duration")
    for data in stream(path, 8, 48000, "-map", "0:a:0", "-vn", "-f", "f32le"):
        pcm = np.frombuffer(data, "<f4").reshape(-1, 2)
        if recovery:
            # Bound the review and avoid encoder delay and tail padding.
            require(count + len(pcm) <= expected * 48000 // fps + 1024, "extra recovery PCM")
            for i in range(0, len(pcm) - 4799, 4800):
                if count+i >= 4800 and count+i+9600 <= expected * 48000 // fps:
                    # Both fixture tones have an integer cycle count in 100 ms.
                    spectrum = abs(np.fft.rfft(pcm[i:i+4800], axis=0)) / 4800
                    stable.append(spectrum[[44, 66]])
        count += len(pcm)
        require(np.isfinite(pcm).all() and np.max(abs(pcm)) < 0.95, "clipping")
        x = pcm[:, 0]
        usable = (len(x) // 240) * 240
        if usable:
            levels.extend(np.sqrt(np.mean(x[:usable].reshape(-1, 240)**2, axis=1)))
        if len(x) == 48000:
            spectrum = abs(np.fft.rfft(x)) / len(x)
            tones.append([float(np.max(spectrum[h-2:h+3])) for h in (440, 660)])
    require(abs(count - expected * 48000 / fps) <= 1024, "audio padding")
    if recovery:
        check_recovery_spectra(np.asarray(stable), mode)
    if expected >= fps:
        require(tones, "missing full spectrum")
        magnitude = np.median(tones, axis=0)
        if mode == "Mixed":
            require(min(magnitude) > 0.009 and 0.7 < magnitude[0] / magnitude[1] < 1.4, "mixed PCM")
        elif mode == "System":
            require(magnitude[0] > 0.018 and magnitude[1] < 0.006, "system PCM")
        elif mode == "Microphone":
            require(magnitude[1] > 0.018 and magnitude[0] < 0.006, "input PCM")
    return np.asarray(levels) > 0.11, count


def synchronization(video, audio, fps, active):
    def edges(binary, rate):
        ix = np.flatnonzero(np.diff(binary.astype(int)) > 0) + 1
        return (ix - 0.5) / rate
    vs, audio_pts = edges(video, fps), edges(audio, 200)
    require(294 <= len(vs) <= 306 and abs(len(vs) - len(audio_pts)) <= 2, "pulse count")
    paired = []
    unused = set(range(len(audio_pts)))
    for v in vs:
        best = int(np.argmin(abs(audio_pts - v)))
        require(best in unused and abs(audio_pts[best] - v) <= 0.12, "incomplete pulse pairing")
        unused.remove(best)
        paired.append((v, float(audio_pts[best]-v) * 1000))
    require(all(audio_pts[i] < 0.22 or audio_pts[i] > len(video)/fps - 0.22 for i in unused),
            "unpaired pulse")
    diffs = np.array([pair[1] for pair in paired])
    uncertainty = 500 / fps + 2.5
    upper = float(np.max(abs(diffs))) + uncertainty
    drift = abs(float(diffs[-1] - diffs[0]))
    segments = []
    for segment in active:
        # Match the first white *frame* to its decoded segment. The
        # midpoint used for coarse timing is half a frame earlier.
        errors = [d for t, d in paired if segment["start"] <= round(t*fps+.5) < segment["end"]]
        require(47 <= len(errors) <= 52, "segment event count")
        segments.append({"count": len(errors), "min_ms": min(errors), "max_ms": max(errors)})
    return {"pairs": len(paired), "segments": segments, "first_ms": float(diffs[0]),
            "last_ms": float(diffs[-1]), "raw_max_ms": float(np.max(abs(diffs))),
            "uncertainty_ms": uncertainty, "max_upper_ms": upper, "raw_drift_ms": drift,
            "drift_upper_ms": drift + uncertainty*2}


def video_policy(path, v, w, h, fps, count, duration):
    require(v["codec_name"] == "h264" and v["profile"] == "High" and v["pix_fmt"] == "yuv420p",
            "codec policy")
    require((v["width"], v["height"]) == (w, h), "unexpected dimensions")
    require(Fraction(v["avg_frame_rate"]) == fps and int(v["nb_frames"]) == count, "cadence")
    tb = Fraction(v["time_base"])
    require(abs(Fraction(v["duration"]) - Fraction(count, fps)) <= tb + Fraction(1, 1000000),
            "video duration")
    require(abs(int(duration)/1e6 - count/fps) < 2e-6, "container duration")
    colors = {"color_range": "tv", "color_space": "bt709",
              "color_primaries": "bt709", "color_transfer": "bt709"}
    require(all(v.get(k) == value for k, value in colors.items()), "stream color fields")
    frames = probe(path, "-select_streams", "v:0", "-show_frames", "-show_entries",
                   "frame=pts,color_space,color_range,color_transfer,color_primaries")["frames"]
    require(len(frames) == count, "decoded count")
    for i, f in enumerate(frames):
        require(all(f.get(k) == value for k, value in colors.items()), "decoded color fields")
        require(abs(f["pts"]*tb - Fraction(i, fps)) <= tb, "nonuniform PTS")


def inspect(task, *, diagnostic=False):
    path, parts, long = task
    start = time.monotonic()
    (_, number, dpi, fps, quality, audio, width, height, count, duration,
     source_frames, changes, samples, submitted, encoded, sealed, finalize,
     capture, conversion, submit, texture) = parts
    fps, count, w, h = int(fps), int(count), int(width), int(height)
    streams = probe(path, "-show_streams")["streams"]
    require(len(streams) == 1 + (audio != "Silent"), "stream count")
    v = next(item for item in streams if item["codec_type"] == "video")
    require(int(encoded) > 0 and int(sealed) > 0, "encoding observations")
    video_policy(path, v, w, h, fps, count, duration)
    ids, flashes = video_stream(path)
    rate = changing(ids, count, fps)
    require(int(changes) >= (27 if fps == 30 else 54) * count / fps, "submission rate")
    target = (8000000 if quality == "Standard" else 12000000) * w * h * fps // (1920*1080*30)
    metrics = dict(clip=int(number), dpi=int(dpi), fps=fps, quality=quality, audio=audio,
                   frames=count, rate=rate, width=w, height=h, duration_s=count / fps,
                   updates=int(changes), source_frames=int(source_frames), target_bps=target,
                   actual_bps=int(v["bit_rate"]), submitted_us=int(submitted), encoded_us=int(encoded),
                   sealed_us=int(sealed), finalize_us=int(finalize), capture_p95_ms=float(capture),
                   conversion_p95_ms=float(conversion), submit_p95_ms=float(submit),
                   gpu_texture_estimate=int(texture))
    if long or (w, h) == (1920, 1080):
        require((dpi, fps, quality, audio, w, h) == ("120", 60, "High", "Mixed", 1920, 1080),
                "wrong full-size test profile")
        metrics["active"] = pause_boundaries(ids, long, diagnostic=diagnostic)
    if audio != "Silent":
        a = next(item for item in streams if item["codec_type"] == "audio")
        require(a["codec_name"] == "aac" and a["profile"] == "LC" and
                int(a["sample_rate"]) == 48000 and a["channels"] == 2, "AAC policy")
        require(int(samples) == count*48000//fps, "PCM coverage")
        waveform, length = audio_stream(path, audio, count, fps)
        metrics["pcm_frames"] = length
        if long:
            metrics["synchronization"] = synchronization(flashes, waveform, fps, metrics["active"])
    metrics["decode_s"] = time.monotonic() - start
    if w == 1920 and h == 1080 and (path.parent.parent / "dense.txt").exists():
        metrics["moving_field"] = motion_field(path, ids)
    return metrics


def p95(items):
    return sorted(items)[math.ceil(len(items)*.95)-1]


def verify(stamp):
    require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp), "run ID")
    run = ROOT / stamp
    log = (run / "native.log").read_text(encoding="utf-8").splitlines()
    mode = log[0].split()[1]
    items = [line.split() for line in log if line.startswith("clip ")]
    expected = {"Long": 1, "Smoke": 2, "Matrix": 80}[mode]
    require(len(items) == expected and log[-1] == "passed release", "incomplete native results")
    require([int(i[1]) for i in items] == list(range(1, expected+1)), "identity order")
    if mode == "Smoke":
        require(items[0][2:8] == ["96", "30", "High", "Silent", "640", "360"] and
                items[1][2:8] == ["120", "60", "High", "Mixed", "1920", "1080"], "smoke profile")
    if mode == "Matrix":
        for dpi in ("96", "120"):
            for fps in ("30", "60"):
                for quality in ("Standard", "High"):
                    modes = [row[5] for row in items if row[2:5] == [dpi, fps, quality]]
                    require(modes == ["Silent", "System"] * 5, "matrix")
    tasks = [(run / "clips" / f"clip-{int(item[1]):03}.mp4", item, mode == "Long") for item in items]
    with (run / "decode.jsonl").open("x", encoding="utf8") as out:
        def record(data):
            out.write(json.dumps(data) + "\n")
            out.flush()
        failures = []
        good = []
        with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
            results = [pool.submit(inspect, task) for task in tasks]
            for i, job in enumerate(results):
                try:
                    metrics = job.result()
                    record(metrics)
                    good.append(metrics)
                except Exception as ex:
                    stage = str(ex) if isinstance(ex, AssertionError) else type(ex).__name__
                    record({"failed": i+1, "stage": stage})
                    failures.append((i+1, stage))
        if failures:
            print(failures[:6])
            raise AssertionError("failed decoded clips")
        if (run / "dense.txt").exists():
            require((run / "dense.txt").read_text(encoding="utf8") == "v1" and mode in ("Smoke", "Long")
                    and sum("moving_field" in item for item in good) == 1, "missing 1080p motion analysis")
        summary = {"clips": expected, "first_encoded_p95_us": p95([s["encoded_us"] for s in good]),
                   "stop_to_sealed_p95_us": p95([s["sealed_us"] for s in good]),
                   "min_hz": {fps: min(s["rate"] for s in good if s["fps"] == fps)
                              for fps in set(s["fps"] for s in good)}}
        record(summary)
        print(summary)
        if mode == "Matrix":
            require(summary["first_encoded_p95_us"] <= 750000, "first encoded P95")
            require(summary["stop_to_sealed_p95_us"] <= 2000000, "sealed P95")
        if mode == "Long":
            sync = good[0]["synchronization"]
            print(sync)
            require(sync["max_upper_ms"] <= 50 and sync["raw_drift_ms"] <= 20, "synchronization")
        record({"passed": expected})


if __name__ == "__main__":
    try:
        verify(sys.argv[1])
    except Exception as exc:
        print("verification failed", str(exc) if isinstance(exc, AssertionError) else type(exc).__name__)
        sys.exit(1)
