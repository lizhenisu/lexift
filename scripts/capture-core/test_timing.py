"""Synthetic timings with exact ranks and deliberately broken evidence."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from timing import DRAWING, EXPORT, summarize


def fixture(spec):
    for key, (warm, n) in spec.items():
        samples = ",".join(map(str, range(n, 0, -1)))
        yield (f"cpu_only={key} warmups={warm} runs={n} first_ns={n} twice_median_ns={n+1} "
               f"p95_ns={n*95//100} max_ns={n} samples_ns={samples}")


class Tests(unittest.TestCase):
    def test_one_based_and_even(self):
        for spec in (DRAWING, EXPORT):
            rows = summarize(fixture(spec), spec)
            for name, (_, count) in spec.items():
                self.assertEqual(rows[name]["median_us"], (count+1)/2000)
                self.assertEqual(rows[name]["p95_us"], {20: .019, 40: .038, 240: .228}[count])

    def test_legacy_or_changed_summaries(self):
        for key, old, wrong in [("p95", "38", "39"), ("first", "40", "1"), ("twice_median", "41", "42"),
                                ("max", "40", "39"), ("samples", "40,39", "39,40")]:
            rows = list(fixture(EXPORT))
            rows[0] = rows[0].replace(key+"_ns="+old, key+"_ns="+wrong)
            with self.subTest(key=key), self.assertRaises(ValueError):
                summarize(rows, EXPORT)

    def test_incomplete_or_duplicate(self):
        rows = list(fixture(DRAWING))
        for bad in (rows[:-1], rows+rows[:1], [rows[0][:-2], *rows[1:]], list(fixture(EXPORT))):
            with self.assertRaises(ValueError):
                summarize(bad, DRAWING)


if __name__ == "__main__":
    unittest.main()
