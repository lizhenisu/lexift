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
from measure import INTERVALS, extent, layout, load, locked, order
from compare import LIMITS_US, MINIMUM, gates, split
from verify import FINAL, PAUSED, changing, check_colors, p95, probe, stream

COLOR = dict(color_range="tv", color_space="bt709", color_primaries="bt709", color_transfer="bt709")
DURATIONS = ("prepare_us", "started_notice_us", "finished_notice_us", "submitted_us", "encoded_us",
             "sealed_us", "finalize_us")
STAGES = ("read_p95_ms", "delivery_p95_ms", "conversion_p95_ms", "submit_p95_ms")


def cases(mode):
    order(mode)
    if mode in INTERVALS:
        return [(96,30,"High",False), (120,60,"High",False)]
    result = [(dpi, fps, quality, True) for dpi in (96,120) for fps in (30,60)
              for quality in ("Standard","High") for _ in range(10 if mode.endswith("Matrix") else 1)]
    return result + [(96,30,"High",False), (120,60,"High",False)]


STOP_PARTS = ("grant", "fresh_tail", "submit", "writer", "producer_join", "cleanup")


def stop_parts(row):
    points = row["cost"]["stop_us"]
    require(type(points) is list and len(points) == 5 and
            all(type(t) is int and 0 <= t < 2**32-1 for t in points), "stop observation fields")
    absolute = [0, *points, row["sealed_us"]]
    durations = [b-a for a,b in zip(absolute, absolute[1:])]
    # Independent rounding of two cumulative instants can differ by one us
    # from the separately measured interval for writer finalization.
    require(min(durations) >= 0 and abs(durations[3]-row["finalize_us"]) <= 1, "stop observation order")
    return dict(zip(STOP_PARTS, durations, strict=True))


MEMBER_TIMES = ("host_cpu_ticks", "worker_cpu_ticks")


def cost_samples(row, mode, backend, prior, checkpoints, cycles, gaps, member_times=False):
    require(backend in {"rc18", "next"}, "unattributed job")
    cost = row["cost"]
    timed = checkpoints and backend == "next"
    fields = {"extent","samples","stop_us"} if timed else {"extent","samples"}
    long_still = mode in INTERVALS
    if long_still:
        fields.add("interior")
        require(cycles and checkpoints and not row["moving"], "static protocol")
    require(type(cost) is dict and set(cost) == fields and
            cost["extent"] == list(extent(mode)) and all(type(n) is int for n in cost["extent"]),
            "wrong measurement extent")
    if timed:
        stop_parts(row)
    samples = cost["samples"]
    require(type(samples) is list and len(samples) == 4, "missing job snapshots")
    counters = ("at_us","user_ticks","kernel_ticks","processes","active","terminated","job_peak")
    if cycles:
        counters += ("host_cycles", "worker_cycles")
    interior = cost["interior"] if long_still else []
    require(type(interior) is list and len(interior) == (5 if long_still else 0), "intermediate clocks")
    points = [*samples[:2], *interior, *samples[2:]]
    for n, item in enumerate(points):
        recording = 0 < n < len(points)-1
        expected = counters + MEMBER_TIMES if recording and member_times else counters
        require(type(item) is dict and set(item) == set(expected) and
                all(type(v) is int and 0 <= v < 2**63 for v in item.values()), "job counters")
        children = backend == "next"
        if member_times and recording:
            require(long_still and (children or item["worker_cpu_ticks"] == 0),
                    "process time outside controlled diagnostic")
            if n > 1:
                require(all(item[k] >= prior[k] for k in MEMBER_TIMES), "process time regressed")
        require(item["active"] == 1+int(children and recording) and item["terminated"] == 0 and
                item["processes"] == (row["clip"]+int(n > 0) if children else 1) and
                item["job_peak"] > 0, "unverified job membership")
        if prior is not None:
            require(item["at_us"] > prior["at_us"] and item["user_ticks"] >= prior["user_ticks"]
                    and item["kernel_ticks"] >= prior["kernel_ticks"], "job counters regressed")
        if cycles:
            require(item["host_cycles"] > 0 and
                    (item["worker_cycles"] > 0) == (children and recording), "cycle witness scope")
            require(prior is None or item["host_cycles"] >= prior["host_cycles"], "host cycles regressed")
            if long_still and recording and n > 1:
                require(2_190_000 <= item["at_us"]-prior["at_us"] <= 2_500_000 and
                        item["host_cycles"] > prior["host_cycles"] and
                        (not children or item["worker_cycles"] > prior["worker_cycles"]),
                        "missing interval")
        prior = item
    if cycles:
        require(samples[2]["host_cycles"] > samples[1]["host_cycles"] and
                (not children or samples[2]["worker_cycles"] > samples[1]["worker_cycles"]),
                "no process cycles")
    elapsed = samples[2]["at_us"]-samples[1]["at_us"]
    require(elapsed >= 2_190_000 and samples[3]["at_us"]-samples[0]["at_us"] >=
            elapsed+row["prepare_us"]+row["started_notice_us"]+row["finished_notice_us"],
            "job observation interval")
    require(cpu_ticks(samples[0], samples[3]) > 0, "no lifetime CPU")
    if cpu_ticks(samples[1], samples[2]) == 0:
        # A zero delta is never a free recording. Keep validating the files,
        # but withhold the CPU percentile and reject the run as a whole.
        require(gaps is not None, "no job CPU")
        gaps.append(row["clip"])
    return prior


