"""Re-read every owned movie, derive motion from its pixels, never from counters."""
from datetime import datetime, timezone
from fractions import Fraction
import hashlib
import json
import math
import os
from pathlib import Path
import sys
import time

import numpy as np

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent)]
from prepare import checked, digest, entry, identifier, require
from measure import layout, load, locked, order
from compare import LIMITS_US, gates, split
from verify import FINAL, PAUSED, changing, check_colors, p95, probe, stream

COLOR = dict(color_range="tv", color_space="bt709", color_primaries="bt709", color_transfer="bt709")
DURATIONS = ("prepare_us", "started_notice_us", "finished_notice_us", "submitted_us", "encoded_us",
             "sealed_us", "finalize_us")
STAGES = ("read_p95_ms", "delivery_p95_ms", "conversion_p95_ms", "submit_p95_ms")


def cases(mode):
    order(mode)
    result = [(dpi, fps, quality, True) for dpi in (96,120) for fps in (30,60)
              for quality in ("Standard","High") for _ in range(10 if mode == "Matrix" else 1)]
    return result + [(96,30,"High",False), (120,60,"High",False)]


def validate(rows, mode):
    expected = cases(mode)
    require(len(rows) == len(expected), "incomplete rounds")
    for i, (row, spec) in enumerate(zip(rows, expected, strict=True), 1):
        dpi, fps, quality, moving = spec
        fields = {"clip","dpi","fps","quality","moving","frames","duration_us","target_bps",
                  "source_frames","updates","audio_samples", *DURATIONS, *STAGES}
        require(set(row) == fields and all(type(row[k]) is int and row[k] > 0
                for k in fields - {"quality", "moving", "audio_samples", *STAGES}), "counter fields")
        require((row["clip"],row["dpi"],row["fps"],row["quality"]) == (i,dpi,fps,quality)
                and row["moving"] is moving and type(row["audio_samples"]) is int
                and row["audio_samples"] == 0, "unpaired rows")
        target = (8_000_000 if quality == "Standard" else 12_000_000) * 640 * 360 * fps // (1920*1080*30)
        require(row["target_bps"] == target and fps*2 <= row["frames"] <= fps*4 and
                abs(row["duration_us"]/1e6 - row["frames"]/fps) < 2e-6, "cadence")
        require(row["submitted_us"] <= row["encoded_us"] and
                row["sealed_us"] <= row["finished_notice_us"] and
                all(type(row[k]) in (float,int) and math.isfinite(row[k]) and row[k]>=0
                    for k in STAGES), "timing")
    return rows


def metadata(tracks, decoded, row):
    count, fps = row["frames"], row["fps"]
    require(len(tracks) == 1, "unexpected stream")
    video = tracks[0]
    fixed = dict(codec_type="video", codec_name="h264", profile="High", pix_fmt="yuv420p",
                 width=640, height=360, **COLOR)
    require(all(video.get(k) == v for k, v in fixed.items()), "video format")
    tick = Fraction(video["time_base"])
    require(0 < tick < Fraction(1,fps) and Fraction(video["avg_frame_rate"]) == fps and
            int(video["nb_frames"]) == count and len(decoded) == count and
            abs(Fraction(video["duration"])-Fraction(count,fps)) <= tick + Fraction(1,10**6),
            "video duration")
    for index, frame in enumerate(decoded):
        require(abs(frame["pts"] * tick - Fraction(index, fps)) <= tick and
                all(frame.get(k) == v for k, v in COLOR.items()), "decoded timing or color")
    return int(video["bit_rate"])


def pixels(rgb):
    require(rgb.shape[1:] == (45,155,3), "raster dimensions")
    # Under Surface.cs the top bar is 18 grayscale bits in little-endian
    # order. Sample the center of each box, then all four solid palette patches.
    markers = rgb[:,6,np.arange(6,150,8)].astype(np.int16)
    bits = markers[:,:,0] > 127
    require(np.all((markers.max(axis=2) < 40) | (markers.min(axis=2) > 214)), "ambiguous ID")
    values = bits @ (1 << np.arange(18))
    palette = rgb[:,27,[53,86,117,140]].astype(np.int16)
    check_colors(palette)
    actual = np.concatenate([markers,palette],axis=1)
    reference = np.empty_like(actual)
    reference[:,:18] = bits[:,:,None]*255
    reference[:,18:] = [[255,0,0],[0,255,0],[0,0,255],[51,85,170]]
    # Per-frame error at controlled patch centers. Not a full-image metric.
    return values, np.abs(actual-reference).mean(axis=(1,2))


def quality(ids, row):
    count, fps = row["frames"], row["fps"]
    require(len(ids) == count and ids[-1] == FINAL and not np.any(ids == PAUSED), "missing tail")
    require(not np.any(ids[:-3] == FINAL) and
            np.all(ids[np.flatnonzero(ids == FINAL)[0]:] == FINAL), "early or stale tail")
    live = ids[ids != FINAL]
    if row["moving"]:
        rate = changing(ids,count,fps)
        require(row["updates"]*fps >= (27 if fps == 30 else 54)*count, "submission rate")
        return float(rate)
    require(len(live) >= count-3 and np.all(live == 12345), "static corruption")
    return 0.0


