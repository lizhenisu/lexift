"""Offline review of one Windows v1 corpus + reference.ps1 run.

    python -I -B scripts/ocr/quality.py RUN_ID [--json] [--expect INPUTS_SHA256]

Uses only the synthetic fixture tree. Edit distances were computed in the
native processes, which discard recognized text and calibration token scores.
This audit checks their receipts and independently reconstructs every group.
The fixed corpus fingerprint includes the two fonts' rasterization on the
reference machine. Review a new fixture baseline before using different PNGs.
"""
import argparse
from collections import defaultdict
import hashlib
import json
from pathlib import Path
import re
import stat
import sys


ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT / "crates/ocr/src"
LAYOUTS = {"one": 1, "ten": 10, "twenty-eight": 28, "variable": 10, "tall": 46, "repeated": 21}
SIZES = {24: "clear24", 34: "clear34", 22: "blur22"}
# CALIBRATION + VALIDATION in validate-ocr-auto.py at 93921ed and generate.py.
SPLIT = "db290a832630084565dfa60de65ed32d7c026348f9e03cf31c634085d94f9ca4"
# Same 114 PNGs in six reference runs. Text files use LF between rows.
IMAGES = "32ffeed774f505e01a8d17a6161513b9d3374dafd789210ca8fe8a1a401a5106"
LABELS = "b05d35bc51d39947706b7d167fa5c3304bb195685398bfdd7435cdce641d2ec6"


class Invalid(ValueError):
    """Safe diagnostic independent of the contents or location of a run."""


def require(condition, reason):
    if not condition:
        raise Invalid(reason)


def unique(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, "duplicate JSON field")
        result[key] = value
    return result


def sha(data):
    return hashlib.sha256(data).hexdigest()


def encoded(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False).encode("ascii")


def digest(entries):
    return sha("".join(f"{name}:{value}\n" for name, value in sorted(entries.items())).encode())


class Evidence:
    def __init__(self, run):
        require(re.fullmatch("[0-9a-f]{32}", run), "expected a 32-digit lowercase OCR run ID")
        self.home = ROOT / "target/m9/ocr" / run
        self.hashes = {}

    def read(self, name, limit=256 * 1024):
        path = ROOT
        for part in (self.home / name).relative_to(ROOT).parts:
            require(part != "..", "invalid evidence location")
            path /= part
            info = path.lstat()
            flags = getattr(info, "st_file_attributes", 0)
            require(not (flags & stat.FILE_ATTRIBUTE_REPARSE_POINT or stat.S_ISLNK(info.st_mode)),
                    "linked evidence refused")
        require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and 0 < info.st_size <= limit,
                "unexpected evidence file")
        with path.open("rb") as stream:
            data = stream.read(info.st_size + 1)
        require(len(data) == info.st_size, "evidence size changed")
        checksum = sha(data)
        require(self.hashes.setdefault(name, checksum) == checksum, "evidence changed during audit")
        return data

    def load(self, name):
        return json.loads(self.read(name), object_pairs_hook=unique)


def check_reference(evidence):
    # Keep reference.ps1 as the single list of pinned legacy source hashes.
    reference = Path(__file__).with_name("reference.ps1").read_text(encoding="utf-8")
    pins = unique(re.findall(r"'([\w.\-]+)'='([0-9A-F]{64})'", reference))
    require(set(pins) == {"assets.json", "korean-assets.json", "calibration.json", "tiles.rs",
                          "recognition.rs", "model_policy.rs", "inference.rs"}, "reference pins changed")
    for name, checksum in pins.items():
        data = evidence.read("reference/" + name).replace(b"\r\n", b"\n")
        require(sha(data) == checksum.lower(), "legacy source mismatch")
        if name.endswith(".json"):
            require(data == (SOURCE / name).read_bytes().replace(b"\r\n", b"\n"),
                    "resource or calibration definitions differ")
    for name, original in (("main.rs", Path(__file__).with_name("reference.rs")),
                           ("metrics.rs", SOURCE / "acceptance/metrics.rs")):
        require(evidence.read("reference/" + name).replace(b"\r\n", b"\n") ==
                original.read_bytes().replace(b"\r\n", b"\n"), "comparator or counters changed")

    fixed = evidence.load("reference/calibration.json")
    for name, key in (("assets.json", "resource_sha256"),
                      ("korean-assets.json", "korean_resource_sha256")):
        pack = evidence.load("reference/" + name)
        require(pack["sha256"] == fixed[key], "calibration resource mismatch")
        archive = {"name": pack["url"].split("/")[-1], "bytes": pack["bytes"], "sha256": pack["sha256"]}
        for folder, entries in (("packages", [archive]), ("models/" + pack["version"], pack["files"])):
            for entry in entries:
                data = evidence.read(folder + "/" + entry["name"], entry["bytes"])
                require(sha(data) == entry["sha256"] and len(data) == entry["bytes"],
                        "resource checksum mismatch")
    expected = {"count": fixed["calibration_images"], "tables": 2, "batch_equivalence": [1, 2, 4],
                "errors": fixed["calibration_edit_errors"], "minimum": round(fixed["minimum"] * 100),
                "margin": round(fixed["margin"] * 100)}
    require(encoded(evidence.load("calibration.json")) == encoded(expected), "calibration mismatch")
    return expected