def cpu_ticks(before, after):
    return sum(after[k]-before[k] for k in ("user_ticks", "kernel_ticks"))


def resource_cost(row):
    before, start, end, after = row["cost"]["samples"]
    # Windows reports 100 ns of CPU, accumulated across job processes.
    # A value of 100 represents one occupied logical processor.
    ticks = cpu_ticks(start,end)
    witness = {}
    if "host_cycles" in start:
        witness = {field:end[field]-start[field] for field in ("host_cycles","worker_cycles")}
    return dict(**witness, record_cpu_pct=ticks*10/(end["at_us"]-start["at_us"]) if ticks else None,
                total_cpu_ms=cpu_ticks(before, after)/10000,
                job_peak_bytes=max(point["job_peak"] for point in (before, start, end, after)))


def validate(rows, mode, backend=None, *, checkpoints=True, cycles=False, gaps=None, member_times=False):
    require(not member_times or mode in INTERVALS and cycles, "process samples require intervals")
    expected = cases(mode)
    w, h = extent(mode)
    prior = None
    require(len(rows) == len(expected), "incomplete rounds")
    for i, (row, spec) in enumerate(zip(rows, expected, strict=True), 1):
        dpi, fps, quality, moving = spec
        fields = {"clip","dpi","fps","quality","moving","frames","duration_us","target_bps",
                  "source_frames","updates","audio_samples", *DURATIONS, *STAGES}
        metered = mode.startswith(("Cost", "Hd"))
        require(set(row) == fields.union({"cost"} if metered else ()) and all(type(row[k]) is int and row[k] > 0
                for k in fields - {"quality", "moving", "audio_samples", *STAGES}), "counter fields")
        require((row["clip"],row["dpi"],row["fps"],row["quality"]) == (i,dpi,fps,quality)
                and row["moving"] is moving and type(row["audio_samples"]) is int
                and row["audio_samples"] == 0, "unpaired rows")
        target = (8_000_000 if quality == "Standard" else 12_000_000) * w * h * fps // (1920*1080*30)
        low, high = (13, 15) if mode in INTERVALS else (2, 4)
        require(row["target_bps"] == target and fps*low <= row["frames"] <= fps*high and
                abs(row["duration_us"]/1e6 - row["frames"]/fps) < 2e-6, "cadence")
        require(row["submitted_us"] <= row["encoded_us"] and
                row["sealed_us"] <= row["finished_notice_us"] and
                all(type(row[k]) in (float,int) and math.isfinite(row[k]) and row[k]>=0
                    for k in STAGES), "timing")
        if metered:
            prior = cost_samples(row, mode, backend, prior, checkpoints, cycles, gaps, member_times)
    return rows


