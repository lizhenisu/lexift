"""Recheck synthetic identities, geometry and text-free crop diagnostics."""
import argparse
from collections import defaultdict
import json
from pathlib import Path
import runpy
import struct
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
Q = SimpleNamespace(**runpy.run_path(str(HERE / "quality.py")))
L = SimpleNamespace(**runpy.run_path(str(HERE / "line_cases.py")))
require = Q.require
SPEC = "bcdd92a1a38e196fc25b7c72960923c7ecb7f694aea37567781c4acba791904c"
# Fingerprints include all 60 PNGs and cases.json in the named split.
# They intentionally reject a font or rasterizer change on another host.
RASTERS = {
    "dev": "a4c2a437fed18c20414080c1b3631f4822d8e1249a38db484468caf43bce3d03",
    "check": "40db469179c6cf122b233022714d20811fe3b57db9a6bb72ab1d88670126ccc2",
}
PATHS = ("product", "whole", "whole_primary", "whole_korean", "crop_primary",
         "crop_korean", "crop_joined", "crop_spaced", "rebuilt")
META = {"fixture", "sha256", "size", "detected", "boxes", "chars", "expected", "same_as_product"}


def categories(text):
    values = [0] * 5
    for ch in text:
        i = (0 if ch.isspace() else 1 if ch.isascii() and ch.isalnum() else
             2 if "\uac00" <= ch <= "\ud7a3" else 3 if "\u3400" <= ch <= "\u9fff" else 4)
        values[i] += 1
    return values


def cases():
    specs = {s: list(L.specification(s)) for s in ("dev", "check")}
    require(Q.sha(Q.encoded(specs)) == SPEC, "specification changed")
    seen = set()
    for split in specs.values():
        phrases = {item["text"] for item, _ in split}
        require(len(split) == 60 and len(phrases) == 20 and not seen.intersection(phrases), "split overlap")
        seen.update(phrases)
    return specs


def natural(n):
    return type(n) is int and 0 <= n < 65536


def validate(result, expected, digest, size):
    require(type(result) is dict and set(result) == META.union(PATHS), "fields")
    count = len(expected["text"])
    require(result["fixture"] == expected["file"] and result["sha256"] == digest and
            natural(result["chars"]) and result["chars"] == count, "identity")
    require(result["size"] == list(size) and all(map(natural, result["size"])) and
            1 <= size[0] <= 1600 and 1 <= size[1] <= 192, "extent")
    require(natural(result["detected"]) and type(result["boxes"]) is list and
            len(result["boxes"]) <= result["detected"] <= 128 and
            bool(result["boxes"]) == bool(result["detected"]), "geometry")
    for box in result["boxes"]:
        require(type(box) is list and len(box) == 4 and all(map(natural, box)) and
                box[0] < box[2] <= size[0] and box[1] < box[3] <= size[1], "crop")
    source = categories(expected["text"])
    correct = {"edits": 0, "compact_edits": 0, "categories": source}
    require(Q.encoded(result["expected"]) == Q.encoded(correct), "reference")
    for route in PATHS:
        m = result[route]
        require(type(m) is dict and m.keys() == correct.keys() and natural(m["edits"]) and
                natural(m["compact_edits"]) and type(m["categories"]) is list and
                len(m["categories"]) == 5 and all(map(natural, m["categories"])), "metrics")
        counts = m["categories"]
        for drop, key in ((0, "edits"), (1, "compact_edits")):
            delta = [b-a for a, b in zip(source[drop:], counts[drop:], strict=True)]
            lower = max(sum(max(n, 0) for n in delta), sum(max(-n, 0) for n in delta))
            require(lower <= m[key] <= max(sum(source[drop:]), sum(counts[drop:])), "edit bounds")
        require(m["compact_edits"] <= m["edits"] <= m["compact_edits"] + source[0] + counts[0],
                "space accounting")
    same = result["same_as_product"]
    require(type(same) is bool and (not same or result["rebuilt"] == result["product"]), "reconstruction")
    if not result["boxes"]:
        require(all(sum(result[k]["categories"]) == 0 for k in ("crop_joined", "crop_spaced", "rebuilt")),
                "empty layout")


