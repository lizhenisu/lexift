"""Check the declared scope of isolated history runs. No profile data or screenshots."""

import itertools
import json
import math
import os
from pathlib import Path
import re
import stat
import sys


ROOT = Path(__file__).resolve().parents[2]
CASES = {
    "writable": (3, 3, 1, 1, 1),
    "readonly": (1, 0, 0, 0, 2),
    "password": (1, 0, 0, 0, 2),
    "button": (1, 0, 0, 0, 2),
    "changed": (1, 1, 0, 0, 2),
    "closed": (1, 1, 0, 0, 3),
}
COUNTERS = ("attempts", "approved", "simulated_writes", "simulated_pastes", "outcome")


def require(ok):
    if not ok:
        raise ValueError("history verification failed")


def records(stamp, leaf):
    require(re.fullmatch(r"[0-9]{8}T[0-9]{6}\.[0-9]{7}Z", stamp))
    path = ROOT
    for part in ("target", "m11", "history", "ui", stamp, leaf):
        path /= part
        details = path.lstat()
        require(not stat.S_ISLNK(details.st_mode))
        require(not getattr(details, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT)
        if part != leaf:
            require(stat.S_ISDIR(details.st_mode))
    require(stat.S_ISREG(details.st_mode) and details.st_nlink == 1)
    require(0 < details.st_size <= 2 * 1024 * 1024)
    with path.open("rb") as stream:
        require(os.path.samestat(details, os.fstat(stream.fileno())))
        payload = stream.read(details.st_size + 1)
    require(len(payload) == details.st_size)
    values = [json.loads(line) for line in payload.splitlines()]
    require(all(isinstance(row, dict) for row in values))
    return values


def only(rows, key):
    (item,) = [row for row in rows if row["test"] == key]
    return item


def evidence(rows, key, **fields):
    item = only(rows, key)
    for name, expected in fields.items():
        require(type(item[name]) is type(expected) and item[name] == expected)
    return item


def resource_summary(stamp, tag, session, checks):
    cycles = session["image_cycles"]
    require(type(cycles) is int and 1 <= cycles <= 120)
    result = evidence(checks, f"{tag}/reduced-after-{cycles}", settled=True,
                      cycles=cycles, destroyed=cycles * 2)
    rows = [row for row in records(stamp, "samples.jsonl") if row["test"] == tag]
    rounds = sorted({1, min(2, cycles), cycles, *range(10, cycles + 1, 10)})
    phases = [(i, phase) for i in rounds for phase in ("preview", "closed")]
    phases.append((cycles, "settled"))
    if session["measure_suspend"]:
        phases.extend((cycles, k) for k in ("headless", "pages", "resumed"))
    require([(r["round"], r["phase"]) for r in rows] == phases)
    sample_fields = ("handles", "threads", "gdi", "user", "windows", "working_set", "private_bytes")
    for row in rows:
        require(row["visible"] == {"preview": 2, "resumed": 1}.get(row["phase"], 0))
        for field in (*sample_fields, "gpu_commit", "gpu_local", "gpu_shared", "elapsed_ms"):
            require(type(row[field]) in (int, float) and math.isfinite(row[field]) and row[field] >= 0)
    require(all(x["elapsed_ms"] <= y["elapsed_ms"] for x, y in itertools.pairwise(rows)))
    gpu = sum(r["phase"] == "preview" and r["gpu_instances"] > 0 and r["gpu_commit"] > 0 for r in rows)
    require(result["gpu_observed"] == gpu)
    report = {"rounds": cycles, "released_windows": 2 * cycles, "gpu_reads": gpu}
    if cycles >= 10:
        warm = rows[phases.index((10, "closed"))]
        final = rows[phases.index((cycles, "settled"))]
        changes = {key: final[key] - warm[key] for key in sample_fields}
        require(all(result[f"delta_{key}"] == change for key, change in changes.items()))
        report["delta_since_10"] = changes
    if session["measure_suspend"]:
        for row in rows[-3:]:
            phase = row["phase"]
            report[phase] = {key: row[key] for key in (*sample_fields, "gpu_commit")}
    return report


def check_geometry(rows, tag, dpi):
    evidence(rows, f"{tag}/passive-geometry", stayed_passive=True, drag=True, resize_directions=8)
    edges = [row for row in rows if row["test"] == f"{tag}/passive-geometry/edge"]
    expected = [point for point in itertools.product((-1, 0, 1), repeat=2) if point != (0, 0)]
    require([tuple(row["direction"]) for row in edges] == expected)
    for (x, y), row in zip(expected, edges, strict=True):
        require(abs(row["width_change"] - 12 * abs(x)) <= 3)
        require(abs(row["height_change"] - 10 * abs(y)) <= 3)
    evidence(rows, f"{tag}/dismissal", actual_outside_click=dpi == 96, synthetic_escape_message=dpi == 120,
             pinned_preserved=True, scoped_hotkey=True)


def check_preview(rows, tag, dpi):
    scale = dpi / 96
    for key, width, height in (("initial", 480, 286), ("tall", 250, 730), ("compact", 250, 730)):
        view = evidence(rows, f"{tag}/view-{key}", dpi=dpi)
        preview = evidence(rows, f"{tag}/view-{key}/fit", source=[width, height])["fit"]
        require(preview["edges"] == 4 and preview["border_samples"] > 0)
        sidebar = 187 if key == "compact" else 246
        area_w = view["width"] - (sidebar + 2) * scale
        area_h = view["height"] - 110 * scale
        factor = min((area_w - 32 * scale) / width, (area_h - 32 * scale) / height)
        require(factor > 0)
        require(abs(preview["width"] - factor * width) <= 3 and abs(preview["height"] - factor * height) <= 3)
        require(abs(preview["x"] + preview["width"] / 2 - (sidebar + 1) * scale - area_w / 2) <= 3)
        require(abs(preview["y"] + preview["height"] / 2 - 53 * scale - area_h / 2) <= 3)
    for verb in ("copy", "save"):
        evidence(rows, f"{tag}/decode-{verb}", pixels=137280,
                 rgba_sha256="eea88d29c18cbe29002896c74e1264dd774ef6259929f3030d3855e89e2b2b0e")
    evidence(rows, f"{tag}/retired", preserved_saved_image=True, cancelled_clear=True, delete=True)


def check_commands(rows, tag, session):
    evidence(rows, f"{tag}/failed-command", settings_preserved=True, history_preserved=True)
    evidence(rows, f"{tag}/committed-theme", publications=1)
    evidence(rows, f"{tag}/completed", isolated=True, wal_recovery=True, ordered=True, cancelled=True, cleared=True)
    guide_count = 2
    if session.get("writer_lock"):
        guide_count += 1
        evidence(rows, f"{tag}/locked-theme", publications=1)
        busy = only(rows, f"{tag}/busy")
        require(busy["held_ms"] >= 5500 and 0 <= busy["record_ms"] < 3000 and 0 <= busy["clear_ms"] < 3000)
    if session.get("retired_preview"):
        guide_count += 1
        evidence(rows, f"{tag}/retired", computed=True, after_reopen=True, recorded=False, replay=False)
    if session.get("rapid_commands"):
        click = only(rows, f"{tag}/double-activation")
        require(0 <= click["interval_ms"] < click["system_limit_ms"])
    phases = ["guide"] * guide_count + ["live", "crash", "restart", "settings", "settings", "empty", "quit"]
    data = [r for r in rows if r["test"].startswith(f"{tag}/data-")]
    require([r["test"] for r in data] == [f"{tag}/data-{step}" for step in phases])
    for index, (phase, row) in enumerate(zip(phases, data, strict=True)):
        require(row["sqlite"] is True)
        if phase != "live":
            require(row["scanned"] is True and 1 <= row["files"] <= 3)
            if session.get("suite_version",1) >= 3:
                require(type(row["diagnostics"]) is int and row["diagnostics"] == int(index != 0))
        if phase == "crash":
            require(row["commits"] >= 1)
            if session.get("rapid_commands"):
                require(row["commits"] == 1)
        else:
            require(row["records"] == {"guide": 1, "live": 2, "restart": 2, "settings": 3, "empty": 0, "quit": 1}[phase])


def verify(stamp, expected):
    (session,) = records(stamp, "session.json")
    (result,) = records(stamp, "result.json")
    checks = records(stamp, "checks.jsonl")
    require(session["sha256"].upper() == expected and session["synthetic"] is True)
    require(session["clipboard"] == "in-memory" and result["status"] == "passed")
    require(result["system_clipboard"] is False and result["injected_paste"] is False)
    for key, allowed in (("locales", ("zh", "en")), ("dpi", (96, 120))):
        values = session[key]
        require(values and len(set(values)) == len(values) and set(values) <= set(allowed))
    version = session.get("suite_version", 1)
    require(type(version) is int and version in (1, 2, 3))
    if version == 3 or "busy_annotation" in session:
        require(type(session["busy_annotation"]) is bool)
        require(not (session["busy_annotation"] and session.get("controlled_editor")))
    runs = session["cases"]
    require(runs and len(set(runs)) == len(runs))
    matrix = list(itertools.product(session["locales"], session["dpi"], runs))
    require(type(result["profiles"]) is int and len(matrix) == result["profiles"])
    summaries = []
    for lang, dpi, case in matrix:
        tag = f"{lang}-{dpi}-{case}"
        profile = {"language": lang, "dpi": dpi}
        if session.get("controlled_editor"):
            if case == "toolbar":
                for step in ("first", "pinned", "again"):
                    evidence(checks, f"{tag}/select-{step}", position=3, passive=True,
                             toolbar_destroyed=True, focus_retained=True)
                evidence(checks, f"{tag}/toolbar", pinned_reused=True, original_released=True,
                         no_implicit_enable=True, no_restored_toolbar=True, reopened=12)
            else:
                evidence(checks, f"{tag}/outcome", **dict(zip(COUNTERS, CASES[case], strict=True)))
                evidence(checks, f"{tag}/editor", native_focus=True, empty_controls=True, memory_only=True)
            profile["check"] = f"editor-{case}"
        elif session.get("storage_guards"):
            if case == "slow":
                proof = evidence(checks, f"{tag}/drained", admitted=12, restored=12, delay_ms=1800)
                require(200 <= proof["quit_ms"] <= 5000)
                profile["quit_ms"] = proof["quit_ms"]
            elif case in ("retry", "discard"):
                evidence(checks, f"{tag}/reopen", first_preserved=True, retry=case == "retry",
                         discard_approved=case == "discard", count=12 if case == "discard" else 13)
            elif case == "preferences":
                for op in ("pause", "limit", "enable"):
                    control = "history-apply" if op == "limit" else "history-record"
                    evidence(checks, f"{tag}/{op}-recovered", original_control=control,
                             retry_saved=True, archive_unchanged_on_error=True)
                evidence(checks, f"{tag}/restarted", count=12, limit=91, enabled=True)
            elif case in ("review-new", "review-close", "review-page"):
                new = case == "review-new"
                evidence(checks, f"{tag}/review", confirmed_again=True, preserved=13 if new else 12,
                         unchanged_settings=True, final_count=0, dispatched=new)
            else:
                require(case in ("consent", "readonly"))
                evidence(checks, f"{tag}/retry", failed_without_change=True, retried=True,
                         count=11 if case == "readonly" else 12)
                if session.get("suite_version", 1) >= 2:
                    target = "clipboard-enable" if case == "consent" else "clipboard-delete-12"
                    position = evidence(checks, f"{tag}/inline", primary=target)
                    require(position["gap"] >= -1 and position["footer_gap"] >= -1)
            profile["check"] = f"storage-{case}"
        elif session.get("feedback_only") and case == "text":
            evidence(checks, f"{tag}/feedback", press_consumed=True, retry_verified=True, removed=11, survivors=11)
            profile["check"] = "feedback"
        elif session.get("image_cycles") and case == "images":
            profile["check"] = "resources"
            profile["metrics"] = resource_summary(stamp, tag, session, checks)
        elif session.get("corruption_only") and case == "text":
            expected_damage = {("zh", 96): "extra", ("zh", 120): "header",
                               ("en", 96): "truncated", ("en", 120): "sealed"}
            evidence(checks, f"{tag}/corruption", cancel_preserved=True, preferences_unchanged=True,
                     recovered_empty=True, damage=expected_damage[lang, dpi])
            profile["check"] = "corruption"
        elif session.get("long_text_only") and case == "text":
            evidence(checks, f"{tag}/long-text", items=200, bytes=1048576, full_copy=True, last_paste=True,
                     restart=True, paused=True, virtual_scroll=True, system_clipboard=False)
            profile["check"] = "long-text"
        elif session.get("reopen_only") and case == "images":
            evidence(checks, f"{tag}/image-reattach", reused=True, selection_preserved=True)
            click = only(checks, f"{tag}/double-click")
            require(0 <= click["interval_ms"] < click["system_limit_ms"])
            for index in range(1, 4):
                evidence(checks, f"{tag}/reopen-{index}", origin=index, clean=True, selection_preserved=True)
            evidence(checks, f"{tag}/history-pin", cleared_across_displays=True, retained=True, width=480, height=286)
            profile["check"] = "reopen"
        elif session.get("image_capacity_only") and case == "image-list":
            evidence(checks, f"{tag}/capacity", submitted=23, retained=20, after_delete=19,
                     traversal_keys=40, reopened=True)
            profile["check"] = "image-capacity"
        elif session.get("commands_only") and case == "commands":
            check_commands(checks, tag, session)
            profile["check"] = "commands"
        elif case == "images":
            require(version >= 2)
            check_preview(checks, tag, dpi)
            profile["check"] = "image-preview"
        elif case == "text":
            check_geometry(checks, tag, dpi)
            if version == 3 or "busy_annotation" in session:
                evidence(checks, f"{tag}/disclosure-first", visible=True, recording=False)
                if not session.get("geometry_only"):
                    for part in ("compact", "recording", "paused"):
                        evidence(checks, f"{tag}/disclosure-{part}", visible=True, recording=part=="recording")
            if session.get("geometry_only"):
                profile["check"] = "geometry"
            else:
                evidence(checks, f"{tag}/preferences", persisted_count=10, paused=True, clear_guard=True, lock_denied=True)
                profile["check"] = "preferences"
        else:
            raise ValueError("unsupported suite")
        summaries.append(profile)
    return {"stamp": stamp, "profiles": summaries}


def main(args):
    if args == ["--check"]:
        proof = {"test": "probe", "count": 1, "published": True}
        evidence([proof], "probe", count=1, published=True)
        for invalid in ([], [proof, proof], [dict(proof, count=True)], [dict(proof, count=2)]):
            try:
                evidence(invalid, "probe", count=1)
            except ValueError:
                continue
            raise ValueError("negative control failed")
        return {"checked": True}
    require(2 <= len(args) <= 33 and re.fullmatch("[a-fA-F0-9]{64}", args[0]))
    require(len(args[1:]) == len(set(args[1:])))
    expected = args[0].upper()
    return {"sha256": expected, "runs": [verify(stamp, expected) for stamp in args[1:]]}


if __name__ == "__main__":
    try:
        print(json.dumps(main(sys.argv[1:]), separators=(",", ":"), allow_nan=False))
    except (ValueError, TypeError, KeyError, OSError, OverflowError, AttributeError, RecursionError):
        sys.exit("History evidence missing, incomplete or inconsistent")