def metadata(tracks, decoded, row):
    count, fps = row["frames"], row["fps"]
    require(len(tracks) == 1, "unexpected stream")
    video = tracks[0]
    w, h = row["cost"]["extent"] if "cost" in row else (640, 360)
    fixed = dict(codec_type="video", codec_name="h264", profile="High", pix_fmt="yuv420p",
                 width=w, height=h, **COLOR)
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


def hd_pixels(rgb):
    require(rgb.shape[1:] == (270,480,3), "full frame dimensions")
    # Both scales are 4:1. Check the far sides as well as the ID, clock and
    # palette at the top-left, so a partial 640x360 copy cannot pass.
    corners = rgb[:, [4, 265, 265], [475, 4, 475]].astype(np.int16)
    require(np.all(np.abs(corners-[51,85,170]) <= 14), "missing outer color")
    return pixels(rgb[:, :45, :155])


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
        hd = row.get("cost", {}).get("extent") == [1920,1080]
        width, height = (480,270) if hd else (155,45)
        vf = "scale=480:270:flags=neighbor" if hd else "crop=620:180:0:0,scale=155:45:flags=neighbor"
        inspect = hd_pixels if hd else pixels
        for data in stream(file,width*height*3,4 if hd else 24,"-map","0:v:0","-an",
                           "-vf",vf,
                           "-fps_mode","passthrough","-pix_fmt","rgb24","-f","rawvideo"):
            values, residuals = inspect(np.frombuffer(data,np.uint8).reshape(-1,height,width,3))
            ids.extend(values.tolist())
            errors.extend(residuals.tolist())
            require(len(ids) <= row["frames"], "too many frames")
        elapsed = time.monotonic()-study
        rate = quality(np.asarray(ids), row)
        costs = resource_cost(row) if "cost" in row else {}
        return {**row,**costs,"actual_bps":bps,"rate":rate,"decode_s":elapsed,"probe_s":study-started,
                "patch_mae":sum(errors)/len(errors),"patch_mae_p95":p95(errors),
                "prepare_plus_encoded_us":row["prepare_us"]+row["encoded_us"],
                "movie_sha256":expected}


def startup_cost(rows, baseline, full):
    """Enforce the relative gate on each clip's sum, without adding two P95s."""
    require(len(rows) == len(baseline) and len(rows) > 0, "paired startup timings")
    def measure(group):
        return p95([r["prepare_us"]+r["encoded_us"] for r in group])

    current, previous = measure(rows), measure(baseline)
    return dict(count=len(rows), p95_us=current, reference_p95_us=previous,
                passed=current*10 <= previous*11 if full and len(rows) >= MINIMUM else None)


