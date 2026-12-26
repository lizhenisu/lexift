"""Bounded receipts for a refused Quit and a later, normal panel exit."""
import re

from verify import require


def number(value, lower=0, upper=2**63-1):
    return type(value) is int and lower <= value <= upper


def live(row, pid, *, visible=False, gpu=False):
    require(row["pid"] == pid and number(row["handles"], 1) and number(row["threads"], 1)
            and number(row["windows"]) and number(row["visible"], int(visible), row["windows"])
            and number(row["gpu_instances"]) and number(row["engines"]), "quit active resource snapshot")
    if gpu:
        require(row["gpu_instances"] > 0 and row["gpu_bytes"] is not None and row["gpu_bytes"] > 0,
                "quit missing active GPU sample")


def gone(row, pid):
    require(row["pid"] == pid and number(row["code"], 0, 0), "quit wrong process or abnormal exit")
    counts = ("handles", "windows", "gpu_instances", "engines")
    require(all(number(row[key]) for key in counts), "quit process counters")
    return not any(row[k] for k in counts) and row["gpu_bytes"] is None


def check_bindings(setup, status):
    """A separate conflict run must account for every chord on both sides."""
    if "busy_bindings" not in setup:
        require(not any(k in setup for k in ("host_keys", "external_keys", "busy_annotation")) and
                not any(k in status for k in ("released_keys", "external_keys_preserved")),
                "missing keyboard mode")
        return 6
    busy = setup["busy_bindings"]
    require(type(busy) is bool and (not busy or setup.get("shaped") is True or
            setup.get("shell") is True or setup.get("slow_preview") is True or
            setup.get("quit_during") in ("Recording", "Playing", "Export")),
            "unexpected keyboard mode")
    single = setup.get("busy_annotation", False)
    recovery = (setup.get("keys") is True and setup.get("preview_lock") in ("Retry", "Direct")
                and setup.get("export_lock") is True)
    timing = (setup.get("timing_matrix") is True and setup.get("cycles") in (4, 40)
              and setup.get("audio") is True and setup.get("synthetic_input") == "System"
              and setup.get("keys") is False and setup.get("scene_proof") is False
              and setup.get("source") == "guarded synthetic rear HWND" and setup.get("fixture_version") == 2)
    sound_layout = (setup.get("sound_layout") is True and setup.get("cycles") == 0 and
                    setup.get("synthetic_input") == "Mixed" and setup.get("keys") is False and
                    setup.get("scene_proof") is False and setup.get("source") == "guarded synthetic rear HWND"
                    and setup.get("fixture_version") == 2 and not setup.get("timing_matrix"))
    require(type(single) is bool and not (single and busy) and
            (not single or setup.get("slow_preview") is True or recovery or timing or sound_layout), "unexpected shortcut conflict")
    held = [49, 65] if busy else []
    ours = [32, 83, 84, 88, 118] if busy else [32, 49, 65, 83, 84, 88]
    if single:
        held, ours = [65], [32, 49, 83, 84, 88, 118]
    require(setup["external_keys"] == status["external_keys_preserved"] == held and
            setup["host_keys"] == status["released_keys"] == ours and
            status["host_keys_released"] == len(ours) and status["record_keys_released"] == 2,
            "host did not restore the exact key allocation")
    return len(ours)


