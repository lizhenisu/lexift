import copy
import json
import re
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import lm_results as lm


def fixture():
    rows = []
    for route in lm.ROUTES:
        rows.append(dict(kind="selected", route=route, checked=True))
        for streaming in False, True:
            for i, source in enumerate(lm.SOURCES):
                score = {key: True for key in lm.CHECKS}
                score.update(units=True if i == 2 else None, source_chars=len(source), output_chars=8)
                rows.append(dict(kind="sample", route=route, delivery=True, index=i, stream=streaming,
                                 increments=int(streaming), ms=23+i, scores=score))
        rows.append(dict(kind="cancel", route=route, interrupted=True))
        rows.append(dict(kind="recovery", route=route, scores=rows[-8]["scores"].copy()))
        rows.append(dict(kind="complete", route=route))
    return rows


class GuestEvidence(unittest.TestCase):
    def test_source_cases_match_the_frozen_shared_inputs(self):
        root = Path(__file__).resolve().parents[2]
        corpus = root / "crates/translation/tests/local_model/corpus.rs"
        sources = re.findall(r'input: ("[^"]+"),', corpus.read_text(encoding="utf8"))
        self.assertEqual(tuple(json.loads(s) for s in sources[:8]), lm.SOURCES)

    def test_transport_success_does_not_mask_content_misses(self):
        records = fixture()
        records[1]["scores"]["terms"] = False
        records[11]["scores"]["units"] = False
        stats = lm.check(records)
        self.assertEqual(len(stats), 6)
        self.assertEqual(stats[0]["terms"], 7)
        self.assertEqual(stats[1]["units"], 0)
        self.assertEqual(stats[-1]["median_ms"], 26.5)

    def test_missing_repeated_incorrect_or_unapproved_fields(self):
        correct = fixture()
        for broken in [correct[:-1], correct[1:]+correct[:1], correct[:20]*3]:
            with self.assertRaises(ValueError):
                lm.check(broken)
        for index, field, value in [(1, "increments", 1), (9, "increments", 0), (1, "delivery", 1),
                                    (11, "index", 0), (35, "route", "native"), (17, "interrupted", False),
                                    (1, "detail", "unapproved"), (1, "ms", True), (1, "kind", "other"),
                                    (4, "stream", 0), (40, "checked", 1), (59, "kind", "failed")]:
            changed = copy.deepcopy(correct)
            changed[index][field] = value
            with self.assertRaises(ValueError):
                lm.check(changed)
        for key, value in [("terms", 1), ("details", "raw"), ("source_chars", -1),
                           ("units", True), ("output_chars", 0)]:
            changed = copy.deepcopy(correct)
            changed[18]["scores"][key] = value
            with self.assertRaises(ValueError):
                lm.check(changed)
        with self.assertRaises(ValueError):
            lm.unique([("delivery", True), ("delivery", False)])


if __name__ == "__main__":
    unittest.main()
