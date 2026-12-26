"""Read-only replay of all eight timing hosts, their outputs and resource samples."""
import argparse
from contextlib import redirect_stdout
from hashlib import sha256
from importlib.util import module_from_spec, spec_from_file_location
from io import StringIO
import json
from pathlib import Path
import re
import stat

from check_result import reason
from verify import ROOT, require


ARMS = ["reference", "current", "current", "reference"]
DISPLAYS = [96, 120, 120, 96, 96, 120, 120, 96]
FILES = {"setup.json", "recording-timing.jsonl", "host-decode.json", "lifetime-review.json", "result.json"}


def verifier(name):
    spec = spec_from_file_location(name, Path(__file__).with_name(f"host-{name}.py"))
    module = module_from_spec(spec)
    spec.loader.exec_module(module)
    return module.review


def equal(left, right):
    def canonical(value):
        # Timing reports use integer DPI keys before JSON serialization.
        shape = json.loads(json.dumps(value, allow_nan=False))
        return json.dumps(shape, sort_keys=True, separators=(",", ":"), allow_nan=False)
    return canonical(left) == canonical(right)


def fingerprint(value):
    return isinstance(value, str) and re.fullmatch("[0-9A-F]{64}", value)


def run_id(value):
    return isinstance(value, str) and re.fullmatch(r"[0-9]{8}T[0-9]{6}\.[0-9]{7}Z", value)


def checked(path, directory=False):
    info = path.lstat()
    require(not getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT and
            (stat.S_ISDIR(info.st_mode) if directory else stat.S_ISREG(info.st_mode) and info.st_size < 4 << 20),
            "unexpected verification path")
    return path


def contents(path, expected=None):
    data = checked(path).read_bytes()
    require(len(data) < 4 << 20 and (expected is None or sha256(data).hexdigest().upper() == expected),
            "verification file changed")
    return data


def validate(plan, rows, reference, current):
    require(fingerprint(reference) and fingerprint(current) and reference != current, "distinct builds required")
    require(len(rows) == 8 and type(plan["busy_annotation"]) is bool and
            equal(plan, dict(reference=reference, current=current, order=ARMS, dpi=DISPLAYS,
                             cycles=40, busy_annotation=plan["busy_annotation"])), "unpaired plan")
    runs = {"reference": [], "current": []}
    for i, row in enumerate(rows):
        arm = ARMS[i // 2]
        files = row["files"]
        require(set(files) == FILES and all(fingerprint(digest) for digest in files.values()),
                "receipt files")
        require(run_id(row["session"]) and equal(row, dict(index=i+1, arm=arm, dpi=DISPLAYS[i],
                sha256=plan[arm], files=files, session=row["session"])), "receipt ordering")
        runs[arm].append(row["session"])
    require(len(set(runs["current"] + runs["reference"])) == len(rows), "duplicate session")
    return runs


def bind(folder, row, busy):
    data = {name: contents(folder / name, digest) for name, digest in row["files"].items()}
    setup = json.loads(data["setup.json"])
    require(setup["sha256"] == row["sha256"] and setup["dpi"] == row["dpi"] and
            setup["language"] == ("en" if row["dpi"] == 96 else "zh") and
            setup["busy_annotation"] is busy and setup["busy_bindings"] is False and
            setup["cycles"] == 40 and setup["timing_matrix"] is True and setup["scene_proof"] is False and
            setup["source"] == "guarded synthetic rear HWND" and
            setup["audio"] is True and setup["synthetic_input"] == "System", "host profile")
    audit = json.loads(data["lifetime-review.json"])
    require(audit["cycles"] == 40 and audit["sound_cycles"] == 20 and audit["dialog_cancelled"] == 8 and
            audit["manual_trend_review_required"] is True, "missing retirement checks")
    summary = {key: audit[key] for key in ("handles", "threads", "gdi", "user", "windows", "private_bytes",
                                            "working_set_bytes", "gpu_instances", "gpu_committed_bytes")}
    return dict(arm=row["arm"], session=row["session"], dpi=row["dpi"], resources=summary,
                frames=json.loads(data["host-decode.json"])["frames"])


def replay(stamp, reference, current):
    require(run_id(stamp), "series")
    checked(ROOT.parent, True)
    checked(ROOT, True)
    out = checked(checked(ROOT / "series", True) / stamp, True)
    host = checked(ROOT / "host", True)
    names = ["plan.json", *[f"{i}.json" for i in range(1, 9)], "result.json"]
    manifest = [contents(out / name) for name in names]
    plan, *rows, result = [json.loads(blob) for blob in manifest]
    runs = validate(plan, rows, reference, current)
    name = result["report"]
    require(not (out / "failure.json").exists() and fingerprint(result["sha256"]) and
            re.fullmatch(r"timing-both-[0-9]{8}T[0-9]{6}\.[0-9]{6}Z\.json", name) and
            equal(result, dict(report=name, sha256=result["sha256"], sessions=8, status="timing-passed",
                               review_resources=True)), "no completed series")
    folders = [checked(host / row["session"], True) for row in rows]
    path = folders[2] / name
    original = json.loads(contents(path, result["sha256"]))
    output, lifetime, timing = (verifier(role) for role in ("output", "lifetime", "timing"))
    observations = []
    with redirect_stdout(StringIO()):
        for row, folder in zip(rows, folders, strict=True):
            observation = bind(folder, row, plan["busy_annotation"])
            output(row["session"], audit=True)
            lifetime(row["session"], audit=True)
            observations.append(observation)
        recomputed = timing(runs["current"], runs["reference"], write=False)
    require(equal(recomputed, original) and original["summary"]["count"] == 160 and
            original["gates"]["relative"] is True and original["gates"]["status"] == "passed",
            "timing report changed")
    require(equal(observations, [bind(folder, row, plan["busy_annotation"])
                                 for row, folder in zip(rows, folders, strict=True)]), "changed session")
    require(manifest == [contents(out / filename) for filename in names] and
            equal(original, json.loads(contents(path, result["sha256"]))), "changed series")
    return dict(series=stamp, reference=reference, current=current, report_sha256=result["sha256"],
                observations=observations, timing=original["gates"], review_resources=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("series")
    parser.add_argument("--reference", required=True)
    parser.add_argument("--current", required=True)
    options = parser.parse_args()
    try:
        print(json.dumps(replay(options.series, options.reference, options.current), allow_nan=False))
    except Exception as error:
        parser.exit(1, f"Could not verify the full series ({reason(error)})\n")