def interval_summary(mode, rounds, *, member_times=False):
    require(mode in INTERVALS and len(rounds) == 4, "static diagnostic scope")
    clips = []
    missing = 0
    for index, (backend, batch) in enumerate(zip(order(mode), rounds, strict=True)):
        require(len(batch) == 2, "incomplete static round")
        for item in batch:
            cost = item["cost"]
            samples = [cost["samples"][1], *cost["interior"], cost["samples"][2]]
            windows = []
            for first, last in zip(samples, samples[1:]):
                elapsed = last["at_us"] - first["at_us"]
                cpu = cpu_ticks(first, last)
                missing += int(cpu == 0)
                windows.append(dict(elapsed_us=elapsed, cpu_ticks=cpu,
                                    cpu_pct=cpu*10/elapsed if cpu else None,
                                    host_cycles=last["host_cycles"]-first["host_cycles"],
                                    worker_cycles=last["worker_cycles"]-first["worker_cycles"]))
                if member_times:
                    offsets = {k:last[k]-first[k] for k in MEMBER_TIMES}
                    windows[-1].update(offsets, member_cpu_ticks=sum(offsets.values()))
            require(len(windows) == 6 and sum(w["cpu_ticks"] for w in windows) ==
                    cpu_ticks(samples[0], samples[-1]), "segment accounting")
            clips.append(dict(index=index, backend=backend, clip=item["clip"], dpi=item["dpi"],
                              fps=item["fps"], frames=item["frames"], cpu_pct=item["record_cpu_pct"],
                              intervals=windows))
    result = dict(scope="static diagnostics only", physical_extent=extent(mode),
                  missing_intervals=missing, clips=clips)
    if member_times:
        values = [w for c in clips for w in c["intervals"]]
        require(len(values) == 48, "incomplete process comparison")
        result["member_comparison"] = dict(
            both_zero=sum(w["cpu_ticks"] == 0 and w["member_cpu_ticks"] == 0 for w in values),
            job_only=sum(w["cpu_ticks"] > 0 and w["member_cpu_ticks"] == 0 for w in values),
            members_only=sum(w["cpu_ticks"] == 0 and w["member_cpu_ticks"] > 0 for w in values),
            both_positive=sum(w["cpu_ticks"] > 0 and w["member_cpu_ticks"] > 0 for w in values),
            max_difference_ticks=max(abs(w["cpu_ticks"]-w["member_cpu_ticks"]) for w in values))
    return result


def assess(mode, rounds):
    require(mode not in INTERVALS and len(rounds) == len(order(mode)), "round count")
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
    full = mode.endswith("Matrix")
    gate = gates(current, LIMITS_US, previous, full=full)
    reference = gates(previous, LIMITS_US, full=full)

    def summary(data):
        return {**{k:p95([row[k] for row in data]) for k in
                   (*DURATIONS,*STAGES,"prepare_plus_encoded_us","decode_s","patch_mae","actual_bps")},
                "min_hz":min(row["rate"] for row in data), "count":len(data)}

    statistics = {label:{key:summary(group) for key,group in {"overall":rows, **split(rows)}.items()}
                  for label, rows in by_backend.items()}
    report = dict(scope="backend silent controlled HWND only", schema=1, gates=gate,
                  rc18_absolute=reference, diagnostic_p95=statistics)
    # Bad preparation must not be hidden by moving work before Start.
    # Preserve the two independent gates and report their failures separately.
    old_groups = {"overall": previous, **split(previous)}
    new_groups = {"overall": current, **split(current)}
    sums = {key:startup_cost(value, old_groups[key], full) for key,value in new_groups.items()}
    failures = [key for key,v in sums.items() if v["passed"] is False]
    report["prepare_plus_encoded"] = dict(groups=sums, failed=failures)
    if mode.startswith(("Cost", "Hd")):
        def costs(rows):
            active = [row["record_cpu_pct"] for row in rows]
            return dict(total_cpu_ms=p95([row["total_cpu_ms"] for row in rows]),
                        record_cpu_pct=None if None in active else p95(active))
        report["physical_extent"] = extent(mode)
        report["job_cpu_p95"] = {label: {name:costs(group) for name, group in
                                         {"overall":data, **split(data)}.items()}
                                 for label, data in by_backend.items()}
        report["job_peak_bytes"] = [max(row["job_peak_bytes"] for row in data) for data in rounds]
        if "host_cycles" in current[0]:
            report["record_cycles_p95"] = {label: {name:p95([item["host_cycles"]+item["worker_cycles"]
                                                            for item in group])
                for name,group in {"overall":data, **split(data)}.items()} for label,data in by_backend.items()}
        if "stop_us" in current[0]["cost"]:
            def stage_p95(group):
                parts = [stop_parts(row) for row in group]
                return {key:p95([item[key] for item in parts]) for key in STOP_PARTS}
            report["next_stop_part_p95_us"] = {
                name:stage_p95(group) for name,group in {"overall":current, **split(current)}.items()}
    return report


