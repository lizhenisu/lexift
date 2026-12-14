"""Prepare the independent, offline rc.18 test workspace. No checkout or execution."""
from __future__ import annotations

import hashlib
import io
import os
from pathlib import Path
import shutil
import stat
import subprocess
import tarfile
import tomllib
import uuid

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
BASE = ROOT / "target/m7/legacy"
COMMIT = "93921edddc2544df453bd962f0b83ef42eb09f45"
TAG = "v0.0.1-rc.18"
TOOLCHAIN = "1.98.1-x86_64-pc-windows-msvc"
INDEX = "index.crates.io-1949cf8c6b5b557f"
BACKEND = "i-slint-backend-winit"
VERSION = "1.19.0"


def require(ok: bool, message: str) -> None:
    if not ok:
        raise RuntimeError(message)


def digest(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def confined(path: Path) -> Path:
    """Never copy, extract or patch through a reparse point."""
    require(path.is_relative_to(BASE) and ".." not in path.parts, "path outside fixture")
    current = ROOT
    for part in path.relative_to(ROOT).parts:
        current = current / part
        try:
            mode = current.lstat()
        except FileNotFoundError:
            continue
        require(not getattr(mode, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT,
                "fixture tree includes a reparse point")
    return path


def git(*args: str) -> bytes:
    return subprocess.check_output(["git", "--no-replace-objects", *args], cwd=ROOT)


def archive(source: Path) -> None:
    require(git("rev-parse", f"{TAG}^{{commit}}").decode().strip() == COMMIT,
            "unexpected legacy revision")
    require(git("branch", "--show-current").decode().strip() == "rewrite/gpui",
            "expected the rewrite worktree")
    members = ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "LICENSE", "assets", "crates"]
    raw = git("archive", "--format=tar", COMMIT, "--", *members)
    with tarfile.open(fileobj=io.BytesIO(raw), mode="r:") as package:
        for item in package:
            target = confined(source / item.name)
            require(target.is_relative_to(source) and (item.isfile() or item.isdir()),
                    "nonregular legacy entry")
            package.extract(item, source, filter="data")
    require(tomllib.loads((source / "Cargo.toml").read_text())["workspace"]["package"]["version"]
            == TAG[1:], "old version mismatch")


def cache_path(name: str) -> Path:
    key = name.lower()
    if len(key) < 3:
        return Path(str(len(key)), key)
    if len(key) == 3:
        return Path("3", key[0], key)
    return Path(key[:2], key[2:4], key)


def prepare_registry(source: Path) -> Path:
    """Use only checksum-pinned .crate files and their sparse index records."""
    shared = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry"
    home = confined(BASE / "cargo")
    index = Path("index", INDEX)
    private = home / "registry"
    for item in (home / "config.toml", home / "config", home / "credentials", home / "credentials.toml"):
        require(not item.exists(), "unexpected Cargo override")
    confined(private / index).mkdir(parents=True, exist_ok=True)
    shutil.copyfile(shared / index / "config.json", confined(private / index / "config.json"))
    packages = tomllib.loads((source / "Cargo.lock").read_text())["package"]
    backend = None
    for dep in packages:
        if "source" not in dep:
            continue
        require(dep["source"] == "registry+https://github.com/rust-lang/crates.io-index",
                "unreviewed registry or Git dependency")
        name, version = dep["name"], dep["version"]
        crate = Path("cache", INDEX, f"{name}-{version}.crate")
        record = index / ".cache" / cache_path(name)
        for filename in (crate, record):
            target = confined(private / filename)
            target.parent.mkdir(parents=True, exist_ok=True)
            if not target.exists():
                shutil.copyfile(shared / filename, target)
        require(digest(private / crate) == dep["checksum"], "cache checksum mismatch")
        if (name, version) == (BACKEND, VERSION):
            backend = private / crate
    require(backend is not None, "missing pinned backend")
    return backend


def silent_clipboard(source: Path, crate: Path) -> None:
    """Local patch of the locked toolkit provider, never the Cargo cache."""
    vendor = confined(source / "fixture-vendor")
    vendor.mkdir()
    prefix = f"{BACKEND}-{VERSION}"
    with tarfile.open(crate, "r:gz") as package:
        for item in package:
            path = confined(vendor / item.name)
            require(path.is_relative_to(vendor / prefix) and (item.isfile() or item.isdir()),
                    "unexpected backend entry")
            package.extract(item, vendor, filter="data")
    backend = vendor / prefix
    file = backend / "clipboard.rs"
    original = file.read_text(encoding="utf-8")
    require(original.count("pub fn create_clipboard(") == 1, "unexpected clipboard backend")
    signature = original.index("{", original.index("pub fn create_clipboard("))
    require(original.rstrip().endswith("}"), "unexpected provider structure")
    file.write_text(original[:signature + 1] +
                    "\n    (Box::new(SilentClipboardContext), Box::new(SilentClipboardContext))\n}\n",
                    encoding="utf-8", newline="\n")
    manifest = source / "Cargo.toml"
    with manifest.open("a", encoding="utf-8", newline="\n") as stream:
        stream.write(f'\n[patch.crates-io]\n{BACKEND} = {{ path = "fixture-vendor/{prefix}" }}\n')
    lock = source / "Cargo.lock"
    original = lock.read_text(encoding="utf-8")
    marker = f'name = "{BACKEND}"\nversion = "{VERSION}"\n'
    before, after = original.split(marker)
    registry, checksum, rest = after.split("\n", 2)
    require(registry.startswith('source = "registry+') and checksum == f'checksum = "{digest(crate)}"',
            "unexpected backend identity")
    lock.write_text(before + marker + rest, encoding="utf-8", newline="\n")


def environment() -> tuple[dict[str, str], Path]:
    """No credentials, proxy variables, compiler wrappers or global Cargo target."""
    toolchains = Path(os.environ.get("RUSTUP_HOME", Path.home() / ".rustup")) / "toolchains"
    tools = toolchains / TOOLCHAIN / "bin"
    require((tools / "cargo.exe").is_file() and (tools / "rustc.exe").is_file(),
            "install the locked Rust toolchain first")
    temp = confined(BASE / "temp")
    temp.mkdir(exist_ok=True)
    keep = {"SYSTEMROOT", "WINDIR", "PATH", "PATHEXT", "COMSPEC", "PROGRAMFILES", "PROGRAMFILES(X86)",
            "PROGRAMW6432", "SYSTEMDRIVE", "USERPROFILE", "HOMEDRIVE", "HOMEPATH", "PROCESSOR_ARCHITECTURE",
            "NUMBER_OF_PROCESSORS", "PROGRAMDATA", "VCINSTALLDIR", "INCLUDE", "LIB", "LIBPATH"}
    env = {k: v for k, v in os.environ.items() if k.upper() in keep}
    env.update(PATH=str(tools) + os.pathsep + env["PATH"], CARGO_HOME=str(BASE / "cargo"),
               CARGO_TARGET_DIR=str(confined(BASE / "build")), CARGO_NET_OFFLINE="true",
               CARGO_TERM_COLOR="never", TEMP=str(temp), TMP=str(temp), RUSTC=str(tools / "rustc.exe"))
    return env, tools / "cargo.exe"


def prepare() -> Path:
    require(os.name == "nt", "Windows required")
    confined(BASE).mkdir(parents=True, exist_ok=True)
    source = confined(BASE / ("source-" + uuid.uuid4().hex[:12]))
    source.mkdir()
    archive(source)
    silent_clipboard(source, prepare_registry(source))
    return source
