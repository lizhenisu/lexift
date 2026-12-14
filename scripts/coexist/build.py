"""Build a narrow offline companion for the native co-existence checks."""
from __future__ import annotations

import json
from pathlib import Path
import struct
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from archive import BASE, COMMIT, HERE, ROOT, TAG, TOOLCHAIN, confined, digest, environment, prepare, require
from patch import apply

BINARY = "lexift-coexist-rc18.exe"
INPUTS = ("archive.py", "build.py", "patch.py", "fixture.rs.in")


def verify_imports(path: Path) -> list[str]:
    """Inspect the standard PE import table, without loading the executable."""
    pe = path.read_bytes()
    u16 = lambda offset: struct.unpack_from("<H", pe, offset)[0]
    u32 = lambda offset: struct.unpack_from("<I", pe, offset)[0]
    u64 = lambda offset: struct.unpack_from("<Q", pe, offset)[0]
    base = u32(60)
    require(pe[base:base + 4] == b"PE\0\0" and u16(base + 4) == 0x8664, "not Win64")
    optional = base + 24
    require(u16(optional) == 0x20B and u16(optional + 68) == 2, "expected a desktop application")
    sections = optional + u16(base + 20)

    def file_offset(rva: int) -> int:
        for i in range(u16(base + 6)):
            start = sections + 40 * i
            rel = rva - u32(start + 12)
            if 0 <= rel < u32(start + 16):
                return u32(start + 20) + rel
        raise RuntimeError("invalid import table")

    imports = set()
    offset = file_offset(u32(optional + 120))
    while u32(offset + 12) != 0:
        thunk = file_offset(u32(offset) or u32(offset + 16))
        while value := u64(thunk):
            if not value & (1 << 63):
                name = file_offset(value) + 2
                imports.add(pe[name:pe.index(b"\0", name)].decode("ascii"))
            thunk += 8
        offset += 20
    require({"RegisterHotKey", "UnregisterHotKey", "Shell_NotifyIconW"} <= imports, "missing native entries")
    blocked = ("OpenClipboard", "SetClipboardData", "GetClipboardData", "EmptyClipboard",
               "AddClipboardFormatListener", "SetClipboardViewer", "CredRead", "CredWrite",
               "CredDelete", "RegSetValue", "RegDeleteValue", "WinHttpSendRequest")
    unexpected = sorted(name for name in imports if name.startswith(blocked))
    require(not unexpected, "forbidden direct imports: " + ", ".join(unexpected))
    return sorted(imports)


def build() -> None:
    source = prepare()
    changed = apply(source)
    env, cargo = environment()
    args = [str(cargo), "build", "--release", "--locked", "--offline", "-j", "4",
            "-p", "lexift-app", "--features", "m1-demo", "--bin", BINARY[:-4]]
    log = confined(BASE / f"{source.name}.log")
    print(f"Offline {TAG} fixture {source.name}. Evidence target/m7/legacy/{log.name}", flush=True)
    with subprocess.Popen(args, cwd=source, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                          text=True, encoding="utf-8", errors="replace") as compile_process:
        with log.open("x", encoding="utf-8", newline="\n") as stream:
            for line in compile_process.stdout:
                stream.write(line.replace(str(ROOT), "<workspace>").replace(str(Path.home()), "<home>"))
                stream.flush()
        require(compile_process.wait() == 0, "offline legacy compilation failed")
    binary = confined(BASE / "build/release" / BINARY)
    imports = verify_imports(binary)
    report = {
        "tag": TAG, "commit": COMMIT, "source": source.name, "toolchain": TOOLCHAIN,
        "legacy_sha256": digest(binary), "temporary_lock_sha256": digest(source / "Cargo.lock"),
        "patches": {name: digest(source / name) for name in changed},
        "inputs": {name: digest(HERE / name) for name in INPUTS},
        "direct_imports_checked": len(imports), "offline": True, "jobs": 4,
    }
    target = confined(BASE / "verified.json")
    staged = confined(BASE / f"{source.name}.json")
    staged.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    staged.replace(target)
    print(f"Verified {len(imports)} named imports. Fixture SHA256 {report['legacy_sha256']}")


if __name__ == "__main__":
    build()
