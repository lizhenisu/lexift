"""Explicitly run the staged silent AB / ABBA comparison on the test desktop."""
from contextlib import contextmanager
import ctypes
import hashlib
import io
import json
import os
from pathlib import Path
import queue
import re
import subprocess
import sys
import threading
import time
import uuid

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from prepare import (BASE, COMMIT, EXE, ROOT, check_image, checked, digest, directory, entry, identifier,
                     manifest, require, snapshot, warp_manifest, warp_reader, write)


@contextmanager
def locked(path):
    """Pin a verified single-link Windows fixture through execution / decoding."""
    import msvcrt
    from ctypes import wintypes as w
    win = ctypes.WinDLL("kernel32", use_last_error=True)
    open_file = win.CreateFileW
    open_file.argtypes = [w.LPCWSTR, w.DWORD, w.DWORD, w.LPVOID, w.DWORD, w.DWORD, w.HANDLE]
    open_file.restype = w.HANDLE
    info = checked(path).stat()
    # GENERIC_READ, FILE_SHARE_READ, OPEN_EXISTING, OPEN_REPARSE_POINT.
    handle = open_file(str(path), 0x80000000, 1, None, 3, 0x00200000, None)
    require(handle not in (None, ctypes.c_void_p(-1).value), "read lease")
    try:
        fd = msvcrt.open_osfhandle(handle, os.O_BINARY | os.O_RDONLY | os.O_NOINHERIT)
    except Exception:
        win.CloseHandle(w.HANDLE(handle))
        raise
    with io.FileIO(fd, "rb", closefd=True) as file:
        require(os.path.samestat(info, os.fstat(fd)), "changed file")
        yield file
        require(os.path.samestat(info, checked(path).stat()), "changed lease")


def load(path):
    require(0 < checked(path).stat().st_size < 2**20, "receipt size")
    return json.loads(path.read_bytes())


def layout(build, *, before_capture=True):
    root = checked(BASE / identifier(build), folder=True)
    receipt = load(root / "build.json")
    require(receipt["old"] == COMMIT and receipt["inputs"] == digest(root / "source.json") and
            receipt["executable"] == digest(root / EXE) and receipt["patch"] == digest(root / "legacy.diff")
            and receipt["lock"] == digest(root / "project/Cargo.lock"), "build receipt")
    if before_capture:
        check_image(root / EXE)
    approved = load(root / "source.json")
    require(approved["archive"] == COMMIT and
            (not before_capture or approved["inputs"] == snapshot()), "different sources")
    project = root / "project"
    adapter = approved.get("adapter")
    accounting = "src/accounting.rs" in approved["generated"]
    cycles = accounting and b"QueryProcessCycleTime" in checked(project / "src/accounting.rs").read_bytes()
    extra = {name.removeprefix("crates/"):value for name,value in approved["inputs"].items()
             if name.startswith("crates/recorder/src/")} if adapter == "warp" else {}
    if extra:
        require(accounting and digest(root / "warp.diff") == receipt["driver_patch"] == approved["driver_patch"]
                and digest(project / "recorder/Cargo.toml") == receipt["private_manifest"] == approved["private_manifest"],
                "software probe files")
        reader = "recorder/src/windows/capture.rs"
        if before_capture:
            require(checked(project / "recorder/Cargo.toml").read_text("utf-8") == warp_manifest(project) and
                    checked(project / reader).read_text("utf-8") ==
                    warp_reader(checked(ROOT / "crates" / reader).read_text("utf-8")), "unverified software driver")
        require(reader in extra and all(approved["generated"].get(name) == value
                for name,value in extra.items() if name != reader), "non-driver change")
    else:
        require(adapter != "warp" and "driver_patch" not in receipt and "private_manifest" not in receipt,
                "driver identity")
    require(receipt.get("adapter")==adapter and
            checked(project / "Cargo.toml").read_text("utf-8") == manifest(project,adapter,accounting,cycles=cycles)
            and all((re.fullmatch(r"(?:src|core/src)/[\w/]+\.rs", name) or name in extra) and
                    digest(project / name) == value for name, value in approved["generated"].items())
            and len(approved["generated"]) == 116+int(accounting)+len(extra)
            and set(extra) <= set(approved["generated"])
            and (accounting or not before_capture), "generated sources")
    return root, receipt


INTERVALS = ("CostIntervals", "HdIntervals")


def extent(mode):
    require(mode in ("Matrix", "Smoke", "CostMatrix", "CostSmoke", "HdMatrix", "HdSmoke", *INTERVALS),
            "mode")
    return (1920, 1080) if mode.startswith("Hd") else (640, 360)


def order(mode):
    extent(mode)
    return ["rc18", "next", "next", "rc18"] if mode.endswith("Matrix") or mode in INTERVALS else ["rc18", "next"]


