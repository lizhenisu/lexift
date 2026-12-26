"""Match named Rust assertions against a verified pair of Release logs.

No cargo tests, GUI or clipboard actions are run. The native and product
acceptance matrices remain independent of this check.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[2] / "scripts/distribution"))
from source import digest, regular, require, snapshot, STAMP
from workspace_tests import check, count_suites, DIRECTORY, layout, PROFILES, read, target


LABELS = {"两种": ("default", "all"), "默认": ("default",), "全部": ("all",)}
CASE = re.compile(r"[FPTOSANIRVHW]-[0-9]{2}")
TEST = re.compile(r"(?:unit|test)/[a-zA-Z0-9_]+/(?:[a-zA-Z0-9_]+::)*[a-zA-Z0-9_]+")


def inventory():
    cases = set()
    for path in sorted(HERE.glob("[0-9][0-9]-*.md")):
        for row in read(path).splitlines():
            if item := re.match(r"^\| ([A-Z]-[0-9]+) \|", row):
                key = item[1]
                require(CASE.fullmatch(key) and key not in cases, "invalid or duplicate case")
                cases.add(key)
    require(len(cases) > 0, "empty inventory")
    return cases


def links(text, known):
    items = {}
    for line in text.splitlines():
        if not line.startswith("|") or line.startswith(("| 用例 |", "| ---")):
            continue
        fields = [part.strip() for part in line.split("|")]
        require(len(fields) == 6 and not fields[0] and not fields[-1], "malformed mapping")
        case, label, code, statement = fields[1:5]
        require(case in known and label in LABELS and statement, "invalid case or build scope")
        path = code[1:-1]
        require(code == chr(96) + path + chr(96) and TEST.fullmatch(path), "invalid Rust test ID")
        require((case, path) not in items, "repeated mapping")
        items[case, path] = LABELS[label]
    require(items, "empty mapping")
    return items


def documented(text, known):
    items = links(text, known)
    mapped = {key for key, _ in items}
    require(known - mapped == {"F-06"}, "unexpected Rust coverage gap or misplaced native measurement")
    counts = re.findall(r"下表为 ([0-9]+) 组场景列出 ([0-9]+) 处局部断言，对应 ([0-9]+) 个具名测试。", text)
    expected = (str(len(mapped)), str(len(items)), str(len({name for _, name in items})))
    require(counts == [expected], "mapping counts do not match the selected assertions")
    return items


def passing(log, targets, receipt):
    """Use the entire matching suite and case name. Never count ignored cases."""
    require(count_suites(log, targets) == receipt, "inconsistent test totals")
    passed = set()
    group = None
    for raw in log.splitlines():
        line = raw.strip()
        if line.startswith(("Running ", "Doc-tests ")):
            group, _ = target(line)
        elif line.startswith("test result:"):
            group = None
        elif group is not None and (row := re.fullmatch(r"test (.+) \.\.\. ok", line)):
            token = group + "/" + row[1]
            require(token not in passed, "duplicate test ID")
            passed.add(token)
    require(len(passed) == receipt["passed"], "missing test names")
    return passed


def evaluate(items, observations):
    missing = []
    for (case, path), profiles in items.items():
        for profile in profiles:
            if path not in observations[profile]:
                missing.append((case, profile, path))
    return missing


def verify(stamp):
    known = inventory()
    path = HERE / "automated.md"
    mapping = read(path)
    items = documented(mapping, known)
    require(re.fullmatch(STAMP, stamp), "invalid Release test ID")
    folder = regular(DIRECTORY / stamp, folder=True)
    original = read(folder / "report.json")
    check(stamp)
    report = json.loads(original)
    require(report["timestamp"] == stamp and report["native_verified"] is False and
            report["ignored_executed"] is False, "invalid Release test type")
    current = layout()
    names = {}
    for profile in PROFILES:
        file = regular(folder / (profile + ".log"))
        require(file.stat().st_size <= 2 << 20, "oversized test input")
        raw = file.read_bytes()
        require(sha256(raw).hexdigest().upper() == report["logs"][profile], "changed log")
        names[profile] = passing(raw.decode("utf-8-sig"), current, report["profiles"][profile])
    missing = evaluate(items, names)
    for case, profile, name in missing:
        print("Not verified", case, profile, name)
    require(not missing, "one or more selected tests did not pass")
    require(known == inventory() and mapping == read(path) and original == read(folder / "report.json") and
            report["source"] == snapshot(), "changed mapping, report or source")
    linked = {case for case, _ in items}
    print("Mapping SHA256", digest(path))
    print("Build inputs clean", report["source"]["inputs_clean"])
    print("Rust test links", len(items), "with", len(linked), "of", len(known), "case groups represented")
    print("No direct assertion selected", *sorted(known - linked))
    print("Neither native coverage nor product acceptance is inferred.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stamp")
    try:
        verify(parser.parse_args().stamp)
    except (ValueError, KeyError, TypeError, AttributeError, OSError, IndexError,
            RecursionError, subprocess.SubprocessError) as error:
        message = str(error) if type(error) is ValueError else type(error).__name__
        parser.exit(1, "Test linkage failed " + message + "\n")
