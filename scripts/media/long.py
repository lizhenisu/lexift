"""Check 600 seconds of synthetic source and the separate 2x cropped export."""
import json
from fractions import Fraction
from pathlib import Path
import re
import sys
import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "recorder"))
from verify import probe, require, stream


def pulse_times(path, count, half):
    bounds = (0.080, 0.100, 0.120) if half else (0.16, 0.20, 0.24)
    samples = 0
    crossings = [[] for _ in bounds]
    energy = np.zeros(2)
    spectral = np.zeros((24001, 2))
    blocks = 0
    for buf in stream(path, 8, 48000, "-map", "0:a:0", "-vn", "-f", "f32le"):
        stereo = np.frombuffer(buf, "<f4").reshape(-1, 2)
        require(np.isfinite(stereo).all(), "invalid PCM")
        peaks = np.max(abs(stereo), axis=1)
        for threshold, hits in zip(bounds, crossings):
            strong = np.flatnonzero(peaks > threshold)
            if len(strong):
                hit = (strong + samples)[np.r_[True, np.diff(strong) > 9600]]
                for value in hit:
                    if not hits or value - hits[-1] > 20000:
                        hits.append(int(value))
        energy += np.sum(np.square(stereo.astype(np.float64)), axis=0)
        if len(stereo) == 48000:
            spectral += abs(np.fft.rfft(stereo, axis=0))
            blocks += 1
        samples += len(stereo)
    require(abs(samples - count*800) <= 1024, "AAC coverage")
    require(all(len(c) == 300 for c in crossings), "pulse count")
    edges = np.asarray(crossings, dtype=np.float64)/48
    rms = np.sqrt(energy / samples)
    require(blocks >= 295, "spectrum coverage")
    pitch = np.argmax(spectral, axis=0)
    require(np.all(abs(pitch - (440, 660)) <= 2), "stereo pitch")
    return edges[1], np.max(abs(edges - edges[1]), axis=0) + 1/48, rms, pitch


def examine(path, edited):
    count = 17970 if edited else 36000
    width, height = (192, 96) if edited else (320, 192)
    meta = probe(path, "-show_streams")["streams"]
    require(len(meta) == 2, "two streams")
    video = next(t for t in meta if t["codec_type"] == "video")
    audio = next(t for t in meta if t["codec_type"] == "audio")
    require(video["codec_name"] == "h264" and video["profile"] == "High" and
            (video["width"],video["height"]) == (width,height) and video["color_space"] == "bt709" and
            video["color_range"] == "tv" and int(video["nb_frames"]) == count, "video policy")
    require(audio["codec_name"] == "aac" and audio["channels"] == 2 and
            int(audio["sample_rate"]) == 48000, "stereo policy")
    require(video["start_pts"] == audio["start_pts"] == 0, "clock origin")
    ticks = Fraction(video["time_base"])
    frames = probe(path, "-select_streams", "v:0", "-show_frames", "-show_entries", "frame=pts")["frames"]
    require(len(frames) == count, "frame count")
    for i,row in enumerate(frames):
        require(abs(row["pts"]*ticks - Fraction(i,60)) <= ticks, "frame clock")
    ids, pulses = [], []
    filter_chain = "scale=96:48:flags=neighbor" if edited else "crop=192:96:64:48,scale=96:48:flags=neighbor"
    for block in stream(path, 96*48*3, 48, "-map", "0:v:0", "-an", "-vf", filter_chain,
                        "-fps_mode", "passthrough", "-pix_fmt", "rgb24", "-f", "rawvideo"):
        rgb = np.frombuffer(block, np.uint8).reshape(-1,48,96,3)
        bits = rgb[:,8,4+8*np.arange(10),0]
        require(np.all((bits < 36) | (bits > 220)), "marker quality")
        ids.extend(((bits > 127) @ (1 << np.arange(10))).tolist())
        pulses.extend((rgb[:,30,18,0] > 125).tolist())
        require(np.min(rgb[:,30,95,2]) > 215 and np.max(rgb[:,30,95,0]) < 38, "right edge")
    expected = np.arange(count)
    if edited:
        expected = expected * 2 + 30
        expected[-1] = 35969
    require(np.array_equal(np.asarray(ids), expected % 1024), "source frame identity")
    rising = np.flatnonzero(np.diff(np.asarray(pulses,int)) > 0) + 1
    require(len(rising) == 300, "flash count")
    actual = np.asarray([float(frames[i]["pts"] * ticks)*1000 for i in rising])
    onset, uncertainty, rms, pitch = pulse_times(path, count, edited)
    uncertainty += float(ticks)*1000
    error = onset - actual
    peak = float(np.max(abs(error) + uncertainty))
    drift = float(abs(error[-1]-error[0]) + uncertainty[0] + uncertainty[-1])
    return dict(edited=edited,frames=count,duration_s=count/60,pairs=len(rising),peak_upper_ms=peak,
                drift_upper_ms=drift,rms=rms.tolist(),pitch=pitch.tolist(),
                first_ms=float(error[0]),last_ms=float(error[-1]))


def run(stamp):
    require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp), "run ID")
    root = Path(__file__).resolve().parents[2] / "target" / "m15" / stamp
    require((root/"native.log").read_text().splitlines()[-1] == "passed release", "native output")
    with (root / "decode.jsonl").open("x", encoding="utf8") as output:
        rows = []
        for name in ["source","edited"]:
            result = examine(root/"media"/("long-"+name+".mp4"), name == "edited")
            rows.append(result)
            output.write(json.dumps(result)+"\n")
            output.flush()
            print(result)
        gain = np.asarray(rows[1]["rms"])/rows[0]["rms"]
        require(np.all(abs(gain-0.5)<0.055), "gain")
        require(all(r["peak_upper_ms"]<=50 and r["drift_upper_ms"]<=20 for r in rows), "synchronization")
        output.write(json.dumps({"gain":gain.tolist(),"passed":2}) + "\n")


if __name__ == "__main__":
    run(sys.argv[1])
