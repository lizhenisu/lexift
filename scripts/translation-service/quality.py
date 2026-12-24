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
HOLDOUT = "archive preview queue timer export devices ranges cache".split()
EXPERIMENT = "lines-v1"
PROMPTS = {
    "legacy":  "276c30684cbb75411831d0e5e3ee80f0e979a1d55128cb49729c56f9c7932d22",
    "current": "72dfb5cfc1acaff0832cf5cc5e1532491e93bbc74b55ee1a1cd1399fc64e8b36",
    "ordered": "e4e9e80ccc728cb909b838439f0c190afe4406b9f9e034d010ad733324d50a88",
    "layout":  "8c87ea5c4aefb57eec4d946bcad21554c19024db03faa75a61765762fbfe7c7c",
}
# Pin the ordered IDs, targets, source digests, sizes, line/blank counts,
# numbers, units and technical token counts separately from the test binary.
CORPUS = "0879b97c44696fd3daa43edfdec82036b627a44f7761bbe2c66edb4196a33b2d"
LINE_FIELDS = ("row_terms", "row_script", "row_ends", "row_numbers", "row_units", "row_technical")
SOURCE_COUNTS = ("source_lines", "source_blanks", "number_count", "unit_count", "technical_count")


def require(condition, label):
    if not condition:
        raise ValueError(label)


def duration(value):
    return type(value) is int and 0 < value <= 125_000_000


def read(stamp, expanded=False):
    require(re.fullmatch(r"[a-f0-9]{32}", stamp), "session ID")
    folder = ROOT / stamp
    require(folder.is_dir() and folder.resolve() == folder, "session path")
    evidence = {}
    profiles = PROMPTS if expanded else PROFILES
    names = ["session", "exit"] + [f"{p}-{k}" for p in profiles for k in KINDS]
    if expanded:
        require({f.stem for f in folder.glob("*.json")} == set(names), "unexpected session reports")
    for label in names:
        file = folder / (label + ".json")
        limit = 256_000 if expanded else 128_000
        require(file.is_file() and file.resolve() == file and 0 < file.stat().st_size < limit, "file")
        data = file.read_bytes()
        evidence[label] = (sha256(data).hexdigest(), json.loads(data))
    return evidence


def audit(item, automatic, identities):
    q, line = item["quality"], item["audit"]
    target = item["target"]
    require(target in ("zh-CN", "en-US") and item["source"] == (
        "auto" if automatic else "en-US" if target == "zh-CN" else "zh-CN"), "request languages")
    require(re.fullmatch(r"[0-9a-f]{64}", item["source_sha256"]), "input stamp")
    require(set(line) == {*SOURCE_COUNTS, *LINE_FIELDS, "row_order", "output_lines", "output_blanks"},
            "line evidence fields")
    require(all(type(line[k]) is int and line[k] >= 0
                for k in (*SOURCE_COUNTS, "output_lines", "output_blanks"))
            and 0 <= line["output_blanks"] < line["output_lines"] <= q["output_chars"] + 1,
            "line counts")
    require(all(type(line[k]) is bool if q["layout"] else line[k] is None
                for k in (*LINE_FIELDS, "row_order")), "unaligned row checks")
    if q["layout"]:
        require(line["source_lines"] == line["output_lines"] and
                line["source_blanks"] == line["output_blanks"], "false layout claim")
        require(not line["row_units"] or line["row_numbers"], "number-unit implication")
        require(not line["row_order"] or line["row_numbers"], "number order implication")
    identities.append([item["case"], target, item["source_sha256"], q["source_chars"],
                       *(line[k] for k in SOURCE_COUNTS)])
    return [k for k in LINE_FIELDS if line[k] is False]


class RecoveryFailure(ValueError):
    """Structurally complete receipts, but at least one retry failed quality."""

    def __init__(self, report, failures):
        super().__init__("invalid recovery translation")
        self.report = report
        self.failures = failures


