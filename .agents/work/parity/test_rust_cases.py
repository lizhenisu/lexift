"""Offline controls. All examples use synthetic test names and logs."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import rust_cases as audit


TEXT = """\
| 用例 | 特性 | 测试名 | 局部断言 |
| --- | --- | --- | --- |
| F-01 | 两种 | %s | 受控输入 |
| P-01 | 默认 | %s | 受控结果 |
"""
KEY = "unit/sample/tests::start"
OTHER = "test/suite/tests::finish"
TABLE = TEXT % (chr(96)+KEY+chr(96), chr(96)+OTHER+chr(96))
KNOWN = {"F-01", "P-01"}
LOG = """\
Running unittests src/lib.rs (target/release/deps/sample-0123456789abcdef.exe)
running 2 tests
test tests::start ... ok
test tests::finish ... ignored, synthetic fixture
test result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.1s
"""
TARGETS = {"unit/sample": "sample"}


class CaseTests(unittest.TestCase):
    def test_complete_case_name_and_both_profiles(self):
        links = audit.links(TABLE, KNOWN)
        observations = {"default": {KEY, OTHER}, "all": {KEY}}
        self.assertEqual(audit.evaluate(links, observations), [])
        for altered in [KEY + "_similar", KEY.replace("unit", "test"), KEY.replace("sample", "other")]:
            observations["all"] = {altered}
            self.assertEqual(audit.evaluate(links, observations), [("F-01", "all", KEY)])

    def test_unrecognized_case_target_or_scope(self):
        for wrong in [TABLE+TABLE, TABLE.replace("F-01", "F-02"), TABLE.replace("两种", "任意"),
                      TABLE.replace(OTHER, "suite/test"), TABLE.replace(KEY, KEY+"*"),
                      TABLE.replace("默认", ""), TABLE.replace("受控结果", ""), ""]:
            with self.assertRaises(ValueError):
                audit.links(wrong, KNOWN)

    def test_only_the_named_native_group_is_outside_the_index(self):
        known = KNOWN | {"F-06"}
        summary = "下表为 2 组场景列出 2 处局部断言，对应 2 个具名测试。\n"
        text = summary + TABLE
        self.assertEqual(audit.documented(text, known), audit.links(TABLE, KNOWN))
        for altered in [TABLE, summary+text, text.replace("2 处", "3 处"), text.replace("2 组", "1 组"),
                        text.replace("2 个", "3 个"), text.replace("P-01", "F-06"), text.replace(OTHER, KEY)]:
            with self.assertRaises(ValueError):
                audit.documented(altered, known)
        with self.assertRaises(ValueError):
            audit.documented(text, known | {"N-02"})

    def test_ignored_cannot_cover_a_case(self):
        report = audit.count_suites(LOG, TARGETS)
        self.assertEqual(audit.passing(LOG, TARGETS, report), {KEY})
        missing = audit.evaluate({("P-01", "unit/sample/tests::finish"): ("default",)},
                                 {"default": audit.passing(LOG, TARGETS, report)})
        self.assertEqual(len(missing), 1)
        for damaged in [LOG+LOG, LOG.replace("ignored,", "ok,"), LOG.replace(" ... ok", " ... FAILED"),
                        LOG.replace("tests::finish", "tests::start"), LOG.replace("0 filtered", "1 filtered")]:
            with self.assertRaises(ValueError):
                audit.passing(damaged, TARGETS, report)
        with self.assertRaises(ValueError):
            audit.passing(LOG, TARGETS, {**report, "passed": 2})


if __name__ == "__main__":
    unittest.main()
