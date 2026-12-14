"""Read only known, controlled rc.18 fixtures. No target files are created or extracted."""

import argparse
from hashlib import sha256
import json
from pathlib import Path
import struct
import subprocess
import sys
from zipfile import ZipFile

BASE = "93921edddc2544df453bd962f0b83ef42eb09f45"
HERE = Path(__file__).resolve().parent

# SHA256, video frame count, clock rate, video duration in seconds, audio present.
# Verify identity before handing any bytes to a decoder.
MEDIA = {
    "source.mp4": ("3375c584eac239737a5e0e51482328cc8f1d7a5599387e00197177c048fa2ae2", 60, 30, 2, True),
    "source-60.mp4": ("a0bbb22d764c69c1d6e679dc3589d73b0998b8f55cebf594c4427ee607f6db10", 120, 60, 2, False),
    "cropped.mp4": ("c60296ca7a8e9a30cdcc1efb43b9ab0217a964db3f27248f01c4987d2a2ea2cd", 36, 30, 1.2, True),
    "cropped.gif": ("5928cd79ab24cf2d78562d8df2e938bf392d53212f538872441e520447c2aaeb", 18, 15, 1.2, False),
    "one-60.mp4": ("3b4bbebfd7851a1c2386dd8ef6c30fcef2e6067b88b8d77a025c3451e608560c", 1, 60, 1/60, False),
    "one-60.gif": ("26ac45fab9ac6d6cd50e6a74f6cc4fc22494d45164da25c2872394884def95fe", 1, 15, 0.02, False),
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def run(*cmd):
    return subprocess.run(cmd, cwd=HERE, stdin=subprocess.DEVNULL, capture_output=True,
                          timeout=30, check=True).stdout


def fixture(target, relative):
    path = (target / relative).resolve()
    require(path.is_relative_to(target) and path.is_file(), "missing or redirected fixture " + relative)
    return path


def inspect_bundle(target, manifest):
    ref = BASE + ":crates/lexift-platform/src/ocr/" + manifest
    spec = json.loads(run("git", "show", ref))
    name = spec["url"].rsplit("/", 1)[1]
    path = fixture(target, "ocr-resources-v1/" + name)
    require(path.stat().st_size == spec["bytes"], name + " package size")
    with path.open("rb") as archive:
        digest = sha256()
        for block in iter(lambda: archive.read(1024 * 1024), b""):
            digest.update(block)
        require(digest.hexdigest() == spec["sha256"], name + " package digest")
        with ZipFile(archive) as bundle:
            require(sorted(bundle.namelist()) == sorted(row["name"] for row in spec["files"]),
                    name + " files")
            for row in spec["files"]:
                require(bundle.getinfo(row["name"]).file_size == row["bytes"], name + " file size")
                require(sha256(bundle.read(row["name"])).hexdigest() == row["sha256"], name + " file digest")
    return {"name": name, "files": len(spec["files"]), "installed_bytes": sum(r["bytes"] for r in spec["files"])}


def inspect_corpus(target):
    splits = {"calibration": 17, "validation": 19}
    for split, count in splits.items():
        for ordinal in range(count):
            for size in (22, 24, 34):
                name = f"ocr-auto-corpus/{split}-{ordinal}-{size}.png"
                with fixture(target, name).open("rb") as image:
                    data = image.read(24)
                require(data.startswith(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") and len(data) == 24, name + " header")
                width, height = struct.unpack(">II", data[16:])
                require(width > 0 and height > 0, name + " dimensions")
    return {key: value * 3 for key, value in splits.items()}


def inspect_media(target, name, reference):
    digest, count, rate, duration, audio = reference
    path = fixture(target, "recording-frame-crop/" + name)
    require(path.stat().st_size < 1024 * 1024, name + " size")
    content = path.read_bytes()
    require(sha256(content).hexdigest() == digest, name + " fixture changed")
    # Decode only the verified bytes. Avoid reopening a possibly replaced path.
    def read_media(*cmd):
        return subprocess.run(cmd, cwd=HERE, input=content, capture_output=True,
                              timeout=30, check=True).stdout

    info = json.loads(read_media("ffprobe", "-v", "error", "-show_entries",
                                "stream=codec_name,profile,width,height,sample_rate,channels:"
                                "frame=media_type,best_effort_timestamp_time,duration_time",
                                "-of", "json", "pipe:0"))
    streams = info["streams"]
    expected_codecs = ["gif" if name.endswith(".gif") else "h264"]
    if audio:
        expected_codecs.append("aac")
    require(sorted(s["codec_name"] for s in streams) == sorted(expected_codecs), name + " streams")
    video = next(s for s in streams if s["codec_name"] != "aac")
    if video["codec_name"] == "h264":
        require(video["profile"] == "High", name + " profile")
    if audio:
        sound = next(s for s in streams if s["codec_name"] == "aac")
        require((sound["profile"], sound["sample_rate"], sound["channels"]) == ("LC", "48000", 2),
                name + " audio format")
        read_media("ffmpeg", "-v", "error", "-xerror", "-i", "pipe:0", "-map", "0:a:0", "-f", "null", "-")
    width, height = (160, 120) if name.startswith("source") else (80, 64)
    require((video["width"], video["height"]) == (width, height), name + " geometry")
    frames = [frame for frame in info["frames"] if frame["media_type"] == "video"]
    require(len(frames) == count, name + " frame count")
    end = 0.0
    for i, frame in enumerate(frames):
        pts = float(frame["best_effort_timestamp_time"])
        delay = float(frame["duration_time"])
        require(abs(pts - end) < 0.0002 and abs(pts - i/rate) < 0.0051 and delay > 0, name + " timing")
        end = pts + delay
    require(abs(end - duration) < 0.0002, name + " duration")

    raw = read_media("ffmpeg", "-v", "error", "-xerror", "-i", "pipe:0", "-an", "-pix_fmt", "rgb24",
                     "-fps_mode", "passthrough", "-f", "rawvideo", "pipe:1")
    require(len(raw) == count * width * height * 3, name + " decoded frame size")
    result = {"fixture": name, "frames": count, "duration": end}
    if width == 80:
        def pixel(frame, x):
            start = ((height * frame + height // 2) * width + x) * 3
            return raw[start:start + 3]

        for i in range(count):
            for x, channel in ((20, 1), (60, 2)):
                values = pixel(i, x)
                require(all(value > 220 if c == channel else value < 40 for c, value in enumerate(values)),
                        name + " interior color")
        # The historical GIF edge differs from MP4. Report it, never require a new build to copy it.
        result["first_frame_right_edge_rgb"] = list(pixel(0, width - 1))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("legacy", type=Path, help="Local legacy worktree with the original target fixtures")
    args = parser.parse_args()
    root = args.legacy.resolve()
    target = (root / "target").resolve()
    require(target.is_relative_to(root) and target.is_dir(), "missing or redirected legacy target")
    report = {
        "commit_for_ocr_manifests": BASE,
        "ocr_archives": [inspect_bundle(target, m) for m in ("assets.json", "korean-assets.json")],
        "ocr_png_headers": inspect_corpus(target),
        "legacy_crop_samples": [inspect_media(target, key, reference) for key, reference in MEDIA.items()],
    }
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, subprocess.SubprocessError) as error:
        # Neither full paths nor arbitrary output from an external process belong in this report.
        print(str(error) if type(error) is ValueError else type(error).__name__, file=sys.stderr)
        sys.exit(1)
