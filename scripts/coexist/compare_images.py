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
from image_output import SOURCE, SAMPLES, associated, raster, verify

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


def next_pixels(png, operation="source"):
    # Check the entire structure with the independent PNG oracle first.
    _, _, expected = raster(operation)
    SAMPLES.transform(operation)
    require(SAMPLES.PNG.decode(png) == digest(expected), "changed Next pixels")
    run = subprocess.run(
        ["ffmpeg", "-nostdin", "-v", "error", "-xerror", "-threads", "1",
         "-f", "image2pipe", "-c:v", "png", "-i", "pipe:0", "-map", "0:v:0",
         "-frames:v", "1", "-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"],
        input=png, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=10,
        creationflags=subprocess.CREATE_NO_WINDOW)
    require(run.returncode == 0 and not run.stderr and run.stdout == expected, "independent decode")
    return associated(run.stdout)


def one(rows, match):
    matches = [row for row in rows if match(row)]
    require(len(matches) == 1, "event multiplicity")
    return matches[0]


def check_rotation(group, rows, peer, dpi):
    def entries(key):
        return [e["checks"] for e in group if e["action"] == key]
    require(entries("menu") == [dict(choice=c, excluded=17, observed_by_input=True)
                                for c in ("half", "right", "copy")], "rotation menu order")
    colors = entries("raster")
    require(len(colors) == 3 and colors[0]["green"] >= 40300 and
            all(c["blue"] >= 9500 and c["green"] >= 9650 and c["orange"] >= 875
                for c in colors[1:]), "scaled window")
    border = 8 if dpi == 96 else 10
    sizes = [("half", 200, 120), ("right", 120, 200)]
    require(entries("bounds") == [dict(action=name, w=w+2*border, h=h+2*border, border=border)
                                   for name, w, h in sizes], "rotation bounds")
    for name, w, h in sizes:
        frame, = entries(name)
        require(frame["width"] == w+2*border and frame["height"] == h+2*border and
                frame["dpi"] == dpi and frame["focus"] == "source", "transformed window")
        step = one(rows, lambda row: row.get("test") == peer + "/" + name and "passive" in row)
        require(step["dpi"] == dpi and step["passive"] is True and step["source_focused"] is True
                and abs(step["width"]-w) <= 1 and abs(step["height"]-h) <= 1, "Next transformed window")


