"""Reconcile six controller waits with the recorder and the independent decoder."""
from hashlib import file_digest
import json
from pathlib import Path
import re
import stat
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from verify import ROOT, inspect, require


def regular(file, limit):
    require(file.is_relative_to(ROOT) and ".." not in file.parts, "path")
    for sub in file.relative_to(ROOT).parents:
        info = (ROOT/sub).lstat()
        require(stat.S_ISDIR(info.st_mode) and not (info.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT),
                "directory")
    info = file.lstat()
    require(stat.S_ISREG(info.st_mode) and not (info.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT)
            and info.st_nlink == 1 and 0 < info.st_size <= limit, "file")
    return file


def intervals(lines, seconds, clip):
    require(seconds in (4, 100) and clip[2:8] == ["120","60","High","Mixed","1920","1080"], "profile")
    require(len(lines) == 6, "interval count")
    result = []
    previous = 0
    for n, line in enumerate(lines, 1):
        require(re.fullmatch(r"interval [1-6](?: [0-9]{1,10}){5}", line), "interval syntax")
        number, held, dispatch, seen, progress, active = map(int, line.split()[1:])
        require(number == n and 0 < seen <= held <= dispatch and held >= seconds*1_000_000
                and previous < progress <= active, "interval order")
        # Receipt delay belongs to the estimate. It cannot change the
        # requested wait, affect frame counts or make a failed file pass.
        age = progress-previous-seen
        later = active-progress-(dispatch-seen)
        result.append(dict(part=n, wait_extra_us=held-seconds*1_000_000, before_command_us=dispatch-held,
                           initial_offset_us=age, dispatch_and_rounding_us=later, active_us=active-previous))
        previous = active
    require(previous == int(clip[9]) and abs(previous*60-int(clip[8])*1_000_000) < 120, "duration")
    return result


def review(stamp, host, card):
    require(re.fullmatch(r"[0-9]{8}T[0-9]{6}\.[0-9]{7}Z", stamp)
            and host != card and all(re.fullmatch("[0-9A-F]{64}", h) for h in (host, card)), "identity")
    root = ROOT/stamp

    def read(name, limit=128):
        return regular(root/name, limit).read_text("utf-8")

    require(host == read("probe.sha256") and card == read("source.sha256") and
            read("dense.txt") == read("flip.txt") == "v1", "driver")
    raw = read("native.log", 65536).splitlines()
    require(raw[-1] == "passed release" and raw[0] in ("mode Segments", "mode Long"), "run")
    long = raw[0] == "mode Long"
    parts, = [line.split() for line in raw if line.startswith("clip ")]
    require(parts[:2] == ["clip", "1"] and len(parts) == 21, "clip")
    spans = intervals([line for line in raw if line.startswith("interval ")], 100 if long else 4, parts)
    path = regular(root/"clips/clip-001.mp4", 3 << 30)
    with path.open("rb") as video:
        identity = file_digest(video,"sha256").hexdigest()
    print(json.dumps(dict(intervals=spans, sha256=identity)), flush=True)
    if long:
        # The original verifier and packet_sync.py remain mandatory.
        metrics, summary, end = map(json.loads, read("decode.jsonl", 65536).splitlines())
        require(summary["clips"] == 1 and end == {"passed":1} and "synchronization" in metrics, "long decode")
        packet = json.loads(read("packet-sync.jsonl", 262144).splitlines()[-1])
        require(packet["events"] >= 294 and 0 <= packet["peak_upper_ms"] <= 50 and
                0 <= packet["drift_upper_ms"] <= 20, "packet checks")
    else:
        metrics = inspect((path, parts, False), diagnostic=True)
        with path.open("rb") as video:
            require(file_digest(video,"sha256").hexdigest() == identity, "file changed")
    require(len(metrics["active"]) == 6 and metrics["frames"] == int(parts[8])
            and metrics["moving_field"]["frames"] == int(parts[8]), "verified frames")
    total = 0
    for span, section in zip(spans, metrics["active"], strict=True):
        total += span["active_us"]
        require(abs(total*60 - section["end"]*1_000_000) <= 3_000_000, "pause clock disagreement")
    return dict(status="observed", mode="Long" if long else "Segments", frames=metrics["frames"],
                rate=metrics["rate"], sections=metrics["active"], host=host, card=card, sha256=identity)


if __name__ == "__main__":
    try:
        print(json.dumps(review(*sys.argv[1:]), allow_nan=False))
    except (OSError, IndexError, TypeError, ValueError, AssertionError, KeyError) as error:
        reason = str(error) if isinstance(error, AssertionError) and re.fullmatch("[A-Za-z ]{1,60}", str(error)) \
            else type(error).__name__
        sys.exit("interval check failed " + reason)
