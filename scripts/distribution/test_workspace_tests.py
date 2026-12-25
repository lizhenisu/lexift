"""No Cargo build, network or desktop interaction."""
from copy import deepcopy
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from workspace_tests import count_suites, inventory, target

SAMPLE = """\
     Running unittests src/lib.rs (target/release/build/example/a198441233509abc/out/example-a198441233509abc.exe)
running 2 tests
test parser::basic ... ok
test boundary ... ignored, requires a controlled environment
test result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.10s
   Doc-tests example
running 0 tests
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
"""
METADATA = dict(workspace_members=["p"], packages=[
    dict(id="p", name="example", targets=[
        dict(name="example", kind=["lib"], test=True, doctest=True),
        dict(name="chart", kind=["example"], test=False, doctest=False),
    ])
])


class Tests(unittest.TestCase):
    def test_counts_and_names(self):
        result = count_suites(SAMPLE, inventory(METADATA))
        self.assertEqual(result["passed"], 1)
        self.assertEqual(result["ignored"], ["unit/example/boundary"])
        self.assertEqual(len(result["suites"]), 2)

    def test_unreported_or_ambiguous_targets(self):
        for mode in ("omit", "duplicate", "features", "absent"):
            data = deepcopy(METADATA)
            targets = data["packages"][0]["targets"]
            if mode == "omit":
                targets.clear()
            elif mode == "duplicate":
                targets.append(targets[0])
            elif mode == "features":
                targets[0]["required-features"] = ["opt-in"]
            else:
                data["workspace_members"].append("second")
            with self.subTest(mode=mode), self.assertRaises(ValueError):
                inventory(data)

    def test_binary_layout(self):
        self.assertEqual(target("Running tests/lines.rs (target/release/deps/lines-1902100234023261.exe)"),
                         ("test/lines", None))
        sample = SAMPLE.splitlines()[0].strip().replace("/", "\\")
        self.assertEqual(target(sample), ("unit/example", "example"))
        for wrong in (sample.replace("release", "debug"), sample.replace("out", "elsewhere"),
                      sample.replace("build", ".."), "Running exe (/tmp.exe)"):
            with self.assertRaises(ValueError):
                target(wrong)

    def test_truncation_replay_and_missing_documentation(self):
        for text in (SAMPLE+SAMPLE, SAMPLE.split("Doc-tests")[0], SAMPLE.split("test result:")[0],
                     SAMPLE.replace("Doc-tests example", "Doc-tests missing"),
                     SAMPLE.replace("build/example", "build/other"),
                     SAMPLE.replace("test boundary", "test parser::basic")):
            with self.assertRaises(ValueError):
                count_suites(text, inventory(METADATA))

    def test_filtered_measurements_failures_and_unaccounted_ignores(self):
        for old, new in (("running 2", "running 1"), ("1 ignored", "0 ignored"),
                         ("0 filtered", "1 filtered"), ("0 measured", "1 measured"),
                         ("0 failed", "1 failed"), (" ... ok", " ... FAILED"),
                         ("test boundary", "test unsafe/path"), ("test result: ok", "test result: FAILED")):
            with self.subTest(replaced=old), self.assertRaises(ValueError):
                count_suites(SAMPLE.replace(old, new), inventory(METADATA))


if __name__ == "__main__":
    unittest.main()
