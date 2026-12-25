"""No installed runtime, UI or files required."""
from copy import deepcopy
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from endurance import SIZE, summarize


def fixture():
    def sample(n):
        return dict(cpu_100ns=n*100, private=n+100, working=n+50,
                    peak_commit=10000, peak_working=10000, handles=114)
    return [dict(cycle=i, exact=True, characters=7, elapsed_us=150*i, load_us=100, warm_us=20,
                 loaded=sample(2*i), retired=sample(2*i+1)) for i in range(1, SIZE+1)]


class Tests(unittest.TestCase):
    def test_full_report(self):
        report = summarize(fixture(), 7)
        counts = report["series"]["retired"]["private"]
        self.assertEqual(counts["blocks"], [202+200*i for i in range(10)])
        self.assertEqual(counts["late_slope"], 2.0)
        self.assertEqual([counts["last_min"], counts["last_max"]], [1903, 2101])
        self.assertEqual(report["sampled_cpu_ticks"], 199900)
        self.assertEqual(report["warm_us"]["p95"], 20)

    def test_reject_replay_or_mismatched_input(self):
        good = fixture()
        for name, value in [("exact", 1), ("characters", 8), ("cycle", True),
                            ("cycle", 512), ("warm_us", 1000), ("elapsed_us", 0)]:
            source = deepcopy(good)
            source[510][name] = value
            with self.subTest(name=name, value=value), self.assertRaises(ValueError):
                summarize(source, 7)
        for source in [good[:-1], good+[good[0]], good[::-1]]:
            with self.assertRaises(ValueError):
                summarize(source, 7)

    def test_missing_measurements_and_leaking_handles(self):
        for name, value in [("handles", 116), ("private", 0), ("working", 10001),
                            ("cpu_100ns", 90), ("peak_working", 9900), ("peak_commit", -1)]:
            source = fixture()
            source[120]["retired"][name] = value
            with self.subTest(name=name), self.assertRaises(ValueError):
                summarize(source, 7)


if __name__ == "__main__":
    unittest.main()