def _evaluate(rows, *, expanded=False, automatic=False):
    session = rows["session"]
    require(session["cloud"] is False and session["private"] is True and session["manifest"] == MANIFEST
            and re.fullmatch(r"[0-9a-z.-]{3,40}", session["version"])
            and all(re.fullmatch(r"[0-9A-F]{64}", session[k]) for k in ("host_sha256", "server_sha256")),
            "reviewed package and private service")
    require(rows["exit"] == dict(identity_removed=True, stopped=True, stage="done"), "cleanup")
    require(session.get("experiment") == (EXPERIMENT if expanded else None), "matrix selection")
    profiles = PROMPTS if expanded else PROFILES
    cases = CASES + HOLDOUT if expanded else CASES
    require(set(rows) == {"session", "exit"} | {f"{p}-{k}" for p in profiles for k in KINDS},
            "profile coverage")
    corpus = {}
    result = {}
    for profile in profiles:
        errors, reordered, different, retries = [], [], [], []
        diagnostics = []
        marks = {"original": [], "holdout": []}
        overall = {k: 0 for k in (*FIELDS, "echo", "carry_over")}
        for kind in KINDS:
            block = rows[f"{profile}-{kind}"]
            require(block["success"] is True and block["protocol"] == kind
                    and block["model"] == "qwen2.5:1.5b" and block["error"] is None, "protocol")
            if expanded:
                experiment = block["experiment"]
                require(experiment["version"] == EXPERIMENT and experiment["profile"] == profile
                        and experiment["prompt_sha256"] == PROMPTS[profile], "template or profile")
            else:
                require("experiment" not in block, "mixed report types")
            samples = experiment["automatic"] if automatic else block["samples"]
            schedule = cases * 2 + ([] if automatic else ["cancel", "retry"])
            require([s["case"] for s in samples] == schedule, "corpus order")
            identities = []
            for i, item in enumerate(samples):
                name = item["case"]
                if name == "cancel":
                    require(item["cancelled"] is True and type(item["parts"]) is int and item["parts"] == 1
                            and duration(item["total_us"]), "first part cancellation")
                    continue
                q = item["quality"]
                key = "copy" if name == "retry" else name
                require(type(q["source_chars"]) is int and type(q["output_chars"]) is int
                        and 0 < q["source_chars"] == corpus.setdefault(key, q["source_chars"])
                        and q["output_chars"] > 0 and type(q["digit_order"]) is bool, "text counts")
                require(all(type(q[k]) is bool for k in FIELDS if k != "units")
                        and (type(q["units"]) is bool if key == "count" else q["units"] is None),
                        "quality fields")
                failed = [k for k in FIELDS if q[k] is False]
                if name == "retry":
                    if not q["digit_order"]:
                        failed.append("digit_order")
                    if failed:
                        retries.append((kind, failed))
                    continue
                repeated = i >= len(cases)
                stream = automatic or repeated
                require(item["stream"] is stream and item["delivery"] is True and duration(item["total_us"]),
                        "delivery")
                if automatic:
                    require(duration(item["first_us"]) and item["first_us"] <= item["total_us"]
                            and item["same_whole"] is None
                            and (type(item["same_first_run"]) is bool if repeated
                                 else item["same_first_run"] is None), "default streaming pass")
                    if item["same_first_run"] is False:
                        different.append((kind, name))
                elif stream:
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
                run = 1 + int(repeated) if automatic else stream
                if expanded:
                    extra = audit(item, automatic, identities)
                    if extra:
                        diagnostics.append((kind, name, run, extra))
                    group = "holdout" if name in HOLDOUT else "original"
                    marks[group].append((kind, name, run, failed, extra))
                if ((not q["digit_order"] and q["numbers"]) or
                        (expanded and item["audit"]["row_numbers"] and not item["audit"]["row_order"])):
                    reordered.append((kind, name, run))
                for k in failed:
                    overall[k] += 1
                if failed:
                    errors.append((kind, name, run, failed))
            if expanded:
                for start in (0, len(cases)):
                    schema = json.dumps(identities[start:start + len(cases)], separators=(",", ":"))
                    require(sha256(schema.encode()).hexdigest() == CORPUS, "changed input or measurement")
        result[profile] = dict(cases=len(KINDS) * len(cases) * 2, flagged=len(errors), counts=overall,
                               failures=errors, reordered=reordered, different=different,
                               cancellation_and_retry=0 if automatic else len(KINDS) - len(retries),
                               retry_failures=retries)
        if expanded:
            result[profile].update(line_failures=diagnostics,
                                   groups={key: summary(group) for key, group in marks.items()})
    return result


def summary(entries):
    return {
        "cases": len(entries),
        "original_flags": sum(bool(e[3]) for e in entries),
        "layout": sum("layout" in e[3] for e in entries),
        "aligned": sum("layout" not in e[3] for e in entries),
        "extra_by_field": {key: sum(key in e[4] for e in entries) for key in LINE_FIELDS},
        "any_flag": sum(bool(e[3] or e[4]) for e in entries),
    }


