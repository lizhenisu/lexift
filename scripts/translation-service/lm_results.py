"""Validate the sanitized LM Studio measurements, without loading a model."""
from collections import Counter
import json
from pathlib import Path
import sys

ROUTES = ("native", "chat", "responses")
SOURCES = (
    "打开设置。",
    "Copy the text.",
    "Save 12 files in 30 seconds.",
    "版本 2.5.0 已发布。",
    "打开文件。\n保存图片。",
    "Are you ready?",
    "Restart the HTTP server on port 8080.",
    "总计 24 页。\n\n已打印 12 页。",
)
CHECKS = ("terms", "digit_order", "numbers", "layout", "line_count", "punctuation", "script")


def require(value):
    if not value:
        raise ValueError("invalid local service evidence")


def unique(pairs):
    require(len(dict(pairs)) == len(pairs))
    return dict(pairs)


def check_score(score, index):
    require(isinstance(score, dict) and set(score) == set(CHECKS) | {"source_chars", "output_chars", "units"})
    require(type(score["source_chars"]) is int and score["source_chars"] == len(SOURCES[index]))
    require(type(score["output_chars"]) is int and 0 < score["output_chars"] <= 8*1024*1024)
    require(all(type(score[check]) is bool for check in CHECKS))
    require(type(score["units"]) is bool if index == 2 else score["units"] is None)


def check(rows):
    require(len(rows) == 60)
    stats = []
    for part, route in enumerate(ROUTES):
        cases = rows[part*20:part*20+20]
        require(all(row["route"] == route for row in cases))
        require(cases[0] == {"kind": "selected", "route": route, "checked": True}
                and cases[0]["checked"] is True)
        require(cases[-1] == {"kind": "complete", "route": route})
        require(cases[-3] == {"kind": "cancel", "route": route, "interrupted": True}
                and cases[-3]["interrupted"] is True)
        require(set(cases[-2]) == {"kind", "route", "scores"} and cases[-2]["kind"] == "recovery")
        check_score(cases[-2]["scores"], 1)
        for stream in False, True:
            totals = Counter()
            times = []
            for i in range(len(SOURCES)):
                row = cases[1+8*int(stream)+i]
                require(set(row) == {"kind", "route", "index", "stream", "ms", "increments", "delivery", "scores"})
                require(row["kind"] == "sample" and row["stream"] is stream and
                        type(row["index"]) is int and row["index"] == i)
                require(row["delivery"] is True and type(row["ms"]) is int and 0 <= row["ms"] <= 130000)
                require(type(row["increments"]) is int and 0 <= row["increments"] <= 8*1024*1024
                        and (row["increments"] > 0) == stream)
                check_score(row["scores"], i)
                totals.update({key: int(row["scores"][key]) for key in CHECKS})
                if i == 2:
                    totals["units"] = int(row["scores"]["units"])
                times.append(row["ms"])
            stats.append(dict(route=route, stream=stream, samples=8, max_ms=max(times),
                              median_ms=(sorted(times)[3]+sorted(times)[4])/2, **totals))
    return stats


def read(path):
    metadata = path.lstat()
    require(path.is_file() and not path.is_symlink() and metadata.st_nlink == 1
            and not getattr(metadata, "st_file_attributes", 0) & 1024 and 0 < metadata.st_size <= 128*1024)
    raw = path.read_bytes()
    require(raw.endswith(b"\n") and len(raw) == metadata.st_size)
    return check([json.loads(line, object_pairs_hook=unique) for line in raw.splitlines()])


if __name__ == "__main__":
    try:
        require(len(sys.argv) == 2)
        print(json.dumps(read(Path(sys.argv[1])), separators=(",", ":"), allow_nan=False))
    except (KeyError, TypeError, ValueError, OSError, IndexError, RecursionError):
        sys.exit("Invalid local service evidence")
