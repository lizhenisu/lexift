"""Verify owned live-pin retirements, process exits and GPU observations independently."""
from collections import defaultdict
import json
import os
from pathlib import Path
import re
import stat
import sys

ROOT = Path(__file__).resolve().parents[2]
CASES = ("mixedDrain", "mixedTrayEdit", "mixedTrayPreview")
ZERO = ("code", "handles", "windows", "visible", "engines", "memory_instances")
GPU = ("committed", "dedicated", "shared")


def require(test, reason):
    if not test:
        raise ValueError(reason)


def unique(pairs):
    record = dict(pairs)
    require(len(record) == len(pairs), "duplicate field")
    return record


def read(stamp, name):
    require(re.fullmatch(r"[0-9]{8}T[0-9]{6}\.[0-9]{7}Z", stamp) and
            name in {"session.json", "result.json", "retirement.jsonl"}, "scope")
    path = ROOT
    for part in ("target", "m12", "live-ui", stamp, name):
        path /= part
        info = path.lstat()
        require(not stat.S_ISLNK(info.st_mode) and not getattr(info, "st_file_attributes", 0)
                & stat.FILE_ATTRIBUTE_REPARSE_POINT, "links")
        if part != name:
            require(stat.S_ISDIR(info.st_mode), "scope")
    require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and 0 < info.st_size <= 512*1024, "size")
    with path.open("rb") as source:
        require(os.path.samestat(info, os.fstat(source.fileno())), "changed evidence")
        raw = source.read(info.st_size + 1)
    require(len(raw) == info.st_size, "short read")
    return [json.loads(line, object_pairs_hook=unique) for line in raw.decode("utf-8").splitlines()]


def fields(row, **expected):
    for key, value in expected.items():
        require(key in row and type(row[key]) is type(value) and row[key] == value, key)


def nonnegative(value):
    return type(value) is int and value >= 0


def memory(info):
    # Counters.cs emits nullable doubles. An absent PDH process instance
    # has no byte value. A live instance must have a finite byte count.
    n = info["memory_instances"]
    require(nonnegative(n), "instance count")
    for field in GPU:
        value = info[field]
        if value is None:
            require(n == 0, "missing GPU bytes")
        else:
            require(type(value) in (int, float) and 0 <= value <= 2**63 and int(value) == value,
                    "GPU bytes")
            require(n > 0, "unattributed GPU bytes")


def actor(info):
    memory(info)
    require(all(nonnegative(info[field]) for field in
                ("handles", "windows", "visible", "threads", "gdi", "user", "working", "private",
                 "memory_instances", "engines")), "actor counters")
    require(min(info[key] for key in ("handles", "threads", "working", "private")) > 0,
            "not a live process")


def live(row, worker=True):
    for who in ("app", "source", "observer"):
        actor(row[who])
    if worker:
        actor(row["worker"])
        require(row["app"]["visible"] > 0, "no live owner")
    else:
        fields(row, worker=None)
        fields(row["app"], visible=0)


def clean_releases(rows, running, second, cycle=False):
    require(2 <= len(rows) <= 32, "release observations")
    expected = ({"cycle" if cycle else "first"} if running else
                {"first", "app", "second"} if second else {"first", "app"})
    previous = -1
    stable = 0
    for row in rows:
        fields(row, app_running=running)
        require(nonnegative(row["elapsed_ms"]) and previous < row["elapsed_ms"], "release clock")
        previous = row["elapsed_ms"]
        processes = row["processes"]
        require(set(processes) == expected and type(row["icon_status"]) is int, "retired owners")
        require(all(nonnegative(p[k]) for p in processes.values() for k in ZERO), "missing counters")
        for item in processes.values():
            memory(item)
        require(all(p["code"] == 0 for p in processes.values()), "worker exit")
        require(type(row["child"]) is bool and type(row["tray_ok"]) is bool, "shell flags")
        shell = row["icon_status"] == 0 if running else row["icon_status"] < 0
        clean = (not row["child"] and row["tray_ok"] and shell and
                 all(p[k] == 0 for p in processes.values() for k in ZERO) and
                 all(p[k] is None for p in processes.values() for k in GPU))
        stable = stable + 1 if clean else 0
        fields(row, stable=stable)
        require(stable <= 2, "replayed release")
    require(stable == 2, "no two consecutive clean samples")
    return previous


def proof(row, closed, exited):
    fields(row["evidence"], closed=closed, exit=exited, unverified=False)