def paired(reference, alternative):
    def flagged(group, current):
        rows = current["failures"] + current["line_failures"]
        return {(route, case, run) for route, case, run, issues in rows if case in group and issues}

    pairs = {}
    for label, cases in (("original", CASES), ("holdout", HOLDOUT)):
        before, after = flagged(cases, reference), flagged(cases, alternative)
        pairs[label] = dict(new_flags=sorted(after - before), cleared_flags=sorted(before - after),
                            still_flagged=len(before & after))
    return pairs


def review(values, expanded=False):
    if not expanded:
        report = _evaluate(values)
        check_recovery(report, report)
        return report
    results = {}
    for lane in ("fixed", "automatic"):
        reports = _evaluate(values, expanded=True, automatic=lane == "automatic")
        results[lane] = {
            "profiles": reports,
            "against_current": {name: paired(reports["current"], data)
                                for name, data in reports.items() if name != "current"},
        }
    check_recovery(results, results["fixed"]["profiles"])
    return results


def check_recovery(report, profiles):
    failures = [(name, kind, issues) for name, entry in profiles.items()
                for kind, issues in entry["retry_failures"]]
    if failures:
        raise RecoveryFailure(report, failures)


def controls(values, expanded=False):
    # A pre-existing failure must never earn credit for detecting mutations.
    review(values, expanded)
    passed = []
    attempts = [
        ("cloud", ["session", "cloud"], True),
        ("shutdown", ["exit", "stopped"], False),
        ("wrong model", ["current-chat", "model"], "other"),
        ("failed response", ["legacy-native", "success"], False),
        ("wrong row", ["legacy-native", "samples", 1, "case"], "count"),
        ("source switched", ["current-chat", "samples", 3, "quality", "source_chars"], 300),
        ("missing check", ["current-native", "samples", 2, "quality", "units"], None),
        ("missing delivery", ["current-responses", "samples", 1, "delivery"], False),
        ("stale callback", ["current-responses", "samples", -2, "parts"], 2),
        ("non-numeric part count", ["current-native", "samples", -2, "parts"], True),
        ("zero duration", ["legacy-chat", "samples", -3, "first_us"], 0),
        ("failed retry", ["current-native", "samples", -1, "quality", "terms"], False),
    ]
    if expanded:
        auto = ["layout-native", "experiment", "automatic"]
        attempts.extend([
            ("mode", ["session", "experiment"], "other"),
            ("template", ["ordered-chat", "experiment", "prompt_sha256"], PROMPTS["current"]),
            ("profile", ["layout-responses", "experiment", "profile"], "ordered"),
            ("input digest", ["ordered-chat", "samples", 22, "source_sha256"], "1" * 64),
            ("source selection", [*auto, 0, "source"], "zh-CN"),
            ("default stream", [*auto, 16, "stream"], False),
            ("repeated pass", [*auto, -1, "same_first_run"], None),
            ("line checks", [*auto, 22, "audit", "row_terms"], "true"),
            ("unit coverage", [*auto, 18, "audit", "unit_count"], 0),
            ("term coverage", [*auto, 20, "audit", "technical_count"], 0),
            ("blank rows", [*auto, 21, "audit", "source_blanks"], 0),
            ("line count", [*auto, 17, "audit", "output_lines"], 0),
            ("target switched", [*auto, 17, "target"], "en-US"),
        ])
    for label, path, value in attempts:
        copy = deepcopy(values)
        target = copy
        for key in path[:-1]:
            target = target[key]
        require(type(target[path[-1]]) is not type(value) or target[path[-1]] != value,
                "ineffective mutation")
        target[path[-1]] = value
        try:
            review(copy, expanded)
        except ValueError:
            passed.append(label)
        else:
            raise ValueError("tamper accepted")
    return len(passed)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stamp")
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--experiment", action="store_true")
    args = parser.parse_args()
    files = read(args.stamp, args.experiment)
    values = {key: data for key, (_, data) in files.items()}
    report = dict(status="review", server=values["session"]["version"],
                  digests={key: checksum for key, (checksum, _) in files.items()})
    if args.experiment:
        report.update(experiment=EXPERIMENT, prompt_sha256=PROMPTS, corpus_sha256=CORPUS)
    try:
        report["results"] = review(values, args.experiment)
    except RecoveryFailure as failure:
        report.update(status="failed", results=failure.report, recovery_failures=failure.failures)
        print(json.dumps(report, allow_nan=False))
        sys.exit(2)
    if args.self_test:
        report["rejected"] = controls(values, args.experiment)
    print(json.dumps(report, allow_nan=False))


if __name__ == "__main__":
    try:
        main()
    except (ValueError, TypeError, OSError, KeyError, IndexError, OverflowError, RecursionError) as e:
        print("Translation evidence rejected", type(e).__name__, file=sys.stderr)
        sys.exit(1)