def fixtures(evidence):
    labels = {}
    images = {}
    holdout = []
    for split, count in (("calibration", 17), ("validation", 19)):
        rows = evidence.load(f"corpus/{split}.json")
        require(len(rows) == count * len(SIZES), "incomplete split")
        samples = []
        for i in range(count):
            first = rows[i * len(SIZES)]
            text, language = first["text"], first["language"]
            samples.append((language, text))
            for j, size in enumerate(SIZES):
                name = f"{split}-{i}-{size}.png"
                row = rows[i * len(SIZES) + j]
                require(row == dict(file=name, split=split, language=language, text=text),
                        "wrong fixture identity, order or label")
                images[name] = sha(evidence.read("corpus/" + name))
                if split == "validation":
                    holdout.append(row)
        labels[split.upper()] = samples
    require(sha(encoded(labels)) == SPLIT, "fixed labels or split changed")
    require(not ({s for _, s in labels["CALIBRATION"]} & {s for _, s in labels["VALIDATION"]}),
            "label leakage between splits")
    layouts = {}
    for key in LAYOUTS:
        images[key + ".png"] = sha(evidence.read(f"corpus/{key}.png"))
        layouts[key + ".txt"] = evidence.read(f"corpus/{key}.txt")
    require(digest(images) == IMAGES, "fixture rasterization or content changed")
    require(digest({k: sha(v) for k, v in layouts.items()}) == LABELS, "layout labels changed")
    return holdout, {k: layouts[k + ".txt"].decode("utf-8") for k in LAYOUTS}


def categories(row):
    text = row["text"]
    yield "all"
    yield row["language"]
    yield SIZES[int(row["file"].removesuffix(".png").split("-")[-1])]
    if row["language"] == "mixed" and any(0xAC00 <= ord(c) <= 0xD7AF for c in text):
        yield "mixed-korean"
        if not any(c.isspace() for c in text):
            yield "continuous"
    if all(not c.isalnum() and not c.isspace() for c in text):
        yield "punctuation"
    if len(text) <= 3:
        yield "up-to-three"


def integer(n, minimum=0):
    return type(n) is int and minimum <= n < 2**64


