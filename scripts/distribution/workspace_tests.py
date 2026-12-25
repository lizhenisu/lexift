"""Inventory and independently count default and full-feature Release tests.

No ignored test is executed by this command. Native cases have their own
controlled runners and separate evidence.
"""
import argparse
from collections import Counter
from datetime import datetime, timezone
import json
import os
from pathlib import Path, PurePosixPath
import re
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from source import ROOT, STAMP, digest, regular, require, snapshot, write

DIRECTORY = ROOT / "target/release-checks"
IDENTIFIER = r"[a-zA-Z0-9_]+"
BINARY = re.compile(r"^Running (unittests )?([^(]+) \((.+)\)$")
FOOTER = re.compile(r"test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored; "
                    r"(\d+) measured; (\d+) filtered out; finished in [0-9.]+s")
PROFILES = ("default", "all")


def inventory(metadata):
    members = set(metadata["workspace_members"])
    tests = {}
    packages = set()
    for package in metadata["packages"]:
        if package["id"] not in members:
            continue
        name = package["name"]
        require(re.fullmatch(r"[a-z0-9_-]+", name) and name not in packages, "workspace identity")
        packages.add(name)
        for target in package["targets"]:
            key = target["name"].replace("-", "_")
            require(re.fullmatch(IDENTIFIER, key), "unexpected target")
            kinds = target["kind"]
            suites = []
            if target["test"] and kinds != ["bench"]:
                require(not target.get("required-features"), "explicit feature inventory needed")
                suites.append("test" if kinds == ["test"] else "unit")
            if target["doctest"] and "lib" in kinds:
                suites.append("doc")
            for group in suites:
                label = group + "/" + key
                require(label not in tests, "ambiguous target")
                tests[label] = name
    require(len(packages) == len(members) and len(packages) > 0 and set(tests.values()) == packages,
            "missing workspace package")
    return tests


def target(line):
    if line.startswith("Doc-tests "):
        name = line.removeprefix("Doc-tests ")
        require(re.fullmatch(IDENTIFIER, name), "invalid documentation target")
        return "doc/" + name, None
    match = BINARY.fullmatch(line)
    require(match, "missing test binary")
    path = PurePosixPath(match[3].replace("\\", "/"))
    binary = re.fullmatch(r"([a-zA-Z0-9_]+)-[a-f0-9]{16}(?:\.exe)?", path.name)
    require(binary and "release" in path.parts and ".." not in path.parts, "wrong test profile")
    # Accept the new per-target output layout and Cargo's deps layout.
    if path.parent.name == "out":
        require(path.parents[3].name == "build" and path.parents[4].name == "release",
                "unexpected output directory")
        owner = path.parents[2].name
    else:
        require(path.parent.name == "deps" and path.parents[1].name == "release",
                "unexpected dependencies directory")
        owner = None
    return ("unit/" if match[1] else "test/") + binary[1], owner


def count_suites(text, expected):
    checks = {}
    group = None
    announced = None
    ignored = []
    for raw in text.splitlines():
        line = raw.strip()
        if line.startswith(("Running ", "Doc-tests ")):
            require(group is None, "unterminated test target")
            group, owner = target(line)
            require(group in expected and group not in checks, "unknown or repeated suite")
            require(owner is None or expected[group] == owner, "wrong package")
            cases = {}
            continue
        require(not line.startswith(("error:", "error[", "failures:")), "reported failure")
        if line.startswith("running "):
            start = re.fullmatch(r"running ([0-9]+) tests?", line)
            require(group is not None and announced is None and start, "unexpected test count")
            announced = int(start[1])
        elif line.startswith("test result:"):
            end = FOOTER.fullmatch(line)
            require(group is not None and announced is not None and end, "incomplete test summary")
            counts = Counter(cases.values())
            values = tuple(map(int, end.groups()))
            require(values == (counts["ok"], 0, counts["ignored"], 0, 0) and
                    announced == len(cases), "wrong counts or filtered tests")
            checks[group] = dict(package=expected[group], passed=counts["ok"], ignored=counts["ignored"])
            group = announced = None
        elif line.startswith("test "):
            row = re.fullmatch(r"test (.+) \.\.\. (ok|ignored)(?:, .*)?", line)
            require(group is not None and announced is not None and row, "unknown test result")
            require(row[1] not in cases and len(cases) < announced, "duplicate case")
            cases[row[1]] = row[2]
            if row[2] == "ignored":
                require(re.fullmatch(r"[a-zA-Z0-9_:]+", row[1]), "unsafe ignored name")
                ignored.append(group + "/" + row[1])
    require(group is None and checks.keys() == expected.keys(), "missing targets")
    passed = sum(c["passed"] for c in checks.values())
    require(passed > 0, "no passing tests")
    return dict(passed=passed, ignored=sorted(ignored), suites=checks)


