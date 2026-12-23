"""Validate the isolated local translation experiment. No generated text is stored."""
import argparse
from copy import deepcopy
from hashlib import sha256
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[2] / "target/m8/model-review"
MANIFEST = "65EC06548149B04C096A120E4A6DA9D4017EA809C91734EA5631E89F96DDC57B"
CASES = ("open copy count version two-lines question technical empty-space "
         "editor delay shortcut progress server tomorrow warning pause").split()
KINDS = ("native", "chat", "responses")
PROFILES = ("legacy", "current")
FIELDS = ("numbers", "units", "layout", "line_count", "punctuation", "script", "terms")


def require(condition, label):
    if not condition:
        raise ValueError(label)


def duration(value):
    return type(value) is int and 0 < value <= 125_000_000


def read(stamp):
    require(re.fullmatch(r"[a-f0-9]{32}", stamp), "session ID")
    folder = ROOT / stamp
    require(folder.is_dir() and folder.resolve() == folder, "session path")
    evidence = {}
    for label in ["session", "exit"] + [f"{p}-{k}" for p in PROFILES for k in KINDS]:
        file = folder / (label + ".json")
        require(file.is_file() and file.resolve() == file and 0 < file.stat().st_size < 128_000, "file")
        data = file.read_bytes()
        evidence[label] = (sha256(data).hexdigest(), json.loads(data))
    return evidence


def evaluate(rows):
    session = rows["session"]
    require(session["cloud"] is False and session["private"] is True and session["manifest"] == MANIFEST
            and re.fullmatch(r"[0-9a-z.-]{3,40}", session["version"])
            and all(re.fullmatch(r"[0-9A-F]{64}", session[k]) for k in ("host_sha256", "server_sha256")),
            "reviewed package and private service")
    require(rows["exit"] == dict(identity_removed=True, stopped=True, stage="done"), "cleanup")
    corpus = {}
    result = {}
    for profile in PROFILES:
        errors, reordered, different = [], [], []
        overall = {k: 0 for k in (*FIELDS, "echo", "carry_over")}
        for kind in KINDS:
            block = rows[f"{profile}-{kind}"]
            require(block["success"] is True and block["protocol"] == kind
                    and block["model"] == "qwen2.5:1.5b" and block["error"] is None, "protocol")
            samples = block["samples"]
            require([s["case"] for s in samples] == CASES * 2 + ["cancel", "retry"], "corpus order")
            for i, item in enumerate(samples):
                name = item["case"]
                if name == "cancel":
                    require(item["cancelled"] is True and item["parts"] == 1
                            and duration(item["total_us"]), "first part cancellation")
                    continue
                q = item["quality"]
                key = "copy" if name == "retry" else name
                require(0 < q["source_chars"] == corpus.setdefault(key, q["source_chars"])
                        and q["output_chars"] > 0 and type(q["digit_order"]) is bool, "text counts")
                require(all(type(q[k]) is bool for k in FIELDS if k != "units")
                        and (type(q["units"]) is bool if key == "count" else q["units"] is None),
                        "quality fields")
                failed = [k for k in FIELDS if q[k] is False]
                if name == "retry":
                    require(not failed and q["digit_order"], "invalid recovery translation")
                    continue
                stream = i >= len(CASES)
                require(item["stream"] is stream and item["delivery"] is True and duration(item["total_us"]),
                        "delivery")
                if stream:
                    require(duration(item["first_us"]) and item["first_us"] <= item["total_us"]
                            and type(item["same_whole"]) is bool, "first part timing")
                    if not item["same_whole"]:
                        different.append((kind, name))
                else:
                    require(item["first_us"] is None and item["same_whole"] is None, "non-stream delivery")
                for k, issue in [("same_source", "echo"), ("same_last", "carry_over")]:
                    require(type(item[k]) is bool, "echo fields")
                    if item[k]:
                        failed.append(issue)
                if not q["digit_order"] and q["numbers"]:
                    reordered.append((kind, name, stream))
                for k in failed:
                    overall[k] += 1
                if failed:
                    errors.append((kind, name, stream, failed))
        result[profile] = dict(cases=len(KINDS) * len(CASES) * 2, flagged=len(errors), counts=overall,
                               failures=errors, reordered=reordered, different=different,
                               cancellation_and_retry=len(KINDS))
    return result


def controls(values):
    passed = []
    for label, path, value in [
        ("cloud", ["session", "cloud"], True),
        ("shutdown", ["exit", "stopped"], False),
        ("wrong model", ["current-chat", "model"], "other"),
        ("failed response", ["legacy-native", "success"], False),
        ("wrong row", ["legacy-native", "samples", 1, "case"], "count"),
        ("source switched", ["current-chat", "samples", 3, "quality", "source_chars"], 300),
        ("missing check", ["current-native", "samples", 2, "quality", "units"], None),
        ("missing delivery", ["current-responses", "samples", 1, "delivery"], False),
        ("stale callback", ["current-responses", "samples", -2, "parts"], 2),
        ("zero duration", ["legacy-chat", "samples", 16, "first_us"], 0),
        ("failed retry", ["current-native", "samples", -1, "quality", "terms"], False),
    ]:
        copy = deepcopy(values)
        target = copy
        for key in path[:-1]:
            target = target[key]
        target[path[-1]] = value
        try:
            evaluate(copy)
        except ValueError:
            passed.append(label)
        else:
            raise ValueError("tamper accepted")
    return len(passed)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stamp")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    files = read(args.stamp)
    values = {key: data for key, (_, data) in files.items()}
    report = dict(status="review", server=values["session"]["version"], results=evaluate(values),
                  digests={key: checksum for key, (checksum, _) in files.items()})
    if args.self_test:
        report["rejected"] = controls(values)
    print(json.dumps(report, allow_nan=False))


if __name__ == "__main__":
    try:
        main()
    except (ValueError, TypeError, OSError, KeyError, IndexError, OverflowError, RecursionError) as e:
        print("Translation evidence rejected", type(e).__name__, file=sys.stderr)
        sys.exit(1)