def decode(path, expected, row):
    with locked(path) as file:
        require(0 < os.fstat(file.fileno()).st_size <= 32*1024*1024 and
                hashlib.file_digest(file,"sha256").hexdigest() == expected, "movie inventory")
        file.seek(0)
        require(file.read(12)[4:8] == b"ftyp", "container")
        started = time.monotonic()
        tracks = probe(file,"-show_streams")["streams"]
        frames = probe(file,"-select_streams","v:0","-show_frames","-show_entries",
                       "frame=pts,color_space,color_range,color_transfer,color_primaries")["frames"]
        bps = metadata(tracks, frames, row)
        study = time.monotonic()
        ids, errors = [], []
        for data in stream(file,155*45*3,24,"-map","0:v:0","-an",
                           "-vf","crop=620:180:0:0,scale=155:45:flags=neighbor",
                           "-fps_mode","passthrough","-pix_fmt","rgb24","-f","rawvideo"):
            values, residuals = pixels(np.frombuffer(data,np.uint8).reshape(-1,45,155,3))
            ids.extend(values.tolist())
            errors.extend(residuals.tolist())
            require(len(ids) <= row["frames"], "too many frames")
        elapsed = time.monotonic()-study
        rate = quality(np.asarray(ids), row)
        return {**row,"actual_bps":bps,"rate":rate,"decode_s":elapsed,"probe_s":study-started,
                "patch_mae":sum(errors)/len(errors),"patch_mae_p95":p95(errors),
                "prepare_plus_encoded_us":row["prepare_us"]+row["encoded_us"],
                "movie_sha256":expected}


def assess(mode, rounds):
    require(len(rounds) == len(order(mode)), "round count")
    by_backend = {"next":[], "rc18":[]}
    seen = set()
    for label, rows in zip(order(mode), rounds, strict=True):
        samples = [r for r in rows if r["moving"]]
        require(len(samples)==len(cases(mode))-2, "sample count")
        for row in samples:
            key = tuple(row[k] for k in ("clip", *DURATIONS))
            require(key not in seen, "replayed timing")
            seen.add(key)
        by_backend[label].extend(samples)
    previous, current = by_backend["rc18"], by_backend["next"]
    full = mode == "Matrix"
    gate = gates(current, LIMITS_US, previous, full=full)
    reference = gates(previous, LIMITS_US, full=full)

    def summary(data):
        return {**{k:p95([row[k] for row in data]) for k in
                   (*DURATIONS,*STAGES,"prepare_plus_encoded_us","decode_s","patch_mae","actual_bps")},
                "min_hz":min(row["rate"] for row in data), "count":len(data)}

    statistics = {label:{key:summary(group) for key,group in {"overall":rows, **split(rows)}.items()}
                  for label, rows in by_backend.items()}
    return dict(scope="backend silent controlled HWND only", schema=1, gates=gate,
                rc18_absolute=reference, diagnostic_p95=statistics)


def review(build, run):
    root, receipt = layout(build, before_capture=False)
    home = checked(root / "runs" / identifier(run), folder=True)
    plan, captured = (load(home / name) for name in ("plan.json","captured.json"))
    mode = plan["mode"]
    sequence = order(mode)
    require(plan == dict(schema=1, build=build, mode=mode, order=sequence, receipt=digest(root / "build.json"))
            and captured["plan"] == digest(home / "plan.json") and len(captured["rounds"]) == len(sequence),
            "capture identity")
    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S.%fZ")
    print("review", stamp, flush=True)
    output = checked(home / f"decoded-{stamp}.jsonl", fresh=True)
    failures, rounds = [], []
    with output.open("x",encoding="utf-8") as result:
        for index, (arm,backend) in enumerate(zip(captured["rounds"],sequence,strict=True)):
            folder = checked(home / str(index),folder=True)
            log = home / f"native-{index}.jsonl"
            require(arm["backend"] == backend and arm["log"] == digest(log)
                    and 0 < log.stat().st_size < 1024*1024, "native identity")
            records = log.read_text("utf-8").splitlines()
            require(records[0] == f"ready {backend} {mode} {index}" and records[-1] == "retired",
                    "native completion")
            rows = validate([json.loads(line) for line in records[1:-1]], mode)
            require(len(arm["clips"]) == len(rows) and
                    {p.name for p in folder.iterdir()} == {"scratch",f"arm-{mode}"} |
                    {f"clip-{i:03}.mp4" for i in range(1,len(rows)+1)} and
                    checked(folder / f"arm-{mode}").stat().st_size == 0 and
                    not any(checked(folder / "scratch",folder=True).iterdir()), "scope")
            data = []
            for row, expected in zip(rows, arm["clips"], strict=True):
                identity = dict(index=index, backend=backend, clip=row["clip"])
                try:
                    record = decode(folder / f"clip-{row['clip']:03}.mp4", expected, row)
                    data.append(record)
                except Exception as error:
                    stage = str(error) if isinstance(error,(AssertionError, ValueError)) else type(error).__name__
                    if not stage.isascii() or not stage.replace(" ","").isalnum() or len(stage)>55:
                        stage = "validation"
                    record = dict(**identity, failed=stage)
                    failures.append(record)
                print(json.dumps({**identity,**record}, allow_nan=False),file=result,flush=True)
            rounds.append(data)
            print("reviewed", index, backend, len(data), flush=True)
    analysis = {p.name:digest(p) for p in [HERE/"review.py", HERE.parent/"verify.py", HERE.parent/"compare.py"]}
    report = dict(build=build, session=run, executable=receipt["executable"], old=receipt["old"], mode=mode,
                  captured=digest(home/"captured.json"), decoded=digest(output), failures=failures, analysis=analysis)
    if not failures:
        report.update(assess(mode,rounds))
        report["status"] = report["gates"]["status"]
    else:
        report["status"] = "failed"
    entry(home / f"review-{stamp}.json", report)
    print(json.dumps({k:report.get(k) for k in ("status","failures","gates")}, allow_nan=False))
    require(report["status"] != "failed", "backend comparison")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("use BUILD SESSION")
    os.environ.pop("FFREPORT",None)
    try:
        review(*sys.argv[1:])
    except Exception as error:
        raise SystemExit("review failed " + type(error).__name__)
