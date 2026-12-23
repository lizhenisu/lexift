"""Inspect three local NSIS builds without running setup or extracting to disk."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import stat
import struct
import subprocess
import sys
import threading
import tomllib

ROOT = Path(__file__).resolve().parents[2]
PLUGIN = "$PLUGINSDIR\\"
DATA = PLUGIN + "payload\\"
CONTENT = {DATA + "lexift-next.exe": "binary_sha256", PLUGIN + "deploy.exe": "deploy_sha256",
           DATA + "LICENSE.txt": "license_sha256", DATA + "THIRD-PARTY-NOTICES.txt": "notices_sha256"}
BANNERS = {PLUGIN + "modern-wizard.bmp": "welcome.bmp", PLUGIN + "modern-header.bmp": "header.bmp"}
DLLS = {PLUGIN + name + ".dll" for name in ("System", "nsExec", "nsDialogs")}
REMOVER = DATA + "Uninstall.exe"
REQUIRED = set(CONTENT) | set(BANNERS) | DLLS | {REMOVER}
MIB = 1024 * 1024


def require(ok, message):
    if not ok:
        raise ValueError(message)


def local_file(file, limit=128 * MIB):
    info = file.lstat()
    require(stat.S_ISREG(info.st_mode) and 0 < info.st_size <= limit
            and not info.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT
            and file.resolve() == file, "untrusted input")
    return file


def digest(path):
    checksum = sha256()
    with local_file(path).open("rb") as stream:
        while block := stream.read(128 * 1024):
            checksum.update(block)
    return checksum.hexdigest().upper()


def read_json(path):
    return json.loads(local_file(path, MIB).read_text(encoding="utf-8-sig"))


def run(reader, args, limit):
    # The only output channel for installer content is a bounded pipe. No
    # archive pathname is ever used as an extraction destination.
    with subprocess.Popen([reader, *args], stdin=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                          stdout=subprocess.PIPE, creationflags=subprocess.CREATE_NO_WINDOW) as proc:
        deadline = threading.Timer(60, proc.kill)
        deadline.start()
        checksum, total, prefix = sha256(), 0, bytearray()
        try:
            while block := proc.stdout.read(128 * 1024):
                total += len(block)
                require(total <= limit, "archive output exceeds limit")
                prefix.extend(block[:max(0, 64 * 1024 - len(prefix))])
                checksum.update(block)
            require(proc.wait() == 0, "archive reader failed")
        finally:
            deadline.cancel()
            if proc.poll() is None:
                proc.kill()
            deadline.join()
    return total, checksum.hexdigest().upper(), bytes(prefix)


def listing(raw):
    items = {}
    for block in raw.decode("utf8").strip().replace("\r\n", "\n").split("\n\n"):
        fields = {}
        for line in block.splitlines():
            key, sep, value = line.partition(" = ")
            require(sep and key not in fields, "invalid archive listing")
            fields[key] = value
        path = fields["Path"]
        require(path in REQUIRED and path not in items, "unexpected or repeated archive entry")
        value = fields["Size"]
        if not value:
            require(path == REMOVER, "missing file size")
            items[path] = None
        else:
            require(re.fullmatch("[1-9][0-9]{0,8}", value) and int(value) <= 128 * MIB, "archive size")
            items[path] = int(value)
    require(items.keys() == REQUIRED, "incomplete installer payload")
    return items


def machine(header):
    require(header.startswith(b"MZ") and len(header) >= 64, "missing DOS header")
    pe = struct.unpack_from("<I", header, 60)[0]
    require(pe >= 64 and pe + 24 <= len(header) and header[pe:pe+4] == b"PE\0\0", "invalid PE header")
    return struct.unpack_from("<H", header, pe + 4)[0]


def review(reader, package, expected, banners):
    size, _, raw = run(reader, ["l", "-slt", "-ba", "-sccUTF-8", package], 64 * 1024)
    require(size == len(raw), "truncated listing")
    items = listing(raw)
    values = {}
    for path, length in items.items():
        n, checksum, header = run(reader, ["x", "-so", "-spd", package, path], length or 16 * MIB)
        require(n > 0 and length in (None, n), "unexpected extracted length")
        if path in CONTENT:
            require(checksum == expected[CONTENT[path]], "packaged component mismatch")
        if path in BANNERS:
            require(header.startswith(b"BM") and checksum == banners[path], "wrong wizard artwork")
        if path in DLLS or path == REMOVER:
            require(machine(header) == 0x14C, "invalid NSIS component")
        elif path.endswith(".exe"):
            require(machine(header) == 0x8664, "expected x64 product")
        values[path] = {"bytes": n, "sha256": checksum}
    require(digest(package) == expected["setup_sha256"], "installer changed during verification")
    return values


def check(args):
    require(re.fullmatch(r"[0-9]{8}T[0-9]{6}\.[0-9]{7}Z", args.build), "invalid build identifier")
    reader = Path(os.environ["ProgramFiles"]) / "7-Zip/7z.exe"
    require(digest(reader) == args.reader_sha256.upper(), "unexpected archive reader")
    folder = ROOT / "target/m7/packaging" / args.build / "current"
    version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf8"))["workspace"]["package"]["version"]
    require(re.fullmatch(r"\d+\.\d+\.\d+(?:-(?:alpha|beta|rc)\.\d+)?", version), "build version")
    image = read_json(folder / "manifest-audit.json")
    require(image["dpi"] == "PerMonitorV2" and image["execution_level"] == "asInvoker"
            and image["long_paths"] is True and image["ui_access"] is False, "bad application manifest")
    expected = dict(product="com.lexift.next", version=version, target="x86_64-pc-windows-msvc",
                    install_mode="current-user", payload="current",
                    binary_sha256=digest(folder / "lexift-next.exe"),
                    deploy_sha256=digest(folder / "lexift-deploy.exe"),
                    notices_sha256=digest(folder.parent / "THIRD-PARTY-NOTICES.txt"),
                    license_sha256=digest(ROOT / "LICENSE"), application_manifest_sha256=image["manifest_sha256"],
                    cargo_binary_sha256=image["cargo_sha256"], mt_sha256=image["tool_sha256"])
    require(expected["binary_sha256"] == image["binary_sha256"], "manifest not bound to product")
    banners = {p: digest(folder / name) for p, name in BANNERS.items()}
    reports = {}
    seen = set()
    for lang, suffix in (("auto", ""), ("zh", "-proof-zh"), ("en", "-proof-en")):
        name = f"Lexift-Next-{version}-windows-x86_64-setup{suffix}.exe"
        package = folder / name
        sha = digest(package)
        require(sha not in seen, "language proof builds are identical")
        seen.add(sha)
        spec = read_json(folder / (name + ".json"))
        require(all(spec.get(k) == v for k, v in expected.items()) and spec["setup_sha256"] == sha,
                "installer metadata mismatch")
        sidecar = local_file(folder / (name + ".sha256"), 4096).read_text(encoding="utf-8-sig")
        require(sidecar.strip() == f"{sha}  {name}", "incorrect digest sidecar")
        components = review(reader, package, spec, banners)
        if reports:
            require(all(components[p] == reports["auto"]["parts"][p] for p in REQUIRED - {REMOVER}),
                    "unexpected variant-specific component")
        reports[lang] = dict(sha256=sha, bytes=package.stat().st_size, parts=components)
    return dict(build=args.build, reader=digest(reader), packages=reports,
                status="payload-verified", setup_launched=False, installed=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("build")
    parser.add_argument("reader_sha256")
    try:
        print(json.dumps(check(parser.parse_args()), sort_keys=True))
    except (OSError, UnicodeError, ValueError, TypeError, KeyError, struct.error) as ex:
        reason = str(ex) if type(ex) is ValueError else type(ex).__name__
        print("Installer verification failed", reason, file=sys.stderr)
        sys.exit(1)