def compare(old_stamp, new_stamp, old_sha, new_sha, *, rotate=False):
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
    cases = ["rotate"] if rotate else ["pin", "editor"]
    other = ["turnPin"] if rotate else ["sourcePin", "sourceEditor"]
    count = len(cases) * 4
    operation = "rotate" if rotate else "source"
    width, height, expected = raster(operation)
    require(origin["languages"] == updated["languages"] == ["en", "zh"]
            and origin["dpis"] == updated["dpis"] == [96, 120] and origin["cases"] == cases
            and updated["cases"] == other, "cases")
    require(parse(old, "result.json") == dict(status="passed", completed=count)
            and parse(new, "result.json") == dict(status="passed", profiles=count, clipboard=False), "results")
    events, checks, profiles = parse(old, "events.jsonl"), parse(new, "checks.jsonl"), parse(new, "profiles.jsonl")
    require(len(profiles) == count and len({p["id"] for p in profiles}) == count, "profiles")
    receipts, seen = [], set()
    for lang in updated["languages"]:
        for dpi in updated["dpis"]:
            for mode, suite in zip(cases, other, strict=True):
                original = "pin" if rotate else mode
                name = f"{lang}-{dpi}-{mode}"
                peer = f"{lang}-{dpi}-{suite}"
                group = [e for e in events if e["order"] == name]
                def event(key):
                    return one(group, lambda row: row["action"] == key)["checks"]
                request = event("source")
                require(request["id"] not in seen and request["target"] == mode
                        and request["lang"] == lang and request["dpi"] == dpi, "input")
                seen.add(request["id"])
                require(event("image-retirement") == dict(released=True, clip_access=False, legacy_exited=True),
                        "legacy late output")
                require(event(original)["dpi"] == dpi, "old window")
                if not rotate:
                    require(event("raster")["green"] >= 40300, "old window")
                    if mode == "pin":
                        require(event("menu") == dict(excluded=17, observed_by_input=True), "menu")
                    else:
                        require(event("toolbar")["dpi"] == dpi, "toolbar")
                result = verify(request["id"], "copy", operation)
                require(result["pixels"] == 96000 and event("copied")["rgba"] == result["premultiplied_sha256"],
                        "changed receipt")
                rgba = trusted(BASE / "runs" / request["id"] / f"pixels/00-copy-{width}-{height}.rgba", 384000)
                require(len(rgba) == 384000 and digest(rgba) == result["premultiplied_sha256"],
                        "legacy comparison source changed")
                token = profiles[len(receipts)]
                prefix = f"p{lang}{dpi}"
                require(token["name"] == prefix and re.fullmatch(prefix + r"-[0-9a-f]{32}", token["id"]),
                        "Next profile")
                rows = [row for row in checks if row.get("test", "").startswith(peer + "/")]
                if rotate:
                    check_rotation(group, rows, peer, dpi)
                ready = one(rows, lambda row: row.get("test") == peer + "/source" and "pinned" in row)
                require(ready["profile"] == token["id"] and ready["dpi"] == dpi
                        and ready["pinned"] is (original == "pin")
                        and ready["source_focused"] is (original == "pin"), "Next active window")
                if original == "pin":
                    border = 8 if dpi == 96 else 10
                    require((event(original)["width"], event(original)["height"]) == (400+2*border, 240+2*border)
                            and abs(ready["width"]-400) <= 1 and abs(ready["height"]-240) <= 1,
                            "pin client area")
                retired = one(rows, lambda row: row.get("destroyed") is True)
                require(type(retired["pending_at_hide"]) is bool
                        and type(retired["retired_after_hide_ms"]) in (int,float)
                        and 0 <= retired["retired_after_hide_ms"] <= 2400, "window retirement")
                require(one(rows, lambda row: row.get("closed") is True)["test"] == peer + "/shutdown", "close")
                for label in ("fixture", "copied"):
                    item = one(rows, lambda row: row.get("file") == label)
                    op, raw = (operation, expected) if label == "copied" else ("source", SOURCE)
                    require(item["full_rgba"] == digest(raw) and item["operation"] == op, "Next receipt")
                folder = TARGET / "m3/profiles" / token["id"]
                require(next_pixels(trusted(folder / "fixture.png", PNG_LIMIT)) == associated(SOURCE), "initial source")
                png = trusted(folder / "copied.png", PNG_LIMIT)
                require(next_pixels(png, operation) == rgba, "cross-version result")
                receipts.append(dict(case=name, pixels=len(rgba)//4, legacy_associated=digest(rgba),
                                     legacy_window=[event(original)["width"], event(original)["height"]],
                                     next_window=[ready["width"], ready["height"]],
                                     next_png=digest(png), next_straight=digest(expected)))
    return dict(old=old_stamp, next=new_stamp, legacy_sha256=old_sha, next_sha256=new_sha,
                pairs=receipts, matched_pixels=sum(r["pixels"] for r in receipts))


if __name__ == "__main__":
    args = argparse.ArgumentParser()
    for name in "old", "new", "legacy_sha256", "next_sha256":
        args.add_argument(name)
    args.add_argument("--rotate", action="store_true")
    options = args.parse_args()
    try:
        report = compare(options.old, options.new, options.legacy_sha256, options.next_sha256, rotate=options.rotate)
        print(json.dumps(report, separators=(",", ":")))
    except (OSError, ValueError, RuntimeError, TypeError, KeyError, IndexError, subprocess.SubprocessError):
        sys.exit("Controlled image results rejected")
