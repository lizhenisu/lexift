"""Offline controls only. No model, compiled host, sockets or evidence files."""
from hashlib import sha256
import json
from pathlib import Path
import re
import runpy
from types import SimpleNamespace


HERE = Path(__file__).resolve().parent
Q = SimpleNamespace(**runpy.run_path(str(HERE / "quality.py")))
RUST = HERE.parents[1] / "crates/translation"


def digest(text):
    return sha256(text.encode()).hexdigest()


def fixtures():
    # Independent metadata from the checked-in synthetic literals. A change
    # to templates or cases requires a deliberate review of the frozen pins.
    driver = (RUST / "tests/local_model.rs").read_text(encoding="utf8")
    corpus = (RUST / "tests/local_model/corpus.rs").read_text(encoding="utf8")
    holdout = (RUST / "tests/local_model/holdout.rs").read_text(encoding="utf8")
    profiles = driver + (RUST / "tests/local_model/experiment.rs").read_text(encoding="utf8")
    profiles += (RUST / "src/model.rs").read_text(encoding="utf8")
    names = ("LEGACY_PROMPT", "DEFAULT_TRANSLATION_PROMPT", "ORDERED", "LAYOUT")
    for name, checksum in zip(names, Q.PROMPTS.values(), strict=True):
        expression = re.search(r"const " + name + r": &str = (.*?);", profiles, re.S)[1]
        template = "".join(json.loads(s) for s in re.findall(r'"(?:[^"\\]|\\.)*"', expression))
        Q.require(digest(template) == checksum, "template pin")
    cases = re.findall(r'id: "([^"]+)",\s+english: (true|false),\s+input: ("[^"]+"),', corpus + holdout)
    Q.require([name for name, _, _ in cases] == Q.CASES + Q.HOLDOUT, "fixture order")
    for label, english, raw in cases:
        sample = json.loads(raw)
        tokens = [x for x in re.split(r"[^a-zA-Z0-9+]", sample)
                  if sum(c.isupper() for c in x) >= 2 and ("+" in x or x.upper() == x)]
        numbers = list(re.finditer(r"[0-9]+(?:\.[0-9]+)*", sample))
        units = sum(bool(re.match(r"\s*(?:seconds?|秒钟|秒|minutes?|分钟|files?|个文件|份文件|文件|pages?|页|mb|兆字节|%|％)",
                                  sample[m.end():], re.I)) for m in numbers)
        target = "en-US" if english == "true" else "zh-CN"
        lines = sample.split("\n")
        yield label, target, digest(sample), len(sample), len(lines), lines.count(""), len(numbers), units, len(tokens)


def synthetic(expanded):
    rows = {
        "session": dict(host_sha256="A" * 64, server_sha256="B" * 64, version="0.0.0",
                        private=True, cloud=False, manifest=Q.MANIFEST),
        "exit": dict(stage="done", stopped=True, identity_removed=True),
    }
    inputs = list(fixtures())
    if expanded:
        rows["session"]["experiment"] = Q.EXPERIMENT
    else:
        inputs = inputs[:len(Q.CASES)]

    def sample(info, repeat, automatic):
        label, target, pin, length, lines, blanks, numbers, units, tokens = info
        stream = automatic or repeat
        quality = dict.fromkeys(Q.FIELDS, True)
        quality.update(source_chars=length, output_chars=length+5, digit_order=True,
                       units=True if label == "count" else None)
        row = dict(case=label, stream=stream, total_us=12, first_us=4 if stream else None,
                   same_source=False, same_last=False, delivery=True, quality=quality,
                   same_whole=True if repeat and not automatic else None)
        if expanded:
            audit = dict.fromkeys(Q.LINE_FIELDS, True)
            audit.update(row_order=True, source_lines=lines, output_lines=lines,
                         source_blanks=blanks, output_blanks=blanks, number_count=numbers,
                         unit_count=units, technical_count=tokens)
            source = "auto" if automatic else ("zh-CN" if target == "en-US" else "en-US")
            row.update(audit=audit, source_sha256=pin, source=source, target=target)
            if automatic:
                row["same_first_run"] = True if repeat else None
        return row

    for profile in (Q.PROMPTS if expanded else Q.PROFILES):
        for kind in Q.KINDS:
            fixed = [sample(info, repeat, False) for repeat in (False, True) for info in inputs]
            fixed.append(dict(case="cancel", cancelled=True, total_us=10, parts=1))
            fixed.append(dict(case="retry", quality=fixed[1]["quality"].copy()))
            block = dict(model="qwen2.5:1.5b", success=True, protocol=kind, samples=fixed, error=None)
            if expanded:
                auto = [sample(info, repeat, True) for repeat in (False, True) for info in inputs]
                block["experiment"] = dict(version=Q.EXPERIMENT, profile=profile,
                                           prompt_sha256=Q.PROMPTS[profile], automatic=auto)
            rows[f"{profile}-{kind}"] = block
    return rows