def summary(rows):
    metrics = {}
    for route in PATHS:
        counts = [r[route] for r in rows]
        metrics[route] = dict(edits=sum(c["edits"] for c in counts),
                              compact=sum(c["compact_edits"] for c in counts),
                              exact=sum(c["edits"] == 0 for c in counts))
    return dict(images=len(rows), chars=sum(r["chars"] for r in rows),
                split_boxes=sum(len(r["boxes"]) > 1 for r in rows),
                matched=sum(r["same_as_product"] for r in rows), routes=metrics)


def check_supplement(hashes, split):
    subset = {name: value for name, value in hashes.items() if name.startswith("lines/")}
    require(len(subset) == 61 and Q.digest(subset) == RASTERS[split], "supplement rasters changed")


def analyze(run, split):
    extras = cases()[split]
    e = Q.Evidence(run)
    Q.fixtures(e)
    expected = e.load("corpus/" + ("validation" if split == "check" else "calibration") + ".json")
    extra = e.load("lines/cases.json")
    require(extra == [row for row, _ in extras], "supplement changed")
    all_old = {r["text"] for group in ("validation", "calibration") for r in e.load(f"corpus/{group}.json")}
    require(not any(r["text"] in all_old for r in extra), "reused label")
    results = json.loads(e.read("crops.json", 2 << 20), object_pairs_hook=Q.unique)
    require(results.keys() == {"split", "cases"} and results["split"] == split and
            len(results["cases"]) == len(expected)+len(extra), "incomplete case list")
    verdict = "crop_review" if split == "check" else "crop_diagnostics"
    log = e.read(verdict+".log").decode("utf-8-sig")
    require(log.splitlines()[-1] == "status=0" and "test result: ok. 1 passed; 0 failed;" in log,
            "incomplete native run")
    groups, profiles, seen = defaultdict(list), [], set()
    for row, data in zip([*expected, *extra], results["cases"], strict=True):
        new = row["split"] == split
        folder = "lines" if new else "corpus"
        source = e.read(folder + "/" + row["file"])
        require(source[:8] == b"\x89PNG\r\n\x1a\n" and source[12:16] == b"IHDR", "image header")
        digest = Q.sha(source)
        require(digest not in seen, "duplicate image")
        seen.add(digest)
        validate(data, row, digest, struct.unpack(">II", source[16:24]))
        groups[folder].append(data)
        groups[folder+"/"+row["language"]].append(data)
        if new:
            groups["style/"+row["file"][-5]].append(data)
        profiles.append({k: data[k] for k in ("fixture", "sha256", "size", "detected", "boxes", *PATHS)})
    check_supplement(e.hashes, split)
    return dict(split=split, inputs=Q.digest({k:v for k,v in e.hashes.items() if k.endswith(".png")}),
                results=Q.digest(e.hashes), groups={k:summary(v) for k,v in groups.items()}, cases=profiles)


def compare(reference, current):
    require(reference["inputs"] == current["inputs"] and reference["split"] == current["split"], "unpaired inputs")
    diffs = []
    compact = []
    for a, b in zip(reference["cases"], current["cases"], strict=True):
        require(a["fixture"] == b["fixture"] and a["sha256"] == b["sha256"], "changed source")
        diff = b["product"]["edits"] - a["product"]["edits"]
        if diff:
            diffs.append(dict(fixture=a["fixture"], change=diff))
        without_spaces = b["product"]["compact_edits"] - a["product"]["compact_edits"]
        if without_spaces:
            compact.append(dict(fixture=a["fixture"], change=without_spaces))
    return dict(rows=diffs, improved=sum(x["change"] < 0 for x in diffs),
                regressed=sum(x["change"] > 0 for x in diffs), non_space=compact,
                non_space_regressed=sum(x["change"] > 0 for x in compact))


if __name__ == "__main__":
    options = argparse.ArgumentParser(description=__doc__)
    options.add_argument("run")
    options.add_argument("--split", required=True, choices=("dev","check"))
    options.add_argument("--baseline")
    args = options.parse_args()
    try:
        output = analyze(args.run, args.split)
        if args.baseline:
            require(args.baseline != args.run, "self comparison")
            output["change"] = compare(analyze(args.baseline, args.split), output)
        print(json.dumps(output, separators=(",", ":"), allow_nan=False))
    except (ValueError, TypeError, OSError, KeyError, IndexError, RecursionError, AttributeError, struct.error):
        options.exit(1, "Inconsistent OCR geometry diagnostics\n")
