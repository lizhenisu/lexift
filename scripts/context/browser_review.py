"""Recheck the browser test ledger without opening browsers or reading source documents."""
import json
import os
from pathlib import Path
import re
import stat
import sys

ROOT = Path(__file__).resolve().parents[2]
PRODUCTS = ("Google Chrome", "Microsoft Edge")
CASES = ("Article", "Code", "Input", "Textarea", "Empty", "Password", "Focus", "Frames", "Pdf")
REJECT = {"Empty", "Password", "Frames"}
PAIRS = [(lang, dpi) for lang in ("en", "zh") for dpi in (96, 120)]


def require(condition, message):
    if not condition:
        raise ValueError(message)


def unique(fields):
    data = dict(fields)
    require(len(data) == len(fields), "duplicate field")
    return data


def read(stamp, leaf):
    require(re.fullmatch(r"[0-9]{8}T[0-9]{6}\.[0-9]{7}Z", stamp)
            and leaf in ("profiles.jsonl", "checks.jsonl", "session.json", "result.json"), "location")
    path = ROOT
    for part in ("target", "context", stamp, leaf):
        path /= part
        info = path.lstat()
        require(not stat.S_ISLNK(info.st_mode) and
                not getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT, "link")
        if part != leaf:
            require(stat.S_ISDIR(info.st_mode), "invalid directory")
    require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and 0 < info.st_size < 256*1024, "size")
    with path.open("rb") as handle:
        require(os.path.samestat(info, os.fstat(handle.fileno())), "changed")
        raw = handle.read(info.st_size+1)
    require(len(raw) == info.st_size, "short read")
    return [json.loads(line, object_pairs_hook=unique) for line in raw.decode("utf-8").splitlines()]


def fields(data, **values):
    for key, expected in values.items():
        require(type(data.get(key)) is type(expected) and key in data and data[key] == expected, key)


def case_rows(name, product, case):
    phase = 1 if case == "Focus" else 0
    stages = ["launch", "layout", "browser"]
    if case == "Pdf" and product == "Microsoft Edge":
        stages.append("owned-pdf-line")
    for p in range(phase+1):
        tag = name + str(p)
        if case in REJECT:
            stages.extend([tag+"/restricted-after-worker"]*2)
            if case == "Frames":
                stages.append("disjoint-browser-selections")
        else:
            stages.extend([tag+"/"+x for x in ("selection-available", "selected-range", "hidden-again")])
        stages.append(tag)
    stages.append("database/native-after-quit")
    return stages


def check_rows(rows, lang, dpi, case, product, version):
    name = f"native-browser-{case}-"
    require([r["test"] for r in rows] == case_rows(name, product, case), "incomplete event sequence")
    denied = case in REJECT
    fields(rows[0], free_before=True, isolated=True, language=lang, injection="none", background=False)
    fields(rows[1], dpi=dpi)
    fields(rows[2], isolated=True, product=product, version=version, forced_accessibility=False)
    fields(rows[-1], dpi=dpi, locale=lang, private=True, successful_ids=(
        ["app.quit"] if denied else ["context.preview", "app.quit"]))
    samples = []
    last = 0
    for row in rows[3:-1]:
        test = row["test"]
        if test == "owned-pdf-line":
            fields(row, renderer=True, source_dpi=216-dpi, clicks=3)
        elif test == "disjoint-browser-selections":
            fields(row, views=2, copied=False)
        elif "/" not in test:
            away = test == name+"1"
            fields(row, restored=not away, operator_focus_kept=away, exact_range=not denied,
                   source_dpi=216-dpi, panel_dpi=dpi, locale=lang,
                   dom_copy_or_cut_events=None if case == "Pdf" else 0, acquisition_invoked=False)
            require(row["anchor"] in ("renderer", "widget"), "source focus")
            last = 0
        elif "snapshots" in row:
            fields(row, acquisition_invoked=False, preview=False, manual_entry_only=case != "Password")
            require(type(row["observed_ms"]) is int and row["observed_ms"] >= 1650
                    and type(row["snapshots"]) is int and row["snapshots"] >= 3, "insufficient observation")
        else:
            fields(row, locale=lang, dpi=dpi, focused=True)
            observed = row["from_hotkey_ms"]
            require(type(observed) is int and last <= observed, "event clock")
            last = observed
            state = row["verified"]
            fields(state, preview=test.endswith("/selected-range"), feedback=False,
                   selected=["app.settings" if denied else "selection-context.preview"])
            actions = state["rows"]
            require(len(actions) == len(set(actions)) and "app.settings" in actions
                    and ("context.acquire" in actions) == (case in ("Empty", "Frames"))
                    and not any(key.startswith("clipboard-") for key in actions), "unexpected action")
            if denied:
                require(not any(key.startswith("selection-") for key in actions), "restricted selection")
            else:
                require("selection-context.preview" in actions, "missing exact preview")
                if test.endswith("/selection-available"):
                    samples.append(last)
    return samples


def review(digest, stamps):
    require(re.fullmatch("[A-F0-9]{64}", digest), "build digest")
    require(len(stamps) == len(set(stamps)) == len(PRODUCTS)*len(CASES), "incomplete set")
    seen, profiles, versions, durations = set(), set(), {}, {}
    for stamp in stamps:
        meta, = read(stamp, "session.json")
        result, = read(stamp, "result.json")
        case = meta["browser_case"]
        require(case in CASES, "case")
        fields(meta, release_sha256=digest, languages=["en", "zh"], dpis=[96, 120], native_windows=True,
               system_clipboard=False, forced_accessibility=False, synthetic=False, real_ime=False,
               samples=0, selection="Browser", suite="All")
        fields(result, status="passed", released=True, profiles=4)
        owners = read(stamp, "profiles.jsonl")
        require(len(owners) == len(PAIRS), "profiles")
        rows = read(stamp, "checks.jsonl")
        product = rows[2]["product"]
        version = rows[2]["version"]
        require(product in PRODUCTS and (product,case) not in seen, "repeated pairing")
        require(re.fullmatch(r"\d+\.\d+\.\d+\.\d+", version) and
                versions.setdefault(product, version) == version, "browser changed")
        seen.add((product,case))
        size = len(case_rows("x", product, case))
        require(len(rows) == size*4, "extra events")
        for i,(lang,dpi) in enumerate(PAIRS):
            item = owners[i]
            label = f"c{lang}{dpi}"
            require(item["name"] == label and re.fullmatch(label+"-[0-9a-f]{32}", item["id"])
                    and item["id"] not in profiles, "replayed profile")
            profiles.add(item["id"])
            samples = check_rows(rows[size*i:size*(i+1)], lang,dpi,case,product,version)
            durations.setdefault(product, []).extend(samples)
    require(len(profiles) == 72 and all(len(v)==28 for v in durations.values()), "observation count")
    return dict(profiles=len(profiles), versions=versions, selected=56, restricted=24,
                max_observed_ms={name:max(times) for name,times in durations.items()})


if __name__ == "__main__":
    try:
        print(json.dumps(review(sys.argv[1], sys.argv[2:])))
    except (KeyError, ValueError, TypeError, IndexError, OSError) as error:
        reason = str(error) if type(error) is ValueError and re.fullmatch(r"[ a-z_]{1,50}", str(error)) else type(error).__name__
        raise SystemExit("Unverified browser matrix: " + reason) from None