def scenario(rows, case, lang, reopen=1, settle=None):
    drain, copying = case == "mixedDrain", case != "mixedTrayPreview"
    require(type(reopen) is int and 1 <= reopen <= 40 and (drain or reopen == 1), "session count")
    require((settle is None and reopen == 1) or type(settle) is bool, "settling mode")
    points = defaultdict(list)
    for index, row in enumerate(rows):
        points[row["point"]].append((index, row))
    order = []

    def event(key, n=0):
        require(n < len(points[key]), "missing " + key)
        index, row = points[key][n]
        require(not order or index > order[-1], "event order")
        order.append(index)
        return row

    def once(key):
        require(len(points[key]) == 1, "missing or repeated " + key)
        return event(key)

    releases = iter(points["released"])
    batches = []
    for index, row in releases:
        if not batches or batches[-1][-1][0]+1 != index:
            batches.append([])
        batches[-1].append((index, row))

    def release(running, cycle=False):
        require(batches and batches[0][0][0] > order[-1], "release order")
        batch = batches.pop(0)
        order.append(batch[-1][0])
        return clean_releases([row for _, row in batch], running, drain, cycle)

    def idle(prefix, start):
        previous = start
        for seconds in (5, 62, 68):
            sample = once(f"{prefix}-{seconds}s")
            live(sample, False)
            require(nonnegative(sample["time_ms"]) and sample["time_ms"] > previous["time_ms"] and
                    sample["time_ms"] - start["time_ms"] >= seconds*1000, "idle clock")
            require(nonnegative(sample["app"]["cpu_ms"]) and
                    sample["app"]["cpu_ms"] >= previous["app"]["cpu_ms"], "CPU time")
            previous = sample
        return previous["app"]

    require(rows[0]["point"] == "job-proof" and rows[-1]["point"] == "complete", "truncated case")
    count = 1+reopen if drain else 1
    require(len(batches) == count and len(points["fresh"]) == len(points["replacement"]) == count-1
            and len(points["cycle-empty"]) == len(points["cycle-closed"]) == max(0, count-2), "cycle count")
    idle_delta = {}
    require(len(points["job-proof"]) == count+1 and len(points["worker-stop"]) == count,
            "retirement receipts")
    proof(event("job-proof"), False, False)
    active = [once("live"), once("group")]
    for row in active:
        live(row)
    pending = once("pending")
    fields(pending, editing=True, through=True, hidden=True, text=True, live=True, copy=copying,
           preview=not copying, tracked=26 if copying else 27)
    require(pending["tracked"]-4 <= pending["alive"] <= pending["tracked"], "owners")
    if drain:
        require(not points["tray"] and not points["selection"] and not points["bindings"], "unexpected menu")
        event("worker-stop")
        release(True)
        empty = once("empty")
        live(empty, False)
        if settle is True:
            before = idle("empty", empty)
        elif settle is None and (points["empty-5s"] or points["empty-62s"]):
            live(once("empty-5s"), False)
            live(once("empty-62s"), False)
        else:
            require(not any(points[f"empty-{s}s"] for s in (5, 62, 68)), "unexpected idle samples")
        fields(once("drained"), visible_group_retired=21, hidden_group_retired=5,
               manager_retired=True, cancelled=True, late_outputs=0, owner_alive=True,
               settled=bool(points["empty-62s"]))
        for i in range(reopen):
            replacement = event("replacement", i)
            live(replacement)
            active.append(replacement)
            proof(event("job-proof", i+1), True, False)
            fresh = event("fresh", i)
            fields(fresh, new_process=True, new_owner=True, width=412, height=330, updated=True,
                   prior_publications=0)
            if settle is not None:
                fields(fresh, index=i+1)
            if i+1 == reopen:
                break
            event("worker-stop", i+1)
            release(True, cycle=True)
            quiet = event("cycle-empty", i)
            live(quiet, False)
            fields(event("cycle-closed", i), index=i+1, windows=5, archived=True)
            if settle and i+2 == reopen:
                after = idle("cycle", quiet)
                idle_delta = {key: after[key]-before[key] for key in (
                    "working", "private", "handles", "threads", "user", "gdi", "windows")}
    else:
        require(not any(row["app_running"] for _, row in points["released"]), "premature drain")
        menu = once("tray")
        fields(menu, rows=17, manage=True, toggle=True, recover=True, restore=False,
               keyboard=lang == "en")
        require(type(menu["annotate_hint"]) is bool and type(menu["custom_hint"]) is bool,
                "shortcut hints")
        fields(once("selection")["checks"], command=4, keyboard=lang == "en")
    for who in ("app", "worker"):
        require(any(row[who]["memory_instances"] > 0 and row[who]["committed"] > 0 for row in active),
                "GPU unobserved")
    event("worker-stop", count-1)
    for _, row in points["worker-stop"]:
        fields(row, code=0, exited=True)
        require(nonnegative(row["elapsed_ms"]), "stop clock")
    if not drain:
        fields(once("bindings"), annotate_free=menu["annotate_hint"], custom_free=menu["custom_hint"])
    released = release(False)
    proof(event("job-proof", count), drain, True)
    done = once("complete")
    fields(done, app_exit=0, workers=count, tracked_windows=pending["tracked"]+1+5*(count-1),
           shell_retired=True, app_keys_free=2, selection_key_free=True, source_retained=True,
           cancelled=copying, artifacts=0, owner_gpu_observed=True, worker_gpu_observed=True)
    require(nonnegative(done["upper_ms"]), "exit clock")
    return dict(workers=count, windows=done["tracked_windows"], exit_ms=done["upper_ms"],
                settled=bool(points["empty-62s"]), zero_ms=released, idle_delta=idle_delta)


def audit(stamp, digest):
    session, = read(stamp, "session.json")
    result, = read(stamp, "result.json")
    require(re.fullmatch(r"[0-9A-F]{64}", digest) and session["locale"] in ("en", "zh"), "digest or locale")
    fields(session, sha256=digest, fixture=True, clipboard=False)
    tags = {}
    for dpi in session["dpi"]:
        require(type(dpi) is int and dpi in (96, 120), "DPI")
        for case in session["scenarios"]:
            key = f"{session['locale']}-{dpi}-{case}"
            require(case in CASES and key not in tags, "scenario")
            tags[key] = case
    fields(result, status="passed", cases=len(tags), clipboard=False)
    grouped = defaultdict(list)
    for row in read(stamp, "retirement.jsonl"):
        grouped[row["test"]].append(row)
    require(tags and list(grouped) == list(tags), "tag mismatch")
    require(("reopen" in session) == ("settle" in session), "incomplete protocol")
    return {tag:scenario(grouped[tag], case, session["locale"], session.get("reopen", 1),
                         session.get("settle")) for tag, case in tags.items()}


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("usage: retirement.py STAMP SHA256")
    try:
        print(json.dumps(audit(*sys.argv[1:])))
    except (KeyError, IndexError, TypeError, ValueError, OSError) as exc:
        raise SystemExit(f"Invalid retirement evidence ({type(exc).__name__})") from None