def stats(cases):
    # The native receipts use the lower middle and nearest-rank P95.
    times = sorted(c["us"] for c in cases)
    n = len(cases)
    chars = sum(c["chars"] for c in cases)
    edits = sum(c["edits"] for c in cases)
    return dict(images=n, chars=chars, edits=edits, cer=edits/chars,
                exact=sum(c["edits"] == 0 for c in cases), median_us=times[(n - 1) // 2],
                p95_us=times[(95*n + 99) // 100 - 1])


def regroup(cases, holdout):
    require(type(cases) is list and len(cases) == len(holdout), "incomplete holdout")
    bins = defaultdict(list)
    for item, row in zip(cases, holdout):
        require(set(item) == {"fixture", "us", "edits", "chars"} and item["fixture"] == row["file"],
                "unknown, duplicated or misplaced fixture")
        require(integer(item["edits"]) and integer(item["us"], 1) and
                integer(item["chars"], 1) and item["chars"] == len(row["text"]), "invalid case counters")
        for key in categories(row):
            bins[key].append(item)
    return {key: stats(entries) for key, entries in bins.items()}


def compare(reports, holdout):
    groups = {}
    for pipeline, report in reports.items():
        require(set(report) == {"groups", "cases"}, "unexpected metrics")
        groups[pipeline] = regroup(report["cases"], holdout)
        require(encoded(report["groups"]) == encoded(groups[pipeline]), "published group mismatch")
    differences = []
    for i, row in enumerate(holdout):
        edits = {p: r["cases"][i]["edits"] for p, r in reports.items()}
        require(edits["next"] <= edits["reference"], "individual holdout regression")
        if any(edits.values()):
            differences.append({"fixture": row["file"], **edits})
    require(groups["next"]["all"]["edits"] <= 8 and groups["direct"]["all"]["edits"] <= 2 and
            groups["next"]["continuous"]["edits"] == 0, "native accuracy bound exceeded")
    return groups, differences


def layouts(rows, labels):
    require(type(rows) is list and len(rows) == len(LAYOUTS), "incomplete layouts")
    for row, (key, count) in zip(rows, LAYOUTS.items()):
        require(set(row) == {"id", "chars", "width", "height", "distinct_rows", "edits", "rows",
                             "expected_rows", "edits_without_whitespace", "reload_us", "warm_median_us",
                             "warm_max_us"} and row["id"] == key, "invalid layout ID or fields")
        require(all(integer(n) for k, n in row.items() if k != "id") and row["width"] == 520 and
                row["height"] == 12 + 52 * count and row["chars"] == len(labels[key]) and
                row["expected_rows"] == row["rows"] == count and 0 < row["distinct_rows"] <= count and
                row["reload_us"] > 0 and 0 < row["warm_median_us"] <= row["warm_max_us"] and
                row["edits_without_whitespace"] <= row["edits"], "inconsistent layout counters")
        if not row["edits"]:
            require(row["distinct_rows"] == len(set(labels[key].splitlines())), "row diversity mismatch")
    return rows


def verify_log(raw, total):
    lines = raw.decode("utf-8-sig").splitlines()
    require(len(lines) == 6 and lines[0] == "running 1 test" and
            re.fullmatch(r"test acceptance::corpus \.\.\. verified Base bytes=28579850 ms=[0-9]+", lines[1]) and
            re.fullmatch(r"verified Korean bytes=8332170 ms=[0-9]+", lines[2]) and
            lines[3] == f"verified corpus edits={total['edits']} chars={total['chars']}" and
            re.fullmatch(r"test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; "
                         r"[0-9]+ filtered out; finished in [0-9]+(?:\.[0-9]+)?s", lines[4]) and
            lines[5] == "status=0", "missing or failed native corpus run")


def audit(run, expected=None):
    evidence = Evidence(run)
    calibration = check_reference(evidence)
    holdout, labels = fixtures(evidence)
    reports = {p: evidence.load(p + ".json") for p in ("next", "direct", "reference")}
    groups, differences = compare(reports, holdout)
    verify_log(evidence.read("corpus.log"), groups["next"]["all"])
    current = layouts(evidence.load("benchmark.json"), labels)
    previous = layouts(evidence.load("reference-times.json"), labels)
    require(all(r["edits"] == 0 for r in current), "layout recognition regression")
    checksum = digest(evidence.hashes)
    if expected is not None:
        require(expected.lower() == checksum, "inputs differ from the specified run digest")
    return dict(run=run, review="offline", inputs_sha256=checksum,
                calibration_receipt=calibration, groups=groups, nonzero_cases=differences,
                layouts={"next": current, "reference": previous},
                limitations=["Native edit counts only. No recognized text or token traces.",
                             "Font size 22 and blur coincide. Groups overlap.",
                             "Timing samples are descriptive. No desktop or installer coverage."])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run")
    parser.add_argument("--expect", metavar="INPUTS_SHA256", help="recheck an existing evidence digest")
    parser.add_argument("--json", action="store_true", help="print all metrics, without labels or OCR text")
    args = parser.parse_args()
    try:
        result = audit(args.run, args.expect)
    except Invalid as error:
        print(f"OCR review failed: {error}", file=sys.stderr)
        return 1
    except (OSError, ValueError, KeyError, TypeError, IndexError, RecursionError):
        print("OCR review failed: missing or malformed evidence", file=sys.stderr)
        return 1
    if args.json:
        print(json.dumps(result, allow_nan=False, indent=2, sort_keys=True))
    else:
        print("Verified 51 calibration and 57 validation fixtures, 6 layouts and both resource sets")
        for pipeline, groups in result["groups"].items():
            row = groups["all"]
            print(f"{pipeline} {row['edits']}/{row['chars']} CER {row['cer']:.3%}, "
                  f"{row['exact']}/{row['images']} exact")
        print("No individual edit-count regression against the legacy engine")
        print("Inputs SHA256", result["inputs_sha256"])
    return 0


if __name__ == "__main__":
    sys.exit(main())