def check_quit(setup, status, rows, events, digest):
    host_count = check_bindings(setup, status)
    phase = setup["quit_during"]
    cancel = setup["cancel_gif"] == "Encoding"
    publish = setup["gif"]
    export = phase == "Export"
    require(phase in ("Recording", "Playing", "Export") and
            setup["source"] == "guarded synthetic rear HWND" and setup["fixture_version"] == 2 and
            setup["abort_host"] == "None" and setup["cycles"] == 0 and not setup["edited"] and
            setup["speed"] == "1x" and setup["sound"] == "Original" and
            setup["cancel_gif"] in ("None", "Encoding") and setup["close_encoding"] is cancel and
            cancel + publish == int(export) and status["status"] == "passed" and
            status["host_keys_released"] == host_count and status["record_keys_released"] == 2,
            "quit trial identity")
    require(6 <= len(rows) <= 36, "quit receipt count")
    prefix = ["active", "blocked", "sealed"] if phase == "Recording" else ["sealed", "active", "blocked"]
    require([row["step"] for row in rows] == prefix + ["ready"] + ["exit"]*(len(rows)-4),
            "quit receipt order")
    parts = {row["step"]: row for row in rows[:4]}
    active, blocked, seal, ready = [parts[s] for s in ("active", "blocked", "sealed", "ready")]
    pid = active["owner"]["pid"]
    require(number(pid, 1) and pid == blocked["pid"] == seal["pid"] and
            active["profile"] == setup["profile"] and active["sha256"] == setup["sha256"] and
            phase == active["phase"] == blocked["phase"] and blocked["language"] == setup["language"],
            "quit host changed")
    expected = ["started", "preview", "playback", "save-cancel", "save", "saved"]
    if cancel:
        expected[4:4] = ["cancel-gif-Encoding", "cancel-gif"]
    expected.insert({"Recording": 1, "Playing": 2, "Export": 5}[phase], "quit-blocked")
    require([e["step"] for e in events if e["step"] in expected] == expected and
            [e for e in events if e["step"] == "quit-blocked"] ==
            [dict(step="quit-blocked", phase=phase, pid=pid)], "quit command outside expected activity")
    for event in events:
        if event["step"] in ("save", "save-cancel", "cancel-gif-Encoding"):
            require(event["exited"] is True and event["window"] is False and number(event["code"], 0, 0),
                    "quit save helper survived")
    live(active["owner"], pid, visible=True, gpu=True)
    child = None
    if phase == "Recording":
        require(isinstance(active["worker"], dict) and number(active["worker"]["pid"], 1)
                and active["worker"]["pid"] != pid and number(ready["worker_exit"], 0, 0),
                "quit missing or failed capture worker")
        child = active["worker"]["pid"]
        live(active["worker"], child, gpu=True)
    else:
        require(active["worker"] is ready["worker_exit"] is None, "quit unexpected worker")
    before, after = blocked["active_before"], blocked["active_after"]
    surfaces = blocked["surfaces"]
    require(set(surfaces) == {"owner", "preserved", "panel", "notice"} and
            all(sample["dpi"] in (96, 120) and number(sample["overlap"], 0, 640*360)
                and type(sample["affinity"]) is int and sample["affinity"] in (0, 1, 17)
                for sample in surfaces.values()), "quit window ownership or affinity")
    protected = None
    if phase == "Recording":
        protected = all(sample["affinity"] == 17 for sample in surfaces.values())
    bound = {"Playing": 7999, "Recording": 7, "Export": 99}[phase]
    require(number(before, 0 if export else 1, bound) and number(after, before + int(not export), bound)
            and blocked["cancel"] is cancel and blocked["stage_held"] is export and
            number(blocked["notice_ms"], 0, 1600) and blocked["notice_passive"] is True and
            blocked["clip_held"] is True and blocked["tray"] is True,
            "quit activity, notice or file lock changed")
    live(ready["owner"], pid)
    require(not ready["owner"]["visible"] and ready["digest"] == digest and
            number(seal["bytes"], 512, 64*1024*1024) and re.fullmatch(r"[A-F0-9]{64}", seal["digest"]) and
            (seal["digest"] == digest) is (not publish) and ready["clip_retired"] is ready["tray"] is True,
            "quit damaged recording or publication")
    last, clear = -1, 0
    for sample in rows[4:]:
        require(sample["digest"] == digest and sample["host_keys"] == host_count and sample["record_keys"] == 2 and
                number(sample["check_ms"], last + 1, 5500) and number(sample["exit_ms"], 1, 15000) and
                sample["exit_ms"] == rows[4]["exit_ms"] and type(sample["icon_status"]) is int and
                type(sample["shell_retired"]) is bool and number(sample["processes"]) and
                number(sample["threads"]), "quit post-exit sample")
        last = sample["check_ms"]
        host_gone = gone(sample["owner"], pid)
        require((sample["worker"] is None) is (child is None), "quit lost child sample")
        worker_gone = child is None or gone(sample["worker"], child)
        settled = (host_gone and worker_gone and not sample["processes"] and not sample["threads"]
                   and sample["shell_retired"] and sample["icon_status"] < 0)
        clear = clear + 1 if settled else 0
    require(clear >= 2 and rows[-1]["check_ms"] - rows[-2]["check_ms"] >= 100,
            "quit resources still attributed to the private host")
    return dict(phase=phase, cancelled=cancel, notice_ms=blocked["notice_ms"], protected=protected,
                affinity={name: sample["affinity"] for name, sample in surfaces.items()},
                exit_ms=rows[-1]["exit_ms"], verified_ms=last, samples=len(rows)-4)
