"""Independently inspect only the synthetic MP4/GIFs for a dedicated run."""
import hashlib
import json
import math
from pathlib import Path
import re
import subprocess
import sys
from fractions import Fraction
import numpy as np
from gif_review import gif_blocks

BASE = Path(__file__).resolve().parents[2] / "target" / "m15"


def require(ok, stage):
    if not ok:
        raise AssertionError(stage)


def execute(args):
    p = subprocess.run(args, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                       stderr=subprocess.PIPE, timeout=90,
                       creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    require(not p.returncode and not p.stderr, "decoder")
    return p.stdout


def probe(path, *flags):
    return json.loads(execute(["ffprobe", "-v", "error", *flags, "-of", "json", str(path)]))


def decode(path, *flags):
    return execute(["ffmpeg", "-v", "error", "-nostdin", "-xerror", "-i", str(path), *flags, "-"])


def expected(tag, fps, gif):
    full = tag in ("source", "copy", "no-audio")
    if full:
        start, end = 0, fps * 2
    elif tag == "one":
        start, end = fps * 2 - 1, fps * 2
    else:
        start, end = 7 * fps // 30, 55 * fps // 30
    speed = {"speed": Fraction(3, 2), "silent": 2}.get(tag, 1)
    elapsed = Fraction(end - start, fps) / speed
    rate = 15 if gif else fps
    n = math.ceil(elapsed * rate)
    ids = [start + int(i * fps * speed // rate) for i in range(n)]
    if n > 1:
        ids[-1] = end - 1
    return full, ids, elapsed


def inspect_pixels(rgb, full, ids):
    if full:
        red = rgb[:, 136, 280].astype(int)
        require(np.all(red[:, 0] > 220) and np.max(red[:, 2]) < 24, "outside red")
        rgb = rgb[:, 48:144, 64:256]
    cells = rgb[:, 12:20, :, 0][:, :, np.arange(8, 160, 16)].mean(axis=1)
    require(np.all((cells < 40) | (cells > 212)), "invalid marker")
    actual = (cells > 128) @ (1 << np.arange(10))
    require(actual.tolist() == ids, "source frame identity")
    band = rgb[:, 44:60, [0, 96, 191], :]
    require(np.max(band[:, :, :, :2]) < 24 and np.min(band[:, :, :, 2]) > 228,
            "outside chroma leaked through crop")
    return rgb[0, 48, -1].tolist()


def inspect(path, tag, fps, gif):
    full, ids, elapsed = expected(tag, fps, gif)
    streams = probe(path, "-show_streams")["streams"]
    want_audio = not gif and tag not in ("silent", "no-audio")
    require(len(streams) == 1 + int(want_audio), "stream count")
    video = next(s for s in streams if s["codec_type"] == "video")
    w, h = (320, 192) if full else (192, 96)
    require((video["width"], video["height"]) == (w, h), "size")
    require(int(video["nb_frames"]) == len(ids), "frame count")
    info = {"name": path.name, "frames": len(ids), "width": w, "height": h}
    if gif:
        require(video["codec_name"] == "gif", "GIF codec")
        delays = gif_blocks(path.read_bytes())
        total = max(2, math.floor(elapsed * 100 + Fraction(1, 2)))
        points = [min((i * 100 + 7) // 15, total - 2) for i in range(len(ids))] + [total]
        require(delays == np.diff(points).tolist() and min(delays) >= 2, "GIF timing")
        info["delay_cs"] = delays
    else:
        require(video["codec_name"] == "h264" and video["profile"] == "High"
                and video["pix_fmt"] == "yuv420p" and Fraction(video["avg_frame_rate"]) == fps,
                "H264 policy")
        color = {"color_range": "tv", "color_space": "bt709",
                 "color_primaries": "bt709", "color_transfer": "bt709"}
        require(all(video.get(k) == v for k, v in color.items()), "stream color")
        frames = probe(path, "-select_streams", "v:0", "-show_frames", "-show_entries",
                       "frame=pts,color_space,color_range,color_transfer,color_primaries")["frames"]
        timebase = Fraction(video["time_base"])
        require(len(frames) == len(ids), "decoded frame count")
        for n, f in enumerate(frames):
            require(all(f.get(k) == v for k, v in color.items()), "frame color")
            require(abs(f["pts"] * timebase - Fraction(n, fps)) <= timebase, "nonmonotone PTS")
        require(abs(Fraction(video["duration"]) - Fraction(len(ids), fps)) <= timebase + Fraction(1, 1_000_000),
                "video duration")
    pixels = np.frombuffer(decode(path, "-map", "0:v:0", "-fps_mode", "passthrough",
                                  "-pix_fmt", "rgb24", "-f", "rawvideo"), np.uint8)
    require(pixels.size == len(ids) * w * h * 3, "raw decoded length")
    rgb = pixels.reshape((len(ids), h, w, 3))
    info["right_edge_rgb"] = inspect_pixels(rgb, full, ids)
    if want_audio:
        a = next(s for s in streams if s["codec_type"] == "audio")
        require(a["codec_name"] == "aac" and a["profile"] == "LC" and a["channels"] == 2
                and int(a["sample_rate"]) == 48000, "AAC profile")
        pcm = np.frombuffer(decode(path, "-map", "0:a:0", "-f", "f32le"), "<f4").reshape((-1, 2))
        info.update(pcm_frames=len(pcm), stream_audio_duration=a.get("duration"))
        require(abs(len(pcm) - 48000 * len(ids) / fps) <= 1024, "AAC padding")
        require(np.isfinite(pcm).all() and np.max(abs(pcm)) < 0.98, "invalid PCM")
        require(np.max(abs(pcm)) > 0.08, "missing tone")
        if tag != "one":
            center = pcm[len(pcm) // 10:9 * len(pcm) // 10]
            hz = np.argmax(abs(np.fft.rfft(center, axis=0)), axis=0) * 48000 / len(center)
            rms = np.sqrt(np.mean(center**2, axis=0))
            require(np.max(abs(hz - [440, 660])) < 2, "pitch")
            target = 0.4 / math.sqrt(2) * (0.5 if tag == "speed" else 1)
            require(np.max(abs(rms - target)) < 0.012, "RMS")
            info.update(pitch_hz=hz.tolist(), rms=rms.tolist())
    return info


def run(stamp):
    require(bool(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp)), "invalid run ID")
    folder = BASE / stamp
    media = folder / "media"
    report = folder / "decode.jsonl"
    records = []
    with report.open("x", encoding="utf8") as out:
        def mark(data):
            out.write(json.dumps(data, ensure_ascii=False) + "\n")
            out.flush()
        try:
            for fps in (30, 60):
                for tag in ("source", "copy", "crop", "speed", "silent", "one"):
                    for gif in ((False,) if tag in ("source", "copy") else (False, True)):
                        name = f"{tag}-{fps}." + ("gif" if gif else "mp4")
                        metrics = inspect(media / name, tag, fps, gif)
                        records.append(metrics)
                        mark(metrics)
                digests = [hashlib.sha256((media / f"{tag}-{fps}.mp4").read_bytes()).digest()
                           for tag in ("source", "copy")]
                require(digests[0] == digests[1], "lossless copy")
            name = "no-audio.mp4"
            mark(inspect(media / name, "no-audio", 30, False))
            require(len(records) == 20 and not any((media / "scratch").iterdir()), "incomplete")
            mark({"passed": 21, "exact_copies": 2})
        except Exception as ex:
            mark({"failed": name, "reason": str(ex) if isinstance(ex, AssertionError) else type(ex).__name__})
            raise
    print("independent decode passed 21 products and 2 SHA256 copy checks")


if __name__ == "__main__":
    try:
        run(sys.argv[1])
    except Exception as exc:
        print("verification failed", str(exc) if isinstance(exc, AssertionError) else type(exc).__name__)
        sys.exit(1)
