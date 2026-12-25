"""Read-only Cargo 1.100 fingerprints. Follow the exact binary, never the newest build."""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import tarfile
import tomllib
from dataclasses import dataclass
from collections import defaultdict

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "target/m7/legal"
TRIPLE = "x86_64-pc-windows-msvc"

# Keys include the exact upstream version. The archive digest identifies the
# source before our changes. The tree digest covers the complete local copy
# (including the patch note and legal material) after review.
OVERRIDES = {
    "accesskit_windows-0.35.3": {
        "archive_sha256": "2cf48dbd04039df6029473f97881c7302010896ff48fa1d967422f312f44a12c",
        "tree_sha256": "f60ce6f4a66c6c9e4cca74adfc27917c37ec889c0030bbf16d324360e3d6c7c9",
        "revision": "6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8",
        "change": "Local modifications to UI Automation provider retirement.",
    },
    "gpui-pre-d3d11-0.3.16": {
        "archive_sha256": "12b6dcd2d72f51b62968b5824ffd44bc14ad6de8ee5c4dcf24e35f2d8c72942c",
        "tree_sha256": "a6cc1c115e6268b8cf16f76b239bcda2227f4be13fd58ac19ab2f390be725526",
        "revision": "344bcda06a42124147911e689684d48a8853ef6b",
        "change": "Lexift Next selects a cold panel adapter, reuses bounded panel surfaces, and tracks active renderers across device transitions.",
    },
    "gpui-pre-windows-0.3.16": {
        "archive_sha256": "04e1ede9f667cf0963cd268c308f547e66a23b66f756ef55bf638c097b516504",
        "tree_sha256": "6e3c5b15ad5a03e67a08356f11d87323094a19032be1c6c8b75998b976c96a0c",
        "revision": "344bcda06a42124147911e689684d48a8853ef6b",
        "change": "Lexift Next preserves text input order and refreshes client cursors, including the Windows move cursor.",
    },
}


class AuditError(Exception):
    """Only sanitized messages should leave the auditor."""


