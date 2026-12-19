"""Check decoded display and hidden coding pixels of synthetic small crops."""
from fractions import Fraction
import json
import re
import sys
import numpy as np

from verify import BASE, decode, execute, gif_blocks, probe, require


def pixels(data, frames, w, h, ids):
    image = np.frombuffer(data, np.uint8).reshape((frames, h, w, 3))
    if ids is None:
        require(np.max(image[:, :, :, :2]) <= 24 and np.min(image[:, :, :, 2]) >= 228,
                "neighboring red pixels or wrong padding")
    else:
        for frame, idx in zip(image, ids, strict=True):
            require(np.min(frame) >= 212 if idx & 1 else np.max(frame) <= 40,
                    "marker contrast or source identity")


def inspect(path, fps, width, height, ids, fast):
    gif = path.suffix == ".gif"
    tracks = probe(path, "-show_streams", "-count_frames")["streams"]
    audio = not (gif or fast)
    require(len(tracks) == 1+int(audio), "track count")
    video = next(v for v in tracks if v["codec_type"] == "video")
    rate = 15 if gif else fps
    count = (rate + int(fast))//(1+int(fast))
    require(video["width"] == width and video["height"] == height and
            int(video["nb_read_frames"]) == count, "display dimensions or frame count")
    flags = ["-map", "0:v:0", "-an", "-fps_mode", "passthrough", "-pix_fmt", "rgb24", "-f", "rawvideo"]
    pixels(decode(path, *flags), count, width, height, ids)
    if gif:
        require(video["codec_name"] == "gif" and sum(gif_blocks(path.read_bytes())) == (50 if fast else 100),
                "GIF delays")
    else:
        require(video["profile"] == "High" and video["codec_name"] == "h264"
                and video["color_space"] == "bt709" and video["color_range"] == "tv"
                and Fraction(video["avg_frame_rate"]) == fps, "H264 attributes")
        timestamps = probe(path, "-select_streams", "v:0", "-show_frames",
                           "-show_entries", "frame=pts")["frames"]
        base = Fraction(video["time_base"])
        require(len(timestamps) == count and all(abs(row["pts"]*base-Fraction(i, fps)) <= base
                                                for i, row in enumerate(timestamps)), "timestamps")
        # Deliberately disable cropping. Hidden padding still must not contain
        # the adjacent red source pixels or any neighboring marker.
        if min(width, height) <= 32:
            raw = execute(["ffmpeg", "-v", "error", "-nostdin", "-xerror", "-apply_cropping", "0",
                           "-i", str(path), *flags, "-"])
            coded_w = (max(width, 34)+15)//16*16
            coded_h = (max(height, 34)+15)//16*16
            pixels(raw, count, coded_w, coded_h, ids)
    if audio:
        track = next(v for v in tracks if v["codec_type"] == "audio")
        require(track["codec_name"] == "aac" and track["channels"] == 2 and
                int(track["sample_rate"]) == 48000, "audio profile")
        samples = np.frombuffer(decode(path, "-map", "0:a", "-f", "f32le"), "<f4").reshape((-1, 2))
        require(abs(len(samples)-48000) <= 1024 and np.isfinite(samples).all(), "audio length")
        signal = samples[4800:43200]
        pitch = np.argmax(abs(np.fft.rfft(signal, axis=0)), axis=0)*48000/len(signal)
        require(np.max(abs(pitch-[440, 660])) < 2, "audio routing")
    return dict(file=path.name, width=width, height=height, frames=count, audio=audio)


def read_tiny(path, w, h, fps, tag, gif):
    tracks = probe(path, "-show_streams", "-count_frames")["streams"]
    require(len(tracks) == 1, "standalone tiny source")
    video = tracks[0]
    first, end = (0, fps) if tag == "source" else (1, fps-1)
    stride = fps//15 if gif else 1
    ids = list(range(first, end, stride))
    ids[-1] = end-1
    require((video["width"], video["height"]) == (w, h)
            and int(video["nb_read_frames"]) == len(ids), "tiny display size")
    require(video["codec_name"] == ("gif" if gif else "h264"), "tiny codec")
    if not gif:
        require(Fraction(video["avg_frame_rate"]) == fps
                and video["profile"] == "High" and video["color_range"] == "tv"
                and video["color_space"] == "bt709", "tiny color and rate")
    raw = decode(path, "-map", "0:v:0", "-an", "-fps_mode", "passthrough",
                 "-pix_fmt", "rgb24", "-f", "rawvideo")
    pixels(raw, len(ids), w, h, ids)
    return dict(file=path.name, width=w, height=h, frames=len(ids), audio=False)


def review_input(media):
    result = []
    for fps in (30, 60):
        for w, h in ((2, 2), (16, 16), (16, 64), (64, 16), (32, 32), (34, 34), (18, 30), (62, 20), (30, 58)):
            for tag, ext in (("source", "mp4"), ("trim", "mp4"), ("trim", "gif")):
                path = media / f"{tag}-{fps}-{w}-{h}.{ext}"
                result.append(read_tiny(path, w, h, fps, tag, ext == "gif"))
    return result


def review(stamp, narrow=False):
    require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp), "fixture run")
    folder = BASE / stamp
    media = folder / "media"
    require((folder / "native.log").read_text(encoding="utf8").splitlines()[-1] == "passed release",
            "native export")
    if narrow:
        result = review_input(media)
    else:
        result = []
        for fps in (30, 60):
            for w, h in ((16, 16), (16, 64), (64, 16), (32, 32), (34, 34), (18, 30), (62, 20), (30, 58)):
                result.append(inspect(media / f"blue-{fps}-{w}-{h}.mp4", fps, w, h, None, False))
            result.append(inspect(media / f"blue-{fps}-16-16.gif", fps, 16, 16, None, False))
            for tag, speed in (("marker", 1), ("speed", 2)):
                for ext, rate in (("mp4", fps), ("gif", 15)):
                    start = 7*fps//30
                    ids = list(range(start, start+fps, speed*fps//rate))
                    ids[-1] = start+fps-1
                    result.append(inspect(media / f"{tag}-{fps}.{ext}", fps, 16, 16, ids, speed == 2))
    require(len(list(media.iterdir())) == len(result)+1 and not any((media / "scratch").iterdir()),
            "temporary file")
    summary = dict(decoded=len(result), frames=sum(row["frames"] for row in result),
                   audio_tracks=sum(row["audio"] for row in result))
    with (folder / "minimum.json").open("x", encoding="utf8") as output:
        json.dump(dict(summary=summary, products=result), output)
    print(json.dumps(summary))


if __name__ == "__main__":
    review(sys.argv[1], "--input" in sys.argv[2:])
