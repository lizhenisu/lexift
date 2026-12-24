"""Pair real controlled editor and pin copies without relying on their file formats."""
from hashlib import sha256
import argparse
import json
from pathlib import Path
import re
import stat
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from archive import BASE, COMMIT, ROOT, require
from image_output import SOURCE, SAMPLES, associated, verify

TARGET = ROOT / "target"
PNG_LIMIT = 2_000_000


def trusted(path, limit=128_000):
    require(path.is_relative_to(TARGET) and path.resolve(strict=True) == path, "path")
    node = path.lstat()
    require(stat.S_ISREG(node.st_mode) and node.st_nlink == 1 and 0 < node.st_size <= limit, "file")
    for p in (path, *path.parents):
        if p == ROOT:
            break
        require(not p.lstat().st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT, "reparse")
    with path.open("rb") as f:
        data = f.read(limit + 1)
    require(len(data) == node.st_size, "inconsistent length")
    return data


def parse(folder, name):
    data = trusted(folder / name)
    if name.endswith(".jsonl"):
        return [json.loads(line) for line in data.splitlines()]
    return json.loads(data)


def digest(data):
    return sha256(data).hexdigest()


def next_pixels(png):
    # Check the entire structure with the independent PNG oracle first.
    SAMPLES.transform("source")
    require(SAMPLES.PNG.decode(png) == digest(SOURCE), "changed Next pixels")
    run = subprocess.run(
        ["ffmpeg", "-nostdin", "-v", "error", "-xerror", "-threads", "1",
         "-f", "image2pipe", "-c:v", "png", "-i", "pipe:0", "-map", "0:v:0",
         "-frames:v", "1", "-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"],
        input=png, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=10,
        creationflags=subprocess.CREATE_NO_WINDOW)
    require(run.returncode == 0 and not run.stderr and run.stdout == SOURCE, "independent decode")
    return associated(run.stdout)


def one(rows, match):
    matches = [row for row in rows if match(row)]
    require(len(matches) == 1, "event multiplicity")
    return matches[0]