def main():
    original = synthetic(False)
    Q.require(Q.review(original)["current"]["cases"] == 96, "original matrix")
    Q.require(Q.controls(original) == 12, "original controls")
    rows = synthetic(True)
    Q.require(Q.controls(rows, True) == 25, "expanded controls")
    joined = rows["current-native"]["samples"][12]
    joined["quality"].update(layout=False, line_count=False)
    joined["audit"].update(dict.fromkeys((*Q.LINE_FIELDS, "row_order")))
    joined["audit"]["output_lines"] = 1
    changed = rows["ordered-chat"]["experiment"]["automatic"][-1]
    changed["same_first_run"] = False
    changed["audit"]["row_units"] = False
    reordered = rows["layout-responses"]["samples"][2]
    reordered["audit"]["row_order"] = False
    reordered["quality"]["digit_order"] = False
    report = Q.review(rows, True)
    fixed, auto = report["fixed"], report["automatic"]
    Q.require(fixed["profiles"]["current"]["groups"]["original"]["layout"] == 1, "merged row")
    Q.require(fixed["against_current"]["ordered"]["original"]["cleared_flags"] ==
              [("native", "server", False)], "cleared regression")
    Q.require(auto["against_current"]["ordered"]["holdout"]["new_flags"] ==
              [("chat", "cache", 2)], "new regression")
    Q.require(auto["profiles"]["ordered"]["different"] == [("chat", "cache")], "sampling spread")
    Q.require(fixed["profiles"]["layout"]["reordered"] == [("responses", "count", False)]
              and not fixed["profiles"]["layout"]["flagged"], "word order")
    for candidate in Q.KINDS:
        rows["ordered-" + candidate]["samples"][-1]["quality"].update(terms=False)
    for operation in (Q.review, Q.controls):
        try:
            operation(rows, True)
        except Q.RecoveryFailure as failure:
            Q.require(failure.failures == [("ordered", kind, ["terms"]) for kind in Q.KINDS],
                      "all recovery failures retained")
            profiles = failure.report["fixed"]["profiles"]
            Q.require(profiles["ordered"]["cancellation_and_retry"] == 0
                      and profiles["current"]["cancellation_and_retry"] == 3, "failed recovery count")
            Q.require(failure.report["automatic"] == auto, "automatic diagnostics lost")
        else:
            raise ValueError("recovery credited")
    rows["layout-responses"]["experiment"]["automatic"][-1]["delivery"] = False
    try:
        Q.review(rows, True)
    except Q.RecoveryFailure:
        raise ValueError("invalid receipts reported")
    except ValueError as issue:
        Q.require(str(issue) == "delivery", "structural error attribution")
    else:
        raise ValueError("late error ignored")
    print("Synthetic controls passed (12 baseline, 25 experiment, failed retries and late errors). "
          "No local service exercised.")


if __name__ == "__main__":
    main()
