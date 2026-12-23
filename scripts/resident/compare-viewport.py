"""Compare isolated command-panel runs across renderer changes. Reads no app storage."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
from PIL import Image, ImageChops

TARGET = Path(__file__).resolve().parents[2] / "target"
HEIGHTS = {"all": 800, "one": 176, "none": 196, "restore": 800, "partial": 280, "again": 800}
PAIRS = {(language, theme) for language in ("en", "zh") for theme in ("dark", "light")}


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def location(arg):
    folder = Path(arg).resolve(strict=True)
    require(folder.is_relative_to(TARGET) and folder.parent.name == "preferences" and
            folder.parent.parent.name == "target" and
            re.fullmatch(r"[0-9]{8}T[0-9]{6}\.[0-9]{7}Z", folder.name), "expected an isolated run")
    require(not (folder/"failure.json").exists(), "failed run")
    return folder


def source(folder, name):
    path = folder/name
    require(path.is_file() and path.resolve(strict=True).parent == folder and
            0 < path.stat().st_size <= 4_000_000, "unexpected input")
    return path


def load_group(paths, host):
    captures = {}
    require(re.fullmatch("[A-F0-9]{64}", host), "invalid host SHA256")
    for arg in paths:
        folder = location(arg)
        def read(name):
            return source(folder, name).read_text(encoding="utf-8-sig")
        session = json.loads(read("session.json"))
        require(session.get("isolated") is True and session["case"] == "adapter" and
                session["release_sha256"] == host, "wrong application")
        require(json.loads(read("result.json")) == {"status": "passed", "case": "adapter", "released": True},
                "incomplete release")
        data = [json.loads(row) for row in read("frames.jsonl").splitlines()]
        require(len(data) == 12, "incomplete series")
        pair = data[0]["language"], data[0]["theme"]
        require(pair in PAIRS and pair not in captures, "repeated or unknown theme")
        captures[pair] = {}
        for i, frame in enumerate(data):
            dpi = frame["dpi"]
            name = frame["frame"]
            scale = dpi / 96
            key = dpi, name
            require(dpi in (96, 120) and name == list(HEIGHTS)[i%6] and key not in captures[pair] and
                    pair == (frame["language"], frame["theme"]), "unexpected frame")
            require(frame["width"] == 568*scale and frame["height"] == HEIGHTS[name]*scale,
                    "physical size mismatch")
            require(len(frame["field"]) == 4 and all(type(v) is int for v in frame["field"]),
                    "missing entry geometry")
            captures[pair][key] = frame, source(folder, f"{dpi}-{name}.png")
    require(set(captures) == PAIRS, "bilingual appearance matrix incomplete")
    return captures


def compare(before, after):
    frames, pixels, diffs = 0, 0, []
    digest = sha256()
    for pair in sorted(PAIRS):
        for key in sorted(before[pair]):
            row, path = before[pair][key]
            other, reference = after[pair][key]
            require(row == other, "control bounds or metadata changed")
            size = row["width"], row["height"]
            with Image.open(path) as left, Image.open(reference) as right:
                require(left.format == right.format == "PNG" and left.size == right.size == size,
                        "unexpected image")
                first, second = left.convert("RGB"), right.convert("RGB")
                require(len(first.getcolors(32) or []) == 0, "insufficient rendered detail")
                diff = ImageChops.difference(first, second)
                bounds = diff.getbbox()
                if bounds:
                    changed = sum(c != (0, 0, 0) for c in diff.crop(bounds).getdata())
                    diffs.append(dict(pair=pair, frame=key, bounds=bounds, pixels=changed))
                digest.update(second.tobytes())
                frames += 1
                pixels += first.width*first.height
    print(json.dumps(dict(frames=frames, pixels=pixels, rgb_sha256=digest.hexdigest().upper(), differences=diffs)))
    return not diffs


if __name__ == "__main__":
    cli = argparse.ArgumentParser()
    for name in ("before", "after"):
        cli.add_argument("--" + name, required=True, nargs=5, metavar=("SHA256", "A", "B", "C", "D"))
    args = cli.parse_args()
    versions = [load_group(items[1:], items[0]) for items in (args.before, args.after)]
    require(args.before[0] != args.after[0], "two distinct builds required")
    raise SystemExit(0 if compare(*versions) else 1)