def compare(old_stamp, new_stamp, old_sha, new_sha):
    for stamp in old_stamp, new_stamp:
        require(re.fullmatch(r"[0-9]{8}T[0-9]{6}[.][0-9]{7}Z", stamp), "timestamp")
    for value in old_sha, new_sha:
        require(re.fullmatch(r"[0-9A-Fa-f]{64}", value), "host digest")
    old, new = BASE / "images" / old_stamp, TARGET / "m12/ui" / new_stamp
    origin, updated = [parse(p, "session.json") for p in (old, new)]
    require(origin["revision"] == COMMIT and origin["legacy_sha256"].lower() == old_sha.lower()
            and origin["installed"] is False and origin["real_clipboard"] is False
            and origin["real_capture"] is False, "old session")
    require(updated["release_sha256"].lower() == new_sha.lower() and updated["synthetic"] is True
            and updated["clipboard"] is False, "new session")
    require(origin["languages"] == updated["languages"] == ["en", "zh"]
            and origin["dpis"] == updated["dpis"] == [96, 120] and origin["cases"] == ["pin", "editor"]
            and updated["cases"] == ["sourcePin", "sourceEditor"], "cases")
    require(parse(old, "result.json") == dict(status="passed", completed=8)
            and parse(new, "result.json") == dict(status="passed", profiles=8, clipboard=False), "results")
    events, checks, profiles = parse(old, "events.jsonl"), parse(new, "checks.jsonl"), parse(new, "profiles.jsonl")
    require(len(profiles) == 8 and len({p["id"] for p in profiles}) == 8, "profiles")
    receipts, seen = [], set()
    for lang in updated["languages"]:
        for dpi in updated["dpis"]:
            for mode in origin["cases"]:
                name = f"{lang}-{dpi}-{mode}"
                peer = f"{lang}-{dpi}-source{mode.title()}"
                group = [e for e in events if e["order"] == name]
                def event(key):
                    return one(group, lambda row: row["action"] == key)["checks"]
                request = event("source")
                require(request["id"] not in seen and request["target"] == mode
                        and request["lang"] == lang and request["dpi"] == dpi, "input")
                seen.add(request["id"])
                require(event("image-retirement") == dict(released=True, clip_access=False, legacy_exited=True),
                        "legacy late output")
                require(event(mode)["dpi"] == dpi and event("raster")["green"] >= 40300, "old window")
                if mode == "pin":
                    require(event("menu") == dict(excluded=17, observed_by_input=True), "menu")
                else:
                    require(event("toolbar")["dpi"] == dpi, "toolbar")
                result = verify(request["id"], "copy")
                require(result["pixels"] == 96000 and event("copied")["rgba"] == result["premultiplied_sha256"],
                        "changed receipt")
                rgba = trusted(BASE / "runs" / request["id"] / "pixels/00-copy-400-240.rgba", 384000)
                require(len(rgba) == 384000 and digest(rgba) == result["premultiplied_sha256"],
                        "legacy comparison source changed")
                token = profiles[len(receipts)]
                prefix = f"p{lang}{dpi}"
                require(token["name"] == prefix and re.fullmatch(prefix + r"-[0-9a-f]{32}", token["id"]),
                        "Next profile")
                rows = [row for row in checks if row.get("test", "").startswith(peer + "/")]
                ready = one(rows, lambda row: row.get("test") == peer + "/source" and "pinned" in row)
                require(ready["profile"] == token["id"] and ready["dpi"] == dpi
                        and ready["pinned"] is (mode == "pin")
                        and ready["source_focused"] is (mode == "pin"), "Next active window")
                if mode == "pin":
                    border = 8 if dpi == 96 else 10
                    require((event(mode)["width"], event(mode)["height"]) == (400+2*border, 240+2*border)
                            and abs(ready["width"]-400) <= 1 and abs(ready["height"]-240) <= 1,
                            "pin client area")
                retired = one(rows, lambda row: row.get("destroyed") is True)
                require(type(retired["pending_at_hide"]) is bool
                        and type(retired["retired_after_hide_ms"]) in (int,float)
                        and 0 <= retired["retired_after_hide_ms"] <= 2400, "window retirement")
                require(one(rows, lambda row: row.get("closed") is True)["test"] == peer + "/shutdown", "close")
                for label in ("fixture", "copied"):
                    item = one(rows, lambda row: row.get("file") == label)
                    require(item["full_rgba"] == digest(SOURCE) and item["operation"] == "source", "Next receipt")
                folder = TARGET / "m3/profiles" / token["id"]
                require(next_pixels(trusted(folder / "fixture.png", PNG_LIMIT)) == rgba, "initial source")
                png = trusted(folder / "copied.png", PNG_LIMIT)
                require(next_pixels(png) == rgba, "cross-version result")
                receipts.append(dict(case=name, pixels=len(rgba)//4, legacy_associated=digest(rgba),
                                     legacy_window=[event(mode)["width"], event(mode)["height"]],
                                     next_window=[ready["width"], ready["height"]],
                                     next_png=digest(png), next_straight=digest(SOURCE)))
    return dict(old=old_stamp, next=new_stamp, legacy_sha256=old_sha, next_sha256=new_sha,
                pairs=receipts, matched_pixels=sum(r["pixels"] for r in receipts))


if __name__ == "__main__":
    args = argparse.ArgumentParser()
    for name in "old", "new", "legacy_sha256", "next_sha256":
        args.add_argument(name)
    options = args.parse_args()
    try:
        report = compare(options.old, options.new, options.legacy_sha256, options.next_sha256)
        print(json.dumps(report, separators=(",", ":")))
    except (OSError, ValueError, RuntimeError, TypeError, KeyError, IndexError, subprocess.SubprocessError):
        sys.exit("Controlled image results rejected")
