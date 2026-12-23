"""Run with python -I -B scripts/ocr/test_quality.py [RUN_ID].

With a v1 run ID, also inject faults into transient copies of captured
receipts. The original directory and native binaries remain untouched.
"""
from copy import deepcopy
import json
from pathlib import Path
import re
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import quality as q


class Counters(unittest.TestCase):
    def setUp(self):
        self.labels = [
            dict(file=f"validation-{index}-{size}.png", language=lang, text=label)
            for index, (size, lang, label) in enumerate([
                (24, "mixed", "墨한"), (34, "mixed", "abc 한"), (22, "ko", "한"), (22, "short", "!?"),
            ])
        ]
        cases = [dict(fixture=item["file"], chars=len(item["text"]), edits=0, us=t)
                 for item, t in zip(self.labels, [20, 1, 30, 2])]
        cases[1]["edits"] = 1
        self.reports = {key: dict(cases=deepcopy(cases), groups=q.regroup(cases, self.labels))
                        for key in ("next", "reference", "direct")}

    def test_groups_weight_by_characters_and_overlap(self):
        groups, changes = q.compare(self.reports, self.labels)
        current = groups["next"]
        self.assertEqual(current["all"], dict(images=4, chars=10, edits=1, exact=3,
                                              cer=0.1, median_us=2, p95_us=30))
        self.assertEqual(current["mixed-korean"]["cer"], 1/7)
        self.assertEqual(current["continuous"]["images"], 1)
        self.assertEqual(current["punctuation"]["images"], 1)
        self.assertEqual(current["up-to-three"]["images"], 3)
        self.assertEqual(current["blur22"]["chars"], 3)
        self.assertEqual(len(changes), 1)

    def test_equal_overall_error_can_mask_a_regression(self):
        current = self.reports["next"]
        current["cases"][1]["edits"] = 0
        current["cases"][2]["edits"] = 1
        current["groups"] = q.regroup(current["cases"], self.labels)
        self.assertEqual(current["groups"]["all"], self.reports["reference"]["groups"]["all"])
        with self.assertRaisesRegex(q.Invalid, "individual"):
            q.compare(self.reports, self.labels)

    def test_invalid_case_counters_and_mixed_split(self):
        for key, value in (("edits", False), ("edits", -1), ("edits", 1.5), ("chars", 6),
                           ("chars", 2.0), ("us", 0), ("us", float("inf")), ("us", 2**64),
                           ("fixture", self.labels[1]["file"]), ("fixture", "calibration-1-22.png"),
                           ("unexpected", 1)):
            cases = deepcopy(self.reports["next"]["cases"])
            cases[0][key] = value
            with self.subTest(key=key, value=value), self.assertRaises(q.Invalid):
                q.regroup(cases, self.labels)
        with self.assertRaises(q.Invalid):
            q.regroup(cases[1:], self.labels)

    def test_inconsistent_published_summary(self):
        for group, key in (("continuous", "cer"), ("ko", "exact"), ("all", "median_us"),
                           ("mixed-korean", "chars"), ("blur22", "p95_us")):
            bad = deepcopy(self.reports)
            bad["reference"]["groups"][group][key] += 1
            with self.subTest(group=group, key=key), self.assertRaisesRegex(q.Invalid, "group"):
                q.compare(bad, self.labels)

    def test_matched_engines_still_must_meet_native_limits(self):
        for name, index, edits in (("direct", 1, 3), ("next", 1, 9), ("next", 0, 1)):
            bad = deepcopy(self.reports)
            for engine in (name, "reference"):
                bad[engine]["cases"][index]["edits"] = edits
                bad[engine]["groups"] = q.regroup(bad[engine]["cases"], self.labels)
            with self.subTest(name=name, index=index), self.assertRaisesRegex(q.Invalid, "accuracy"):
                q.compare(bad, self.labels)

    def test_duplicate_json_keys_and_ids(self):
        with self.assertRaises(q.Invalid):
            json.loads('{"edits":1,"edits":0}', object_pairs_hook=q.unique)
        for run in ("", "..", "../" + "0"*32, "f"*31, "x"*32, "a"*32 + "\n"):
            with self.subTest(run=run), self.assertRaises(q.Invalid):
                q.Evidence(run)

    def test_log_requires_a_unique_successful_corpus_run(self):
        receipt = (b"running 1 test\ntest acceptance::corpus ... verified Base bytes=28579850 ms=1\n"
                   b"verified Korean bytes=8332170 ms=2\nverified corpus edits=1 chars=10\n"
                   b"test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out; "
                   b"finished in 1s\nstatus=0\n")
        total = self.reports["next"]["groups"]["all"]
        q.verify_log(receipt, total)
        for bad in (receipt*2, receipt[:-4], receipt.replace(b"edits=1", b"edits=0"),
                    receipt.replace(b"status=0", b"status=1"), receipt.replace(b"ok.", b"FAILED.")):
            with self.assertRaises(q.Invalid):
                q.verify_log(bad, total)


RUN = None
if __name__ == "__main__" and len(sys.argv) > 1 and re.fullmatch("[a-f0-9]{32}", sys.argv[1]):
    RUN = sys.argv.pop(1)


@unittest.skipUnless(RUN, "provide a completed corpus/reference run for file controls")
class Receipts(unittest.TestCase):
    def test_digest_can_bind_a_previous_measurement(self):
        checksum = q.audit(RUN)["inputs_sha256"]
        self.assertEqual(checksum, q.audit(RUN, checksum.upper())["inputs_sha256"])
        with self.assertRaisesRegex(q.Invalid, "digest"):
            q.audit(RUN, "0"*64)

    def test_synthetic_run(self):
        report = q.audit(RUN)
        payload = q.encoded(report)
        self.assertEqual(report["groups"]["next"]["all"]["chars"], 1092)
        for split in ("validation", "calibration"):
            for item in q.Evidence(RUN).load(f"corpus/{split}.json"):
                self.assertNotIn(q.encoded(item["text"]), payload)
        self.assertNotIn(b"\\Users", payload)

    def test_original_inputs_checked(self):
        original = q.Evidence.read
        for target in ("reference/tiles.rs", "models/v1/universal.txt", "corpus/calibration-0-24.png",
                       "corpus/validation-0-34.png", "corpus/tall.txt"):
            def change(reader, name, *args):
                data = original(reader, name, *args)
                return bytes([data[0] ^ 1]) + data[1:] if name == target else data

            method = q.fixtures if target.startswith("corpus/") else q.check_reference
            with self.subTest(target=target), patch.object(q.Evidence, "read", change), self.assertRaises(q.Invalid):
                method(q.Evidence(RUN))

    def test_active_detection_of_mutated_receipts(self):
        original = q.Evidence.load
        for target, update in (
            ("calibration.json", lambda x: x.update(margin=0)),
            ("corpus/calibration.json", lambda x: x[1].update(split="validation")),
            ("corpus/validation.json", lambda x: x[0].update(language="ko")),
            ("direct.json", lambda x: x["cases"].pop()),
            ("benchmark.json", lambda x: x[-1].update(distinct_rows=2)),
            ("reference-times.json", lambda x: x[0].update(warm_max_us=0)),
        ):
            def change(reader, name):
                data = original(reader, name)
                if name == target:
                    update(data)
                return data

            with self.subTest(target=target), patch.object(q.Evidence, "load", change), self.assertRaises(q.Invalid):
                q.audit(RUN)


if __name__ == "__main__":
    unittest.main()
