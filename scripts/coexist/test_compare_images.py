"""Offline checks for controller identities, late outputs and alpha conversion."""
from copy import deepcopy
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import compare_images as comparison


OLD = "20260101T000001.0000000Z"
NEW = "20260101T000002.0000000Z"
OLD_SHA = "a" * 64
NEW_SHA = "b" * 64
RAW = comparison.associated(comparison.SOURCE)
DIGEST = comparison.digest(RAW)


def fixture():
    common = dict(dpis=[96, 120], languages=["en", "zh"])
    old = {
        "session.json": dict(**common, revision=comparison.COMMIT, installed=False, real_clipboard=False,
                             real_capture=False, legacy_sha256=OLD_SHA, cases=["pin", "editor"]),
        "result.json": dict(status="passed", completed=8),
        "events.jsonl": [],
    }
    new = {
        "session.json": dict(**common, release_sha256=NEW_SHA, synthetic=True, clipboard=False,
                             cases=["sourcePin", "sourceEditor"]),
        "result.json": dict(status="passed", profiles=8, clipboard=False),
        "profiles.jsonl": [],
        "checks.jsonl": [],
    }
    for lang in common["languages"]:
        for dpi in common["dpis"]:
            for mode in old["session.json"]["cases"]:
                i = len(new["profiles.jsonl"])
                stamp = f"{i:032x}"
                state = dict(
                    source=dict(target=mode, lang=lang, dpi=dpi, id=stamp),
                    menu=dict(excluded=17, observed_by_input=True), raster=dict(green=40800),
                    toolbar=dict(dpi=dpi), copied=dict(pixels=96000, rgba=DIGEST))
                state[mode] = dict(dpi=dpi, width=416 if dpi == 96 else 420, height=256 if dpi == 96 else 260)
                state["image-retirement"] = dict(clip_access=False, released=True, legacy_exited=True)
                old["events.jsonl"].extend(dict(order=f"{lang}-{dpi}-{mode}", action=k, checks=v)
                                          for k, v in state.items())
                name = f"p{lang}{dpi}"
                ident = name + "-" + stamp
                new["profiles.jsonl"].append(dict(name=name, id=ident))
                key = f"{lang}-{dpi}-source{mode.title()}/"
                new["checks.jsonl"].append(dict(test=key+"source", dpi=dpi, width=400, height=240,
                    profile=ident, pinned=mode == "pin", source_focused=mode == "pin"))
                for file in "copied", "fixture":
                    new["checks.jsonl"].append(dict(test=key+"delivered", file=file,
                        full_rgba=comparison.digest(comparison.SOURCE), operation="source"))
                new["checks.jsonl"].append(dict(test=key+"retired", destroyed=True, pending_at_hide=False, retired_after_hide_ms=1.0))
                new["checks.jsonl"].append(dict(test=key+"shutdown", closed=True))
    return old, new


class Images(unittest.TestCase):
    def test_decoder(self):
        comparison.SAMPLES.transform("source")
        png = comparison.SAMPLES.fixture()
        expected = comparison.associated(comparison.SOURCE)
        self.assertEqual(comparison.next_pixels(png), expected)
        self.assertNotEqual(comparison.SOURCE, expected)
        for alternate in (png[:-3], b"x"+png[1:], png+b"more"):
            with self.assertRaises(ValueError):
                comparison.next_pixels(alternate)

    def test_cross_checks(self):
        snapshots = fixture()

        def run(data, *, wrong=False):
            def read(folder, name):
                return data[0 if folder.name == OLD else 1][name]

            with patch.object(comparison, "parse", read), \
                 patch.object(comparison, "verify", return_value=dict(pixels=96000, premultiplied_sha256=DIGEST)), \
                 patch.object(comparison, "trusted", return_value=RAW), \
                 patch.object(comparison, "next_pixels", return_value=b"wrong" if wrong else RAW):
                return comparison.compare(OLD, NEW, OLD_SHA, NEW_SHA)

        self.assertEqual(run(snapshots)["matched_pixels"], 768000)
        with self.assertRaisesRegex(RuntimeError, "initial source"):
            run(snapshots, wrong=True)
        for edit in (
            lambda a, b: a["session.json"].update(real_clipboard=True),
            lambda a, b: a["events.jsonl"].pop(),
            lambda a, b: a["events.jsonl"].append(a["events.jsonl"][0]),
            lambda a, b: a["session.json"].update(legacy_sha256="c"*64),
            lambda a, b: a["events.jsonl"][1]["checks"].update(excluded=0),
            lambda a, b: b["profiles.jsonl"].reverse(),
            lambda a, b: b["result.json"].update(status="failed"),
            lambda a, b: b["checks.jsonl"][0].update(width=380),
            lambda a, b: b["checks.jsonl"][-1].update(closed=False),
        ):
            sample = deepcopy(snapshots)
            edit(*sample)
            with self.assertRaises(RuntimeError):
                run(sample)


if __name__ == "__main__":
    unittest.main()