def review(build, run):
    root, receipt = layout(build, before_capture=False)
    # The per-build source manifest verified by layout pins the template.
    # Older measurements lack this field and remain separately reviewable.
    checkpoints = b"m.stop_checkpoints_us" in checked(root / "project/src/main.rs").read_bytes()
    accounting = root / "project/src/accounting.rs"
    cycles = accounting.exists() and b"QueryProcessCycleTime" in checked(accounting).read_bytes()
    home = checked(root / "runs" / identifier(run), folder=True)
    plan, captured = (load(home / name) for name in ("plan.json","captured.json"))
    mode = plan["mode"]
    member_times = mode in INTERVALS and cycles and b"GetProcessTimes(" in checked(accounting).read_bytes()
    sequence = order(mode)
    require(plan == dict(schema=1, build=build, mode=mode, order=sequence, receipt=digest(root / "build.json"))
            and captured["plan"] == digest(home / "plan.json") and len(captured["rounds"]) == len(sequence),
            "capture identity")
    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S.%fZ")
    print("review", stamp, flush=True)
    output = checked(home / f"decoded-{stamp}.jsonl", fresh=True)
    failures, rounds, gaps = [], [], []
    with output.open("x",encoding="utf-8") as result:
        for index, (arm,backend) in enumerate(zip(captured["rounds"],sequence,strict=True)):
            folder = checked(home / str(index),folder=True)
            log = home / f"native-{index}.jsonl"
            require(arm["backend"] == backend and arm["log"] == digest(log)
                    and 0 < log.stat().st_size < 1024*1024, "native identity")
            records = log.read_text("utf-8").splitlines()
            require(records[0] == f"ready {backend} {mode} {index}" and records[-1] == "retired",
                    "native completion")
            unmeasured = []
            rows = validate([json.loads(line) for line in records[1:-1]], mode, backend,
                            checkpoints=checkpoints, cycles=cycles, gaps=unmeasured, member_times=member_times)
            gaps.extend(dict(index=index, backend=backend, clip=clip) for clip in unmeasured)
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
    analysis = {p.name:digest(p) for p in [Path(__file__).resolve(), HERE.parent/"verify.py", HERE.parent/"compare.py"]}
    report = dict(build=build, session=run, executable=receipt["executable"], old=receipt["old"], mode=mode,
                  captured=digest(home/"captured.json"), decoded=digest(output), failures=failures, analysis=analysis)
    report["unmeasured_cpu"] = gaps
    if "adapter" in receipt:
        report["next_adapter_experiment"] = receipt["adapter"]
    if failures:
        report["status"] = "failed"
    elif mode in INTERVALS:
        # No dynamic clips, percentiles or pass claim. Zero time deltas
        # stay missing even when the enclosing interval is measurable.
        report.update(interval_summary(mode, rounds, member_times=member_times))
        report["status"] = "failed" if gaps else "observation"
    else:
        report.update(assess(mode,rounds))
        report["status"] = ("failed" if gaps or report["prepare_plus_encoded"]["failed"]
                            or report["rc18_absolute"]["failed"] else report["gates"]["status"])
    entry(home / f"review-{stamp}.json", report)
    print(json.dumps({k:report.get(k) for k in ("status","failures","unmeasured_cpu","missing_intervals","gates","prepare_plus_encoded")}, allow_nan=False))
    require(report["status"] != "failed", "backend comparison")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("use BUILD SESSION")
    os.environ.pop("FFREPORT",None)
    try:
        review(*sys.argv[1:])
    except Exception as error:
        raise SystemExit("review failed " + type(error).__name__)
