"""Check read-only scene observations. No screen captures or recordings are needed."""
import argparse
import itertools
import json
import re

from verify import ROOT, require


ENDINGS = ("Finish", "PreviewRetry", "SourceClosed")
CELLS = set(itertools.product(("en", "zh"), (96, 120), ENDINGS))
CONTROLS = [f"record-{part}" for part in ("audio", "cancel", "drag", "drawing", "start", "timer", "video")]


def required_phases(ending):
    phases = [
        ("initial", "Original"), ("selection", "Hidden"), ("preparation-failed", "Hidden"),
        ("retry", "Borrowed"), ("drawing", "Borrowed"), ("pointer", "Borrowed"), ("cancel", "Hidden"),
        ("reopened", "Borrowed"), ("countdown-cancel", "Borrowed"), ("running", "Borrowed"),
        ("paused", "Borrowed"), ("resumed", "Borrowed"), ("preview", "Hidden"),
    ]
    if ending == "PreviewRetry":
        phases.append(("preview-retry", "Hidden"))
    return phases + [("restored", "Original")]


def same(actual, expected):
    # JSON integers and booleans must not be interchangeable.
    return json.dumps(actual, sort_keys=True) == json.dumps(expected, sort_keys=True)


def check_case(setup, result, scene, events, decisions, sha):
    cell = (result["language"], result["dpi"], result["termination"])
    lang, dpi, ending = cell
    require(cell in CELLS and same(result, {
        "language": lang, "dpi": dpi, "termination": ending, "scope": "read-only recording scene",
        "native_window_policy": True, "monitor_composition": "not covered", "pins": 4,
        "video_published": False, "status": "passed", "source": "guarded synthetic rear HWND",
        "desktop_ink_pixels": "not measured",
    }), "unexpected scene scope or result")
    require(setup["language"] == lang and setup["dpi"] == dpi and setup["sha256"] == sha and
            re.fullmatch(r"[0-9a-f]{32}", setup["profile"]) and setup["audio"] is False,
            "different run configuration")
    compositor = "ink_affinity" in setup
    require(not compositor or same(setup["ink_affinity"], 17), "incorrect ink capture affinity")
    require(same(scene, [
        dict(phase=phase, state=state, inactive=True, user_hidden=True, original_band=True, owners=4,
             **({"ink_affinity": 17} if compositor and state == "Borrowed" else {}))
        for phase, state in required_phases(ending)
    ]), "missing or incorrect owner, visibility or z-order observation")
    require(same(events, [
        dict(step="ready", dpi=dpi, controls=CONTROLS),
        dict(step="draw", plane=17, tools=17, bar=17, tools_hidden=True, undo=True,
             **({"ink": 17} if compositor else {})),
        dict(step="pointer", click=1, drag=2, wheel=4),
        dict(step="discard", separate_ink=True, source_unchanged=True, via="Button"),
        dict(step="cancelled countdown", passive=True, writer=False, keys=False),
    ]), "missing input, separation or countdown evidence")
    require(len(decisions) == 1 and decisions[0]["id"] == "video-discard" and
            decisions[0]["focused"] is True, "missing focused discard")
    return cell, setup["profile"], len(scene), compositor


def inspect(stamp, sha):
    require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp, flags=re.ASCII), "invalid run id")
    folder = ROOT / "host" / stamp
    require(folder.resolve().parent == (ROOT / "host").resolve() and
            all(p.is_file() and not p.is_symlink() and p.suffix in (".json", ".jsonl")
                for p in folder.iterdir()), "unexpected file in scene report")

    def one(name):
        return json.loads((folder / f"{name}.json").read_text(encoding="utf-8-sig"))

    def many(name):
        return [json.loads(line) for line in
                (folder / f"{name}.jsonl").read_text(encoding="utf-8-sig").splitlines()]

    return check_case(one("setup"), one("result"), many("scene"), many("review"), many("decision"), sha)


def review(rows):
    require(len(rows) == len(CELLS) and {r[0] for r in rows} == CELLS and
            len({r[1] for r in rows}) == len(rows), "incomplete coverage or shared profile")
    policies = {r[3] if len(r) == 4 else False for r in rows}
    require(len(policies) == 1, "mixed recording layer contracts")
    return {"runs": len(rows), "observations": sum(r[2] for r in rows),
            "scope": "native window policy and input only", "monitor_composition": "not covered",
            "ink_affinity": 17 if policies.pop() else "legacy"}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--sha256", required=True)
    parser.add_argument("runs", nargs=len(CELLS))
    args = parser.parse_args()
    require(re.fullmatch("[0-9A-F]{64}", args.sha256), "invalid expected digest")
    print(json.dumps(review([inspect(stamp, args.sha256) for stamp in args.runs])))


if __name__ == "__main__":
    main()
