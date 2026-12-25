"""Bind a local setup to the checkout used by the build. No external publication."""
from hashlib import file_digest, sha256
import json
from pathlib import Path
import re
import stat
import subprocess
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[2]
SCOPE = (".cargo", ".gitattributes", "Cargo.lock", "Cargo.toml", "LICENSE", "rust-toolchain.toml",
         "assets", "crates", "third_party", "packaging/windows", "scripts/package-windows.ps1",
         "scripts/distribution", "scripts/installation/Native.cs")
SETUP = "Lexift-Next-{}-windows-x86_64-setup.exe"
STAMP = r"[0-9]{8}T[0-9]{6}\.[0-9]{7}Z"
VERSION = r"[0-9]+\.[0-9]+\.[0-9]+(?:-(?:alpha|beta|rc)\.[0-9]+)?"


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def regular(path, folder=False):
    require(path.is_relative_to(ROOT) and ".." not in path.parts, "outside worktree")
    current = ROOT
    for part in path.relative_to(ROOT).parts:
        current /= part
        meta = current.lstat()
        require(not stat.S_ISLNK(meta.st_mode) and
                not getattr(meta, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT,
                "linked input")
        if current != path or folder:
            require(stat.S_ISDIR(meta.st_mode), "missing directory")
        else:
            require(stat.S_ISREG(meta.st_mode) and meta.st_nlink == 1, "ambiguous input")
    return path


def digest(path):
    with regular(path).open("rb") as src:
        return file_digest(src, "sha256").hexdigest().upper()


def write(path, report):
    regular(path.parent, folder=True)
    with path.open("xb") as dest:
        dest.write(json.dumps(report, indent=2, sort_keys=True, allow_nan=False).encode("ascii") + b"\n")


def read(path):
    require(0 < regular(path).stat().st_size <= 65536, "receipt size")
    return json.loads(path.read_bytes())


def git(*args):
    return subprocess.run(("git", "--no-replace-objects", *args), check=True, cwd=ROOT,
                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL).stdout


def fingerprint(paths):
    require(paths and len(paths) == len(set(paths)), "empty or ambiguous inventory")
    state = sha256()
    for name in sorted(paths):
        raw = name.decode("utf-8")
        path = Path(raw)
        require(not path.is_absolute() and "\\" not in raw and ":" not in raw
                and raw == path.as_posix() and ".." not in path.parts
                and any(raw == key or raw.startswith(key + "/") for key in SCOPE)
                and not any(part.lower().startswith(".env") for part in path.parts)
                and path.suffix.lower() not in (".pfx", ".key", ".pem", ".p12"), "unsafe input")
        state.update(name + b"\0" + bytes.fromhex(digest(ROOT / path)))
    return state.hexdigest().upper()


def snapshot():
    commit, tree = git("rev-parse", "HEAD", "HEAD^{tree}").decode("ascii").splitlines()
    require(all(re.fullmatch("[0-9a-f]{40}", value) for value in (commit, tree)), "source revision")
    files = git("ls-files", "--cached", "--others", "--exclude-standard", "-z", "--", *SCOPE)
    require(files.endswith(b"\0"), "source list")
    paths = files[:-1].split(b"\0")
    clean = not git("status", "--porcelain=v1", "-z", "--untracked-files=all", "--", *SCOPE)
    version = tomllib.loads(regular(ROOT/"Cargo.toml").read_text("utf8"))["workspace"]["package"]["version"]
    require(re.fullmatch(VERSION, version), "package version")
    return dict(schema=1, version=version, commit=commit, tree=tree, inputs_clean=clean,
                input_count=len(paths), inputs_sha256=fingerprint(paths))


def bundle(source, directory, name):
    require(name == SETUP.format(source["version"]), "setup name")
    package = directory / name
    expected = digest(package)
    spec = read(directory / (name + ".json"))
    require(spec.get("setup_sha256") == expected and spec.get("product") == "com.lexift.next"
            and spec.get("payload") == "current" and spec.get("version") == source["version"]
            and spec.get("target") == "x86_64-pc-windows-msvc"
            and spec.get("install_mode") == "current-user", "mismatched build metadata")
    checksum = regular(directory / (name + ".sha256"))
    require(checksum.stat().st_size <= 1024 and
            checksum.read_text("ascii").splitlines() == [f"{expected}  {name}"], "checksum record")
    return dict(source=source, setup=name, setup_sha256=expected,
                metadata_sha256=digest(directory/(name+".json")), checksum_sha256=digest(checksum))


def execute(operation, stamp):
    require(re.fullmatch(STAMP, stamp), "build identifier")
    base = regular(ROOT/"target/m7/packaging"/stamp, folder=True)
    original = base/"source-before.json"
    inputs = snapshot()
    if operation == "begin":
        write(original, inputs)
        return
    require(operation in ("seal", "check") and read(original) == inputs, "source drift")
    current = regular(base/"current", folder=True)
    name = SETUP.format(inputs["version"])
    report = bundle(inputs, current, name)
    proof = current / (name + ".source.json")
    if operation == "seal":
        write(proof, report)
    require(read(proof) == report, "source receipt changed")
    print(digest(proof))


if __name__ == "__main__":
    try:
        require(len(sys.argv) == 3, "use begin, seal or check with a build identifier")
        execute(*sys.argv[1:])
    except (ValueError, TypeError, OSError, KeyError, subprocess.SubprocessError) as error:
        # Never emit paths, unknown configuration contents or source filenames.
        message = str(error) if type(error) is ValueError else type(error).__name__
        raise SystemExit("Build identity check failed " + message) from None