def require(ok, message):
    if not ok:
        raise AuditError(message)


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def reviewed_tree(root: Path) -> str:
    def plain(path):
        item = path.lstat()
        return not (stat.S_ISLNK(item.st_mode) or
                    getattr(item, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT)

    manifest = bytearray()
    require(plain(root.parent) and plain(root) and root.is_dir(), "Invalid patch root")
    queue = [root]
    inputs = {}
    while queue:
        for path in queue.pop().iterdir():
            require(plain(path), "Unexpected link in patch directory")
            if path.is_dir():
                queue.append(path)
            else:
                require(path.is_file() and path.stat().st_size <= 4 * 1024 * 1024, "Invalid patch input")
                inputs[path.relative_to(root).as_posix()] = path
    for name, path in sorted(inputs.items()):
        data = path.read_bytes().replace(b"\r\n", b"\n")
        manifest.extend(name.encode("utf8") + b"\0" + sha(data).encode("ascii") + b"\n")
    return sha(manifest)


def verify_override(name: str, version: str, root: Path) -> dict:
    key = name + "-" + version
    item = OVERRIDES.get(key)
    require(item and root == ROOT / "third_party" / name, f"Unreviewed local path dependency {name}")
    require(reviewed_tree(root) == item["tree_sha256"], f"Local changes require review for {key}")
    note = (root / "PATCH.md").read_text(encoding="utf8")
    require(item["revision"] in note and item["archive_sha256"] in note, f"Missing provenance for {key}")
    return item


def command(*args: str) -> str:
    result = subprocess.run(args, cwd=ROOT, capture_output=True, check=False, timeout=180)
    require(result.returncode == 0, f"{args[0]} {args[1]} failed in locked offline mode")
    return result.stdout.decode("utf-8").strip()


def load(path: Path):
    return json.loads(path.read_text("utf-8"))


def fileset(directory: Path) -> list[Path]:
    """Read the first rustc makefile rule, honoring escaped spaces."""
    depfiles = list(directory.glob("*.d"))
    require(len(depfiles) == 1, "Ambiguous dep-info in release build")
    with depfiles[0].open(encoding="utf-8") as stream:
        line = stream.readline().strip()
    _, sep, value = line.partition(": ")
    require(sep and value, "Missing dep-info rule")
    inputs = re.split(r"(?<!\\) +", value)
    return [Path(os.path.abspath(ROOT / f.replace("\\ ", " "))) for f in inputs if f]


def find_root(binary: Path, digest: str, application: str) -> Path:
    """Normal and --target builds. Reject staged files with no build evidence."""
    require(application in ("lexift-next", "lexift-deploy") and binary.name.lower() == application + ".exe"
            and binary.parent.name == "release", "Use the original Cargo release executable")
    matches = []
    for output in binary.parent.glob("build/" + application + "/*/out/" + application.replace("-", "_") + ".exe"):
        if output.samefile(binary) or (
            output.stat().st_size == binary.stat().st_size and sha(output.read_bytes()) == digest
        ):
            matches.append(output.parents[1] / f"fingerprint/bin-{application}.json")
    require(len(matches) == 1, "Expected one unambiguous Cargo artifact for this executable")
    return matches[0]


def fingerprint_number(file: Path) -> int:
    raw = file.with_suffix("").read_text("ascii").strip()
    require(re.fullmatch("[0-9a-f]{16}", raw), "Unknown Cargo fingerprint encoding")
    return int.from_bytes(bytes.fromhex(raw), "little")


def require_production(name: str, features: list[str], local: bool):
    if local or name == "accesskit_windows":
        require(not {"native-tests", "heap-stats", "retirement-stats", "test-support",
                     "pointer-proof", "window-pointer-proof", "prepare-profile", "adapter-profile", "adapter-low-power",
                     "adapter-output"}.intersection(features),
                f"Unexpected diagnostic feature in {name}")
    if name.startswith("gpui"):
        require("test-support" not in features, f"GPUI test support enabled for {name}")


def registry_copy(root: Path, checksum: str, files: list[Path], name: str):
    """Compare actual compile inputs and legal files with the locked archive.

    Cargo's registry source directory can be edited after download. Hashing
    the archive alone would not detect a changed LICENSE in that directory.
    No tar member is extracted onto disk.
    """
    archive = root.parents[2] / "cache" / root.parent.name / (root.name + ".crate")
    require(archive.exists() and sha(archive.read_bytes()) == checksum, f"Registry archive mismatch for {name}")
    selected = {p for p in files if p.is_relative_to(root)}
    selected.update(p for p in root.iterdir() if p.is_file() and not p.name.startswith(".cargo-ok"))
    if name == "libsqlite3-sys":
        selected.add(root/"sqlite3/sqlite3.c")
    if name == "regex-syntax":
        selected.add(root/"src/unicode_tables/LICENSE-UNICODE")
    if name == "tracing-core":
        selected.add(root/"src/spin/LICENSE")
    wanted = {p.relative_to(root.parent).as_posix(): p for p in selected}
    with tarfile.open(archive, mode="r|gz") as book:
        for member in book:
            if member.name not in wanted:
                continue
            origin = wanted.pop(member.name)
            require(member.isfile() and origin.is_file() and member.size == origin.stat().st_size,
                    f"Registry source length mismatch for {name}")
            stream = book.extractfile(member)
            require(stream is not None and stream.read() == origin.read_bytes(),
                    f"Registry source differs from locked archive for {name}")
    require(not wanted, f"Unverified file in registry copy of {name}")


@dataclass
class Package:
    meta: dict
    root: Path
    fingerprint: int
    features: list[str]
    files: list[Path]
    workspace: bool
    checksum: str | None
    source_sha: str | None

    @property
    def key(self):
        return f"{self.meta['name']}-{self.meta['version']}"


class Graph:
    def __init__(self, binary: Path, digest: str, application="lexift-next"):
        fp = find_root(binary, digest, application)
        meta = json.loads(command("cargo", "metadata", "--offline", "--locked",
                                  "--format-version=1", "--filter-platform", TRIPLE))
        workspace = set(meta["workspace_members"])
        manifests = {Path(p["manifest_path"]).parent: p for p in meta["packages"]}
        lock = tomllib.loads((ROOT / "Cargo.lock").read_text("utf-8"))
        checksums = {
            (item["name"], item["version"], item.get("source")): item.get("checksum")
            for item in lock["package"]
        }
        host = binary.parents[2] / "release" if binary.parents[1].name == TRIPLE else binary.parent
        index = defaultdict(list)
        for directory in {binary.parent, host}:
            for file in directory.glob("build/*/*/fingerprint/lib-*.json"):
                tag = file.with_suffix("")
                if tag.exists() and tag.stat().st_size == 16:
                    index[fingerprint_number(file)].append(file)

        self.units = {}
        self.edges = {}
        self.procs = set()
        self.root = load(fp)
        self.fingerprint = fingerprint_number(fp)
        self.static = "+crt-static" in " ".join(self.root["rustflags"])
        require(not json.loads(self.root["features"]), "Application features are not empty")
        seen, todo = set(), [fp]
        while todo:
            node = todo.pop()
            if node in seen:
                continue
            seen.add(node)
            info = load(node)
            output = node.parents[1] / "out"
            package = node.parents[2].name
            if any(output.glob("*.dll")) and not any(output.glob("*.rlib")):
                self.procs.add(package)
                continue
            if node != fp:
                require(any(output.glob("*.rlib")), f"Unclassified Cargo unit {package}")
            require(info["rustc"] == self.root["rustc"] and
                    info["compile_kind"] == self.root["compile_kind"],
                    f"Mixed target/compiler artifacts for {package}")
            files = fileset(output)
            root = next((ancestor for ancestor in files[0].parents if ancestor in manifests), None)
            require(root is not None, f"Unresolved source for {package}")
            manifest = manifests[root]
            name = manifest["name"]
            is_local = manifest["id"] in workspace
            override = None
            if is_local:
                require(root.is_relative_to(ROOT / "crates"), "Unexpected workspace member location")
            elif not manifest.get("source"):
                override = verify_override(name, manifest["version"], root)
            features = json.loads(info["features"])
            require_production(name, features, is_local)
            checksum = checksums.get((name, manifest["version"], manifest.get("source")))
            if manifest.get("source"):
                require(checksum and manifest["source"].startswith("registry+"), f"Unverified package {name}")
                registry_copy(root, checksum, files, name)
            vcs = root / ".cargo_vcs_info.json"
            commit = override["revision"] if override else (load(vcs)["git"]["sha1"] if vcs.is_file() else None)
            unit = Package(manifest, root, fingerprint_number(node), features, files, is_local, checksum, commit)
            require(unit.key not in self.units, f"Ambiguous units for {unit.key}")
            self.units[unit.key] = unit
            downstream = []
            for _, dep_name, _, tag in info["deps"]:
                if dep_name == "build_script_build":
                    continue
                require(len(index[tag]) == 1, f"Missing or ambiguous artifact edge {name} -> {dep_name}")
                todo.append(index[tag][0])
                downstream.append(tag)
            self.edges[unit.key] = downstream

        # An independent target-filtered graph checks the fingerprint reader.
        tree = command("cargo", "tree", "--locked", "--offline", "--target", TRIPLE,
                       "-p", application, "--edges", "normal,no-proc-macro", "--prefix", "none",
                       "--format", "{p}")
        expected = {row.split()[0] + "-" + row.split()[1].removeprefix("v") for row in tree.splitlines()}
        actual = set(self.units)
        if expected != actual:
            # Only package/version tokens. Keep the full Cargo output (which
            # includes developer paths) out of both local and CI reports.
            def sample(items):
                return ", ".join(sorted(key for key in items if re.fullmatch(r"[\w.+-]+", key))[:12])
            raise AuditError(f"Cargo tree and exact release fingerprints disagree for {application}. "
                             f"Tree only ({len(expected-actual)}) {sample(expected-actual)}. "
                             f"Build only ({len(actual-expected)}) {sample(actual-expected)}")
        require(not any("slint" in name.lower() for name in self.units), "Unexpected Slint component")
        by_tag = {pkg.fingerprint: key for key, pkg in self.units.items()}
        self.edges = {k: sorted(by_tag[t] for t in deps if t in by_tag) for k, deps in self.edges.items()}
        self.app = next(p for p in self.units.values() if p.meta["name"] == application)
        self.external = {key: p for key, p in sorted(self.units.items()) if not p.workspace}

    def named(self, name: str) -> Package:
        choices = [p for p in self.external.values() if p.meta["name"] == name]
        require(len(choices) == 1, f"Need one {name} runtime dependency")
        return choices[0]