def read(path, limit=2 << 20):
    require(0 < regular(path).stat().st_size <= limit, "unexpected artifact size")
    return path.read_bytes().decode("utf-8-sig")


def layout():
    payload = subprocess.run(
        ["cargo", "metadata", "--locked", "--offline", "--no-deps", "--format-version", "1"],
        check=True, cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    return inventory(json.loads(payload.stdout))


def report(folder, previous, packages):
    stamps = json.loads(read(folder / "invocation.json"))
    require(stamps["source"] == previous and set(stamps["exit"]) == set(PROFILES),
            "source changed during tests")
    require(set(stamps["logs"]) == set(PROFILES), "missing log")
    result = {}
    for name in PROFILES:
        path = folder / (name + ".log")
        code = stamps["exit"][name]
        require(type(code) is int and code == 0 and stamps["logs"][name] == digest(path),
                "failed command or changed log")
        result[name] = count_suites(read(path), packages)
    return dict(source=previous, profiles=result, logs=stamps["logs"], timestamp=folder.name,
                native_verified=False, ignored_executed=False)


def run(jobs):
    regular(ROOT/"target", folder=True)
    DIRECTORY.mkdir(exist_ok=True)
    regular(DIRECTORY, folder=True)
    folder = DIRECTORY / datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S.%f0Z")
    folder.mkdir()
    regular(folder, folder=True)
    print("Evidence target/release-checks/" + folder.name, flush=True)
    before, packages = snapshot(), layout()
    write(folder/"source.json", before)
    results = dict(source=before, exit={}, logs={}, jobs=jobs)
    env = dict(os.environ, CARGO_TARGET_DIR=str(ROOT/"target"), CARGO_TERM_COLOR="never")
    for name in PROFILES:
        args = ["cargo", "test", "--workspace", "--offline", "--locked", "--release", "-j", str(jobs)]
        if name == "all":
            args.append("--all-features")
        path = folder / (name + ".log")
        with path.open("xb") as dest:
            status = subprocess.run(args, cwd=ROOT, env=env, stdout=dest, stderr=subprocess.STDOUT)
        results["exit"][name] = status.returncode
        results["logs"][name] = digest(path)
        print(name, "exit", status.returncode, flush=True)
        if status.returncode:
            write(folder/"invocation.json", results)
            raise ValueError("Cargo test failure")
    write(folder/"invocation.json", results)
    require(before == snapshot() and packages == layout(), "build changed")
    write(folder/"report.json", report(folder, before, packages))
    return folder.name


def check(stamp):
    require(re.fullmatch(STAMP, stamp), "case ID")
    folder = regular(DIRECTORY / stamp, folder=True)
    current = snapshot()
    require(current == json.loads(read(folder/"source.json")), "different checkout")
    verified = report(folder, current, layout())
    path = folder/"report.json"
    require(verified == json.loads(read(path)), "changed summary")
    for name, result in verified["profiles"].items():
        print(name, "targets", len(result["suites"]), "passed", result["passed"],
              "ignored", len(result["ignored"]))
    print("Report SHA256", digest(path))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    command = parser.add_subparsers(dest="mode", required=True)
    launch = command.add_parser("run")
    launch.add_argument("--jobs", type=int, choices=range(1, 5), default=2)
    command.add_parser("check").add_argument("stamp")
    options = parser.parse_args()
    try:
        check(run(options.jobs) if options.mode == "run" else options.stamp)
    except (ValueError, KeyError, TypeError, AttributeError, OSError, IndexError,
            RecursionError, subprocess.SubprocessError) as error:
        message = str(error) if type(error) is ValueError else type(error).__name__
        parser.exit(1, "Release verification failed " + message + "\n")
