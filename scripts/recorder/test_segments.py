"""Controller clock checks use made-up times, never desktop capture."""
from pathlib import Path
import sys
import unittest
import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from segments import intervals
from verify import FINAL, pause_boundaries


class Intervals(unittest.TestCase):
    def setUp(self):
        self.rows = [f"interval {i+1} 4000000 4000000 3000000 {i*4000000+3000000} {(i+1)*4000000}"
                     for i in range(6)]
        self.clip = "clip 1 120 60 High Mixed 1920 1080 1440 24000000".split()
        self.ids = np.concatenate([850*i + np.arange(240)*3 for i in range(6)])
        self.ids[-1] = FINAL

    def test_six_segments_do_not_substitute_for_ten_minutes(self):
        self.assertEqual(len(intervals(self.rows, 4, self.clip)), 6)
        self.assertEqual(len(pause_boundaries(self.ids, False, diagnostic=True)), 6)
        with self.assertRaises(AssertionError):
            intervals(self.rows, 100, self.clip)
        for long, diagnostic in [(False, False), (True, True), (True, False)]:
            with self.assertRaises(AssertionError):
                pause_boundaries(self.ids, long, diagnostic=diagnostic)

    def test_missing_or_early(self):
        for bad in [self.rows[:-1], self.rows[::-1], self.rows+[self.rows[-1]]]:
            with self.assertRaises(AssertionError):
                intervals(bad, 4, self.clip)
        for n, v in [(1, 5), (2, 3999999), (3, 3999999), (4, 4500000), (5, 0), (6, 500)]:
            data = self.rows.copy()
            first = data[0].split()
            first[n] = str(v)
            data[0] = " ".join(first)
            with self.subTest(column=n), self.assertRaises(AssertionError):
                intervals(data, 4, self.clip)
        with self.assertRaises(AssertionError):
            intervals(self.rows, 4, self.clip[:-1]+["24002000"])

    def test_total_duration_is_checked_independently(self):
        # No single interval exceeds its limit. The total exceeds 12 frames.
        ids = np.concatenate([850*i + np.arange(243)*3 for i in range(6)])
        ids[-1] = FINAL
        with self.assertRaisesRegex(AssertionError, "incorrect total active time"):
            pause_boundaries(ids, False, diagnostic=True)


if __name__ == "__main__":
    unittest.main()