def source_ids(line):
    match = re.fullmatch(rb"ready ([1-9]\d{0,18}) ([1-9]\d{0,18})\r?\n", line)
    require(match and match[1] != match[2] and all(int(n) < 2**63 for n in match.groups()), "card handshake")
    return [value.decode("ascii") for value in match.groups()]


def start_card(env):
    child = subprocess.Popen(["pwsh", "-NoProfile", "-NonInteractive", "-File", str(HERE.parent / "source.ps1")],
                             cwd=ROOT, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                             stderr=subprocess.DEVNULL, creationflags=subprocess.CREATE_NO_WINDOW)
    try:
        channel = queue.Queue(1)
        reader = threading.Thread(target=lambda: channel.put(child.stdout.readline(96)), daemon=True)
        reader.start()
        handles = source_ids(channel.get(timeout=12))
        reader.join(timeout=1)
        require(not reader.is_alive() and child.poll() is None, "card startup")
        return child, handles
    except BaseException:
        close_card(child)
        raise


def close_card(child):
    try:
        if child.poll() is None:
            child.stdin.write(b"quit\n")
            child.stdin.flush()
            child.wait(timeout=8)
        require(child.returncode == 0, "source exit")
    finally:
        if child.poll() is None:
            child.kill()
            child.wait(timeout=8)
        child.stdin.close()
        child.stdout.close()


def run(build, mode):
    require(sys.platform == "win32", "Windows only")
    sequence = order(mode)
    root, receipt = layout(build)
    parent = root / "runs"
    if not parent.exists():
        directory(parent)
    session = directory(parent / uuid.uuid4().hex)
    temp = directory(session / "tmp")
    print("legacy-run", build, session.name, flush=True)
    env = {k:v for k,v in os.environ.items() if not k.startswith("LEXIFT_") and k != "FFREPORT"}
    env.update(TEMP=str(temp), TMP=str(temp), LEXIFT_RECORDING_FIXTURE="controlled")
    entry(session / "plan.json", dict(build=build, mode=mode, order=sequence,
                                      receipt=digest(root / "build.json"), schema=1))
    stage, current = "inputs", -1
    try:
        with locked(root / EXE) as image, locked(HERE.parent / "source.ps1"), locked(HERE.parent / "Surface.cs"):
            require(hashlib.file_digest(image, "sha256").hexdigest() == receipt["executable"], "probe identity")
            stage = "cards"
            source, handles = start_card(env)
            results = []
            try:
                for current, label in enumerate(sequence):
                    stage = "round"
                    require(source.poll() is None, "source lost")
                    out = directory(session / str(current))
                    write(out / f"arm-{mode}", b"")
                    log = session / f"native-{current}.jsonl"
                    started = time.monotonic_ns()
                    # Keep this file separate from the bounded, empty arm folder.
                    with checked(log, fresh=True).open("xb") as output:
                        result = subprocess.run([str(root / EXE), "--legacy-r10", session.name, mode,
                                                 str(current), str(source.pid), *handles],
                                                env=dict(env, LEXIFT_R10_ID=session.name), cwd=root,
                                                stdin=subprocess.DEVNULL, stdout=output,
                                                stderr=subprocess.DEVNULL,
                                                creationflags=subprocess.CREATE_NO_WINDOW,
                                                timeout=640 if mode.endswith("Matrix") else 110)
                    elapsed = time.monotonic_ns() - started
                    require(result.returncode == 0 and source.poll() is None, "backend failure")
                    data = checked(log).read_bytes().splitlines()
                    count = 2 if mode in INTERVALS else 82 if mode.endswith("Matrix") else 10
                    require(len(data) == count+2 and data[0] == f"ready {label} {mode} {current}".encode()
                            and data[-1] == b"retired", "missing native rows")
                    results.append(dict(backend=label, log=digest(log), elapsed_ns=elapsed))
                    print("captured", current, label, count, flush=True)
            finally:
                close_card(source)
        stage = "inventory"
        require(layout(build)[1] == receipt, "changed image")
        for index, result in enumerate(results):
            out = session / str(index)
            result["clips"] = [digest(out / f"clip-{i:03}.mp4") for i in range(1, count+1)]
        entry(session / "captured.json", dict(plan=digest(session / "plan.json"), rounds=results))
    except BaseException:
        entry(session / "failure.json", dict(stage=stage, round=current))
        raise


if __name__ == "__main__":
    if len(sys.argv) != 4 or sys.argv[1] != "--desktop":
        raise SystemExit("use --desktop BUILD [Cost|Hd]Smoke|[Cost|Hd]Matrix|CostIntervals|HdIntervals on an isolated test desktop")
    try:
        run(*sys.argv[2:])
    except Exception as error:
        raise SystemExit("capture failed " + type(error).__name__)
